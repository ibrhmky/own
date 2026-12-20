use std::time::Duration;

use anyhow::{bail, Context, Result};
use serde_json::{json, Map, Value};

use crate::profile::Profile;

fn token() -> Result<String> {
    std::env::var("GOLOGIN_TOKEN").context("set GOLOGIN_TOKEN (GoLogin cloud access token)")
}

fn workspace() -> String {
    std::env::var("GOLOGIN_WORKSPACE").unwrap_or_default()
}

fn cloud() -> reqwest::Client {
    reqwest::Client::builder().timeout(Duration::from_secs(40)).build().unwrap_or_default()
}

fn local_port() -> Option<u16> {
    let probe = |p: u16| {
        let mut c = std::process::Command::new("powershell");
        crate::sys::hidden(&mut c);
        c.args(["-NoProfile", "-Command", &format!("try {{ (Invoke-WebRequest 'http://127.0.0.1:{p}/service/check-server' -UseBasicParsing -TimeoutSec 1).StatusCode }} catch {{ 0 }}")])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default()
    };
    for p in 36912..36920u16 {
        if probe(p) == "200" {
            return Some(p);
        }
    }
    None
}

fn get(url: &str, token: &str) -> reqwest::RequestBuilder {
    cloud().get(url).bearer_auth(token)
}

/// Translate our fingerprint onto the GoLogin profile schema.
pub fn apply(target: &mut Value, p: &Profile) {
    let fp = &p.fingerprint;
    let obj = |v: &mut Value, key: &str| -> Map<String, Value> {
        if !v.get(key).map(|x| x.is_object()).unwrap_or(false) {
            v[key] = json!({});
        }
        v[key].as_object().cloned().unwrap_or_default()
    };

    target["canvas"]["mode"] = json!(match fp.canvas.as_str() {
        "block" => "block",
        "off" | "real" => "off",
        _ => "noise",
    });
    target["canvas"]["noise"] = json!((fp.canvas_seed % 100) as f64 / 100.0);

    target["webGL"]["mode"] = json!(if fp.canvas == "noise" { "noise" } else { "off" });
    if fp.client_rects != "real" {
        target["webGL"]["getClientRectsNoise"] = json!((fp.canvas_seed % 64) as f64 / 20.0 + 1.0);
    }

    let mut meta = obj(target, "webGLMetadata");
    meta.insert("mode".into(), json!("mask"));
    meta.insert("vendor".into(), json!(fp.gpu_vendor));
    meta.insert("renderer".into(), json!(fp.gpu_renderer));
    target["webGLMetadata"] = Value::Object(meta);

    // glParamValues is an array of { name, value }, not a map.
    if let Some(params) = target.get_mut("webglParams").and_then(|x| x.as_object_mut()) {
        if !params.get("glParamValues").map(|v| v.is_array()).unwrap_or(false) {
            params.insert("glParamValues".into(), json!([]));
        }
        if let Some(values) = params.get_mut("glParamValues").and_then(|v| v.as_array_mut()) {
            for (name, value) in &fp.webgl_params {
                let shaped = match value {
                    serde_json::Value::Array(items) => {
                        let mut o = serde_json::Map::new();
                        for (i, item) in items.iter().enumerate() {
                            o.insert(i.to_string(), item.clone());
                        }
                        Value::Object(o)
                    }
                    other => other.clone(),
                };
                if let Some(slot) = values
                    .iter_mut()
                    .find(|e| e.get("name").and_then(|n| n.as_str()) == Some(name.as_str()))
                {
                    slot["value"] = shaped;
                } else {
                    values.push(json!({ "name": name, "value": shaped }));
                }
            }
        }
    }

    target["navigator"]["hardwareConcurrency"] = json!(fp.hardware_concurrency);
    target["navigator"]["deviceMemory"] = json!(fp.device_memory);
    target["navigator"]["platform"] = json!(fp.platform);
    target["navigator"]["language"] = json!(fp.locale);
    let base = fp.locale.split('-').next().unwrap_or("en");
    target["navigator"]["languages"] = json!([fp.locale, base, "en-US", "en"]);
    // The engine derives the emulated OS from this UA; without it the
    // timezone/GPU overrides are skipped and host values leak through.
    let ver = if fp.ua_version.is_empty() { "158" } else { fp.ua_version.as_str() };
    let ua = if fp.platform.contains("Mac") {
        format!("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{ver} Safari/537.36")
    } else {
        format!("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{ver} Safari/537.36")
    };
    target["navigator"]["userAgent"] = json!(ua);
    target["navigator"]["resolution"] = json!(format!("{}x{}", fp.screen_w, fp.screen_h));

    target["timezone"] = json!({ "enabled": true, "fillBasedOnIp": false, "timezone": fp.timezone });

    if !target.get("fonts").map(|f| f.is_object()).unwrap_or(false) {
        target["fonts"] = json!({});
    }
    target["fonts"]["enableMasking"] = json!(fp.font_mode != "real");
    target["fonts"]["enableDomRect"] = json!(fp.client_rects != "real");
    let families = if fp.fonts.is_empty() {
        crate::profile::default_windows_fonts()
    } else {
        fp.fonts.clone()
    };
    target["fonts"]["families"] = json!(families);
    target["debugMode"] = json!(fp.debug_mode);
}

/// Push our fingerprint into the linked GoLogin profile.
pub async fn push(p: &Profile) -> Result<()> {
    if p.engine_profile.is_empty() {
        bail!("profile has no engine_profile; link one with: own engine {} gologin <gologin-id>", p.id);
    }
    let token = token()?;
    let ws = workspace();
    let base = format!("https://api.gologin.com/browser/{}", p.engine_profile);

    eprintln!("[push] GET {base}");
    let mut current: Value = get(&base, &token)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await
        .context("read GoLogin profile")?;

    apply(&mut current, p);

    let url = format!("{base}?updateNoises=true&workspaceId={ws}");
    eprintln!("[push] {url}");
    let r = cloud().put(&url).bearer_auth(&token).json(&current).send().await?;
    if !r.status().is_success() {
        bail!("profile update failed: {} {}", r.status(), r.text().await.unwrap_or_default());
    }
    Ok(())
}

/// Start the linked profile through GoLogin and return its CDP endpoint.
pub async fn start(p: &Profile) -> Result<String> {
    // The engine runs on the GoLogin profile dir, not our own profile dir.
    let user_data = std::path::PathBuf::from(std::env::var("APPDATA").unwrap_or_default())
        .join("GoLogin")
        .join("profiles")
        .join(&p.engine_profile);

    // Reuse a browser that is already up: start-profile blocks while it runs.
    if let Some(url) = live_endpoint(&user_data).await {
        return Ok(url);
    }

    let port = local_port().context("GoLogin app is not running")?;
    let body = json!({ "profileId": p.engine_profile, "sync": true });
    let v: Value = cloud()
        .post(format!("http://127.0.0.1:{port}/browser/start-profile"))
        .json(&body)
        .timeout(Duration::from_secs(180))
        .send()
        .await?
        .json()
        .await?;

    let reported = v
        .get("wsUrl")
        .and_then(|w| w.as_str())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_string());

    // Poll: the reported wsUrl can be stale, and a restart may move the port.
    let deadline = std::time::Instant::now() + Duration::from_secs(40);
    loop {
        if let Some(url) = live_endpoint(&user_data).await {
            return Ok(url);
        }
        if let Some(url) = reported.as_deref() {
            if endpoint_alive(url).await {
                return Ok(url.to_string());
            }
        }
        if std::time::Instant::now() > deadline {
            break;
        }
        tokio::time::sleep(Duration::from_millis(700)).await;
    }
    reported.context("GoLogin returned no reachable wsUrl")
}

/// Resolve the profile's current debug port and its browser websocket.
async fn live_endpoint(user_data: &std::path::Path) -> Option<String> {
    let port = crate::sys::debug_port_for(user_data)?;
    let v: Value = cloud()
        .get(format!("http://127.0.0.1:{port}/json/version"))
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    v.get("webSocketDebuggerUrl").and_then(|w| w.as_str()).map(|w| w.to_string())
}

async fn endpoint_alive(url: &str) -> bool {
    let Some(port) = url
        .split('/')
        .nth(2)
        .and_then(|hp| hp.rsplit_once(':'))
        .and_then(|(_, po)| po.parse::<u16>().ok())
    else {
        return false;
    };
    cloud()
        .get(format!("http://127.0.0.1:{port}/json/version"))
        .timeout(Duration::from_secs(2))
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}
pub async fn stop(p: &Profile) -> Result<()> {
    if let Some(port) = local_port() {
        let _ = cloud()
            .post(format!("http://127.0.0.1:{port}/browser/stop-profile"))
            .json(&json!({ "profileId": p.engine_profile }))
            .timeout(Duration::from_secs(40))
            .send()
            .await;
    }
    Ok(())
}



