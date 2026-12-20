use std::process::Child;
use std::sync::Arc;

use anyhow::Result;
use serde_json::json;

use crate::cdp::Cdp;
use crate::profile::{dir_for, Fingerprint, Profile};
use crate::{inject, launch, proxy};

pub struct Session {
    child: Option<Child>,
    pub port: u16,
    _proxy: Option<proxy::LocalProxy>,
    started: std::time::Instant,
    /// Kept open for stock Chrome: the JS preload dies with the session. The
    /// engine patches natively, so there we release it and let an external
    /// client own the page.
    cdp: Option<Cdp>,
    userdata: std::path::PathBuf,
    id: String,
    reaped: bool,
}

impl Session {
    /// Chrome's launcher exits after handing off, so the child state is not
    /// enough: also require the debugging port to answer.
    pub fn age(&self) -> std::time::Duration {
        self.started.elapsed()
    }

    /// Terminate this session's browser (child plus any forwarding instance).
    pub fn kill(&mut self) {
        if let Some(c) = self.child.as_mut() {
            let _ = c.kill();
        }
        crate::sys::kill_existing(&self.userdata);
    }

    pub async fn alive(&mut self) -> bool {
        if let Some(c) = self.child.as_mut() {
            if matches!(c.try_wait(), Ok(None)) {
                return true;
            }
        }
        let url = format!("http://127.0.0.1:{}/json/version", self.port);
        if let Ok(r) = reqwest::Client::new().get(url).timeout(std::time::Duration::from_millis(400)).send().await {
            if r.status().is_success() {
                return true;
            }
        }
        if !self.reaped && self.age() > std::time::Duration::from_secs(5) {
            self.reaped = true;
            let exit = self.child.as_mut().and_then(|c| c.try_wait().ok().flatten()).and_then(|s| s.code());
            crate::crash::record(&self.id, exit, self.port);
        }
        false
    }

    #[allow(dead_code)]
    pub async fn alive_old(&mut self) -> bool {
        false
    }
}

pub fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let host = rest.split('/').next()?;
    if host.is_empty() {
        return None;
    }
    Some(format!("{scheme}://{host}"))
}

/// Start a profile fully: local auth proxy, isolated browser, emulation, preload, navigation.
/// Navigate and wait for the load event (bounded), so the session can be
/// released without leaving the target mid-commit.
async fn navigate_and_wait(cdp: &mut Cdp, url: &str) {
    let _ = cdp.call("Page.navigate", json!({ "url": url })).await;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    while std::time::Instant::now() < deadline {
        match tokio::time::timeout(std::time::Duration::from_millis(400), cdp.events.recv()).await {
            Ok(Some(ev)) => {
                if ev.get("method").and_then(|m| m.as_str()) == Some("Page.loadEventFired") {
                    break;
                }
            }
            Ok(None) => break,
            Err(_) => continue,
        }
    }
}

/// Launch the engine and wait for CDP, as one fallible step.
async fn orbita_attempt(
    p: &Profile,
    proxy: &str,
    userdata: &std::path::Path,
) -> Result<(std::process::Child, u16, String)> {
    let (c, port) = crate::engine_orbita::start(p, proxy).await?;
    // wait_cdp polls for about two minutes; a dead build should fail within seconds
    let ws = tokio::time::timeout(std::time::Duration::from_secs(25), launch::wait_cdp(port, userdata))
        .await
        .map_err(|_| anyhow::anyhow!("CDP did not answer within 25 s"))??;
    Ok((c, port, ws))
}

/// Apply the profile's overrides and JS preload to a page target.
async fn apply_tab_overrides(
    cdp: &mut Cdp,
    fp: &Fingerprint,
    android: bool,
    platform: &str,
    major: &str,
    ua: &str,
    script: &str,
) -> Result<()> {
    cdp.call("Page.enable", json!({})).await.ok();
    cdp.call("Runtime.enable", json!({})).await.ok();
    let accept = format!("{},{}", fp.locale, fp.locale.split('-').next().unwrap_or("en"));
    cdp.call(
        "Emulation.setUserAgentOverride",
        json!({
            "userAgent": ua,
            "acceptLanguage": accept,
            "platform": platform,
            "userAgentMetadata": inject::ua_metadata(major, platform)
        }),
    )
    .await?;
    cdp.call("Emulation.setTimezoneOverride", json!({ "timezoneId": fp.timezone })).await?;
    cdp.call(
        "Emulation.setDeviceMetricsOverride",
        json!({
            "width": fp.screen_w, "height": fp.screen_h - 40,
            "screenWidth": fp.screen_w, "screenHeight": fp.screen_h,
            "deviceScaleFactor": fp.dpr, "mobile": false
        }),
    )
    .await?;
    cdp.call(
        "Emulation.setGeolocationOverride",
        json!({ "latitude": fp.latitude, "longitude": fp.longitude, "accuracy": 40 }),
    )
    .await
    .ok();
    if !script.is_empty() {
        cdp.call("Page.addScriptToEvaluateOnNewDocument", json!({ "source": script }))
            .await?;
    }
    if android {
        cdp.call("Emulation.setTouchEmulationEnabled", json!({ "enabled": true, "maxTouchPoints": 5 })).await.ok();
    }
    Ok(())
}

/// Orbita only installs page overrides on the startup target. Keep a devtools
/// connection open per page and re-register the preload so every later
/// navigation and new tab keeps the profile's JS-level fingerprint.
fn spawn_tab_watcher(
    fp: Fingerprint,
    android: bool,
    platform: String,
    major: String,
    ua: String,
    public_ip: Option<String>,
    port: u16,
) {
    let script = if std::env::var("OWN_NO_INJECT").is_ok() {
        String::new()
    } else {
        inject::gl_script(&fp)
    };
    tokio::spawn(async move {
        let mut active: std::collections::HashMap<String, tokio::task::JoinHandle<()>> =
            std::collections::HashMap::new();
        let mut failures = 0u32;
        loop {
            let list = match reqwest::get(format!("http://127.0.0.1:{port}/json/list")).await {
                Ok(r) => r.json::<serde_json::Value>().await.ok(),
                Err(_) => None,
            };
            match list {
                Some(list) => {
                    failures = 0;
                    if let Some(arr) = list.as_array() {
                        for t in arr {
                            if t.get("type").and_then(|v| v.as_str()) != Some("page") {
                                continue;
                            }
                            let id = t.get("id").and_then(|v| v.as_str()).unwrap_or("");
                            let ws = t.get("webSocketDebuggerUrl").and_then(|v| v.as_str()).unwrap_or("");
                            if id.is_empty() || ws.is_empty() || active.contains_key(id) {
                                continue;
                            }
                            let ws = ws.to_string();
                            let fp2 = fp.clone();
                            let platform2 = platform.clone();
                            let major2 = major.clone();
                            let ua2 = ua.clone();
                            let script2 = script.clone();
                            let handle = tokio::spawn(async move {
                                let Ok(ws) = tokio_tungstenite::connect_async(&ws).await.map(|(w, _)| w) else {
                                    return;
                                };
                                let mut cdp = Cdp::from_socket(ws, Default::default());
                                if apply_tab_overrides(&mut cdp, &fp2, android, &platform2, &major2, &ua2, &script2)
                                    .await
                                    .is_err()
                                {
                                    return;
                                }
                                loop {
                                    tokio::time::sleep(std::time::Duration::from_secs(10)).await;
                                    if cdp.eval("1").await.is_err() {
                                        break;
                                    }
                                }
                            });
                            active.insert(id.to_string(), handle);
                        }
                    }
                }
                None => {
                    failures += 1;
                    if failures > 20 {
                        break;
                    }
                }
            }
            active.retain(|_, h| !h.is_finished());
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
    });
}

pub async fn start(p: &Profile) -> Result<Session> {
    if !p.proxy.is_empty() {
        if let Some(err) = crate::proxy_pool::budget_error(&p.proxy) {
            anyhow::bail!("{err}");
        }
    }
    // rotation policy may swap the proxy before anything is started; running
    // out of daily budget is fatal, an empty pool is not
    let mut rotated = p.clone();
    crate::proxy_rotate::account_usage(&mut rotated);
    if let Some(msg) = crate::proxy_rotate::budget_exhausted(&rotated) {
        crate::activity::log("proxy", &p.id, &msg);
        anyhow::bail!(msg);
    }
    crate::proxy_rotate::apply(&mut rotated);
    let p = &rotated;

    let mut local_proxy = None;
    let proxy_server = if p.proxy.contains('@') {
        let (upstream, user, pass) = proxy::split_proxy_spec(&p.proxy)?;
        let lp = proxy::LocalProxy::start(upstream, user, pass).await?;
        let addr = format!("http://127.0.0.1:{}", lp.port);
        local_proxy = Some(lp);
        addr
    } else {
        p.proxy.clone()
    };

    crate::profile::before_launch(p).ok();

    // Remote (cloud) browser: attach instead of launching anything locally.
    let (child, port, ws) = if p.engine == "gologin" {
        crate::engine_gologin::push(p).await?;
        let ws = crate::engine_gologin::start(p).await?;
        let port: u16 = ws
            .split('/')
            .nth(2)
            .and_then(|hp| hp.rsplit_once(':'))
            .and_then(|(_, po)| po.parse().ok())
            .unwrap_or(9222);
        (None, port, ws)
    } else if p.engine == "orbita" {
        // a pinned build that fails (launch or CDP never answers) falls back
        let userdata = dir_for(&p.id).join("userdata");
        match orbita_attempt(p, &proxy_server, &userdata).await {
            Ok((c, port, ws)) => (Some(c), port, ws),
            Err(e) if !p.engine_pin.is_empty() => {
                crate::activity::log(
                    "engine",
                    &p.id,
                    &format!("pinned {} failed ({e}), falling back to newest", p.engine_pin),
                );
                let mut free = p.clone();
                free.engine_pin.clear();
                let (c, port, ws) = orbita_attempt(&free, &proxy_server, &userdata).await?;
                (Some(c), port, ws)
            }
            Err(e) => return Err(e),
        }
    } else if p.android && !p.android_serial.is_empty() {
        let port = launch::free_port()?;
        crate::android::ensure_chrome(&p.android_serial)?;
        crate::android::forward(&p.android_serial, port)?;
        let ws = launch::wait_cdp(port, std::path::Path::new(".")).await?;
        (None, port, ws)
    } else if !p.remote_ws.is_empty() {
        let port: u16 = p
            .remote_ws
            .split('/')
            .nth(2)
            .and_then(|hp| hp.rsplit_once(':'))
            .and_then(|(_, po)| po.parse().ok())
            .unwrap_or(9222);
        (None, port, p.remote_ws.clone())
    } else {
        let (c, port) = launch::launch(p, &proxy_server)?;
        let ws = launch::wait_cdp(port, &dir_for(&p.id).join("userdata")).await?;
        (Some(c), port, ws)
    };

    // Attach modes have no local child; record the port so probe/selftest work.
    let _ = std::fs::write(dir_for(&p.id).join("port"), port.to_string());

    let mut cdp = if p.engine == "orbita" {
        Cdp::attach_direct(port).await?
    } else {
        Cdp::attach_page(&ws, Default::default()).await?
    };

    let public_ip = match cdp
        .eval("Promise.race([fetch('https://geo.myip.link/').then(r=>r.json()).then(j=>j.ip), new Promise(r=>setTimeout(()=>r(null),8000))])")
        .await
    {
        Ok(v) => v.as_str().map(|s| s.to_string()),
        Err(_) => None,
    };

    // auto_lang: follow the exit IP's country when it disagrees with the preset.
    let mut fp = p.fingerprint.clone();
    if fp.auto_lang && !p.proxy.is_empty() {
        if let Some(ip) = &public_ip {
            if let Ok(resp) = reqwest::get(format!("https://ipapi.co/{ip}/country/")).await {
                if let Ok(cc) = resp.text().await {
                    let cc = cc.trim().to_string();
                    if cc.len() == 2 {
                        if let Some((loc, tz, lat, lon)) = crate::profile::locale_for_country(&cc) {
                            fp.locale = loc;
                            fp.timezone = tz;
                            fp.latitude = lat;
                            fp.longitude = lon;
                        }
                    }
                }
            }
        }
    }
    if p.android {
        fp.dpr = 2.625;
        fp.platform = "Linux armv81".into();
    }
    let fp = &fp;

    let major = if fp.ua_version.is_empty() {
        let exe = launch::find_browser()?;
        launch::major_version(&exe)
    } else {
        fp.ua_version.clone()
    };
    let platform: &str = if p.android { "Linux armv81" } else { fp.platform.as_str() };
    let ua = if platform == "MacIntel" {
        format!("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{major}.0.0.0 Safari/537.36")
    } else {
        format!("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{major}.0.0.0 Safari/537.36")
    };

    cdp.call(
        "Emulation.setUserAgentOverride",
        json!({
            "userAgent": ua,
            "acceptLanguage": format!("{},{}", fp.locale, fp.locale.split('-').next().unwrap_or("en")),
            "platform": platform,
            "userAgentMetadata": inject::ua_metadata(&major, platform)
        }),
    )
    .await?;
    cdp.call("Emulation.setTimezoneOverride", json!({ "timezoneId": fp.timezone })).await?;

    cdp.call(
        "Emulation.setDeviceMetricsOverride",
        json!({
            "width": fp.screen_w, "height": fp.screen_h - 40,
            "screenWidth": fp.screen_w, "screenHeight": fp.screen_h,
            "deviceScaleFactor": fp.dpr, "mobile": false
        }),
    )
    .await?;
    cdp.call(
        "Emulation.setGeolocationOverride",
        json!({ "latitude": fp.latitude, "longitude": fp.longitude, "accuracy": 40 }),
    )
    .await
    .ok();
    // Mobile profile: Android identity + touch + mobile viewport.
    if p.android {
        let ua = format!(
            "Mozilla/5.0 (Linux; Android 13; {}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{}.0.0.0 Mobile Safari/537.36",
            p.device, major
        );
        cdp.call(
            "Emulation.setUserAgentOverride",
            json!({
                "userAgent": ua,
                "acceptLanguage": fp.locale,
                "platform": "Linux armv81",
                "userAgentMetadata": {
                    "brands": [ { "brand": "Chromium", "version": major }, { "brand": "Not.A/Brand", "version": "24" }, { "brand": "Google Chrome", "version": major } ],
                    "fullVersionList": [ { "brand": "Chromium", "version": major }, { "brand": "Google Chrome", "version": major } ],
                    "fullVersion": format!("{major}.0.0.0"),
                    "platform": "Android",
                    "platformVersion": "13.0.0",
                    "architecture": "",
                    "model": p.device,
                    "mobile": true,
                    "bitness": "",
                    "wow64": false
                }
            }),
        )
        .await?;
        cdp.call(
            "Emulation.setDeviceMetricsOverride",
            json!({ "width": 412, "height": 915, "deviceScaleFactor": 2.625, "mobile": true, "screenWidth": 412, "screenHeight": 915 }),
        )
        .await?;
        cdp.call("Emulation.setTouchEmulationEnabled", json!({ "enabled": true, "maxTouchPoints": 5 })).await.ok();
    }

    if std::env::var("OWN_NO_INJECT").is_err() {
        cdp.call(
            "Page.addScriptToEvaluateOnNewDocument",
            json!({ "source": inject::gl_script(fp) }),
        )
        .await?;
    }

    let url = if p.start_url.is_empty() { "about:blank".to_string() } else { p.start_url.clone() };
    cdp.call("Page.navigate", json!({ "url": url })).await?;

    // Re-apply after navigation: the first document is replaced by the target page.
    cdp.call(
        "Emulation.setGeolocationOverride",
        json!({ "latitude": fp.latitude, "longitude": fp.longitude, "accuracy": 40 }),
    )
    .await
    .ok();

    if let Some(origin) = origin_of(&url) {
        let mut perms: Vec<&str> = Vec::new();
        if fp.permissions.geolocation { perms.push("geolocation"); }
        if fp.permissions.notifications { perms.push("notifications"); }
        if fp.permissions.clipboard { perms.push("clipboardReadWrite"); perms.push("clipboardSanitizedWrite"); }
        if fp.permissions.media { perms.push("videoCapture"); perms.push("audioCapture"); }
        if fp.permissions.midi { perms.push("midi"); perms.push("midiSysex"); }
        if !perms.is_empty() {
            cdp.call("Browser.grantPermissions", json!({ "origin": origin, "permissions": perms })).await.ok();
        }
    }

    for tab in &p.startup_tabs {
        let _ = cdp.call("Target.createTarget", json!({ "url": tab })).await;
    }

    // checkCookies: really count the jar and report an empty one.
    let _ = std::fs::write(dir_for(&p.id).join("launched_at"), crate::profile::now());
    crate::activity::log("start", &p.id, &format!("proxy={} headless={}", if p.proxy.is_empty() { "-" } else { "set" }, p.headless));
    let mut saved = p.clone();
    if fp.check_cookies {
        cdp.call("Network.enable", json!({})).await.ok();
        let n = cdp
            .call("Network.getAllCookies", json!({}))
            .await
            .ok()
            .and_then(|v| v.get("cookies").and_then(|c| c.as_array()).map(|a| a.len()))
            .unwrap_or(0);
        if n == 0 {
            saved.status = "no-cookies".into();
        }
    }
    if saved.status != "no-cookies" {
        saved.status = "running".into();
    }
    saved.last_launch = crate::profile::now();
    let _ = crate::profile::save(&saved);

    let cdp = if p.engine == "orbita" {
        navigate_and_wait(&mut cdp, &url).await;
        navigate_and_wait(&mut cdp, &url).await;
        // The first request after the machine wakes can hit the offline
        // detector; a retry is cheaper than shipping a dino page.
        let empty = cdp
            .eval("document.body ? document.body.innerText.trim().length : 0")
            .await
            .ok()
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        if empty < 20 && url != "about:blank" {
            tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
            navigate_and_wait(&mut cdp, &url).await;
        }
        cdp.detach().await;
        spawn_tab_watcher((*fp).clone(), p.android, platform.to_string(), major.clone(), ua.clone(), public_ip.clone(), port);
        None
    } else {
        Some(cdp)
    };

    Ok(Session {
        child,
        port,
        _proxy: local_proxy,
        cdp,
        userdata: dir_for(&p.id).join("userdata"),
        id: p.id.clone(),
        reaped: false,
        started: std::time::Instant::now(),
    })
}

/// Fingerprint through the profile''s own attached session (overrides still live).
pub async fn probe_live(s: &mut Session) -> Result<serde_json::Value> {
    match s.cdp.as_mut() {
        Some(cdp) => cdp.eval(include_str!("probe.js")).await,
        None => {
            let mut cdp = attach(s.port).await?;
            let v = cdp.eval(include_str!("probe.js")).await;
            drop(cdp);
            v
        }
    }
}

/// Attach to a running profile''s browser and read its live fingerprint.
pub async fn probe(p: &Profile, port: u16) -> Result<serde_json::Value> {
    let ver: serde_json::Value = reqwest::get(format!("http://127.0.0.1:{port}/json/version")).await?.json().await?;
    let ws = ver
        .get("webSocketDebuggerUrl")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow::anyhow!("no browser websocket"))?
        .to_string();
    eprintln!("[probe] ws={ws}");
    let mut cdp = if p.engine == "orbita" {
        Cdp::attach_direct(port).await?
    } else {
        Cdp::attach_page(&ws, Default::default()).await?
    };
    eprintln!("[probe] attached");
    let v = cdp.eval(include_str!("probe.js")).await;
    eprintln!("[probe] evaluated");
    v
}

pub type Registry = Arc<tokio::sync::Mutex<std::collections::HashMap<String, Session>>>;

/// Read the profile's cookie jar (GoLogin "export cookies").
pub async fn cookies_export(port: u16) -> Result<serde_json::Value> {
    let mut cdp = attach(port).await?;
    cdp.call("Network.enable", json!({})).await.ok();
    let r = cdp.call("Network.getAllCookies", json!({})).await?;
    Ok(r.get("cookies").cloned().unwrap_or(json!([])))
}

/// Replace the profile's cookie jar (GoLogin "import cookies").
pub async fn cookies_import(port: u16, cookies: &serde_json::Value) -> Result<usize> {
    let mut cdp = attach(port).await?;
    cdp.call("Network.enable", json!({})).await.ok();
    let mut n = 0;
    if let Some(arr) = cookies.as_array() {
        for c in arr {
            let mut c = c.clone();
            if let Some(o) = c.as_object_mut() {
                o.remove("session");
                o.remove("size");
                o.remove("priority");
                o.remove("sourcePort");
                o.remove("sourceScheme");
                o.remove("partitionKey");
            }
            if cdp.call("Network.setCookie", c).await.is_ok() {
                n += 1;
            }
        }
    }
    Ok(n)
}

pub async fn cookies_clear(port: u16) -> Result<()> {
    let mut cdp = attach(port).await?;
    cdp.call("Network.enable", json!({})).await.ok();
    cdp.call("Network.clearBrowserCookies", json!({})).await.ok();
    Ok(())
}

async fn attach(port: u16) -> Result<Cdp> {
    let ver: serde_json::Value = reqwest::get(format!("http://127.0.0.1:{port}/json/version")).await?.json().await?;
    let ws = ver
        .get("webSocketDebuggerUrl")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow::anyhow!("no browser websocket"))?
        .to_string();
    Cdp::attach_page(&ws, Default::default()).await
}










