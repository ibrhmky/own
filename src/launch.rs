use std::fs;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command};

use anyhow::{bail, Context, Result};
use serde_json::Value;

use crate::profile::{dir_for, Profile};

const CHROME_CANDIDATES: &[&str] = &[
    r"C:\Program Files\Google\Chrome\Application\chrome.exe",
    r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
    r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
    r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
];

pub fn find_browser() -> Result<PathBuf> {
    if let Ok(p) = std::env::var("OWN_CHROME") {
        return Ok(PathBuf::from(p));
    }
    for c in CHROME_CANDIDATES {
        let p = PathBuf::from(c);
        if p.exists() {
            return Ok(p);
        }
    }
    bail!("no Chrome/Edge found; set OWN_CHROME to a Chromium executable")
}

pub fn free_port() -> Result<u16> {
    let l = TcpListener::bind("127.0.0.1:0")?;
    Ok(l.local_addr()?.port())
}

pub fn major_version(exe: &PathBuf) -> String {
    let out = Command::new(exe).arg("--version").output();
    if let Ok(out) = out {
        let s = String::from_utf8_lossy(&out.stdout);
        if let Some(v) = s.split_whitespace().find(|t| t.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false)) {
            return v.split('.').next().unwrap_or("159").to_string();
        }
    }
    "159".into()
}

/// Seed the profile's Bookmarks file so the browser starts with them.
fn write_bookmarks(user_data: &std::path::Path, p: &Profile) {
    if p.bookmarks.is_empty() {
        return;
    }
    let dir = user_data.join("Default");
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let ts: String = crate::profile::now();
    let children: Vec<Value> = p
        .bookmarks
        .iter()
        .map(|[name, url]| {
            serde_json::json!({ "type": "url", "name": name, "url": url, "date_added": ts, "date_last_used": "0", "guid": "", "id": "0" })
        })
        .collect();
    let doc = serde_json::json!({
        "checksum": "",
        "version": 1,
        "roots": {
            "bookmark_bar": { "children": children, "date_added": ts, "date_last_used": "0", "date_modified": ts, "guid": "", "id": "1", "name": "Bookmarks bar", "type": "folder" },
            "other": { "children": [], "date_added": ts, "date_last_used": "0", "date_modified": "0", "guid": "", "id": "2", "name": "Other bookmarks", "type": "folder" },
            "synced": { "children": [], "date_added": ts, "date_last_used": "0", "date_modified": "0", "guid": "", "id": "3", "name": "Mobile bookmarks", "type": "folder" }
        }
    });
    let _ = fs::write(dir.join("Bookmarks"), serde_json::to_vec_pretty(&doc).unwrap_or_default());
}

/// Launch an isolated browser for the profile. Returns the child and the CDP port.
pub fn launch(profile: &Profile, proxy_server: &str) -> Result<(Child, u16)> {
    let exe = find_browser()?;
    launch_with(&exe, profile, proxy_server, true, &[])
}

/// Same as [`launch`] but with an explicit binary (the patched engine).
pub fn launch_with(
    exe: &std::path::Path,
    profile: &Profile,
    proxy_server: &str,
    write_prefs: bool,
    extra: &[String],
) -> Result<(Child, u16)> {
    let dir = dir_for(&profile.id);
    let user_data = dir.join("userdata");
    fs::create_dir_all(&user_data)?;

    // Windows ProcessSingleton: a live lockfile means another instance owns this
    // profile and our freshly spawned exe would just forward and exit. Kill the
    // owner first so the new process really becomes the browser.
    // https://source.chromium.org/chromium/chromium/src/+/main:chrome/browser/process_singleton_win.cc
    crate::sys::kill_existing(&user_data);
    std::thread::sleep(std::time::Duration::from_millis(700));
    let _ = fs::remove_file(user_data.join("DevToolsActivePort"));
    let port = free_port()?;
    let fp = &profile.fingerprint;

    if write_prefs && fp.storage.bookmarks {
        crate::prefs::write_prefs(profile).ok();
    }
    if fp.storage.bookmarks {
        write_bookmarks(&user_data, profile);
    }

    let mut cmd = Command::new(&exe);
    cmd.arg(format!("--user-data-dir={}", user_data.display()))
        .arg(format!("--remote-debugging-port={port}"))
        .arg("--remote-debugging-address=127.0.0.1")
        .arg("--no-first-run")
        .arg("--no-default-browser-check")
        .arg("--disable-blink-features=AutomationControlled")
        .arg("--disable-features=OptimizationHints,Translate")
        .arg(format!("--lang={}", fp.locale))
        .arg(format!(
            "--accept-lang={},{}",
            fp.locale,
            fp.locale.split('-').next().unwrap_or("en")
        ))
        .arg(format!("--window-size={},{}", fp.screen_w, fp.screen_h))
        .arg("--window-position=40,40");

    // storage switches
    if fp.storage.tabs {
        cmd.arg("--restore-last-session");
    }
    if !fp.storage.passwords {
        cmd.arg("--disable-save-password-bubble");
    }
    if !fp.storage.local_storage && !fp.storage.indexed_db {
        cmd.arg("--incognito");
    }

    if profile.headless {
        cmd.arg("--headless=new").arg("--window-position=0,0");
    }

    // Google service access (GoLogin "Enable Google services")
    if !fp.google_services {
        cmd.arg("--disable-background-networking")
            .arg("--disable-component-update")
            .arg("--disable-sync")
            .arg("--disable-domain-reliability")
            .arg("--disable-features=OptimizationHints,Translate,MediaRouter,AutofillServerCommunication");
    }

    // debugMode: open devtools with the first tab
    if fp.debug_mode {
        cmd.arg("--auto-open-devtools-for-tabs");
    }

    // osSpec label only affects cosmetic switches
    if profile.os_spec.eq_ignore_ascii_case("macos") || fp.platform == "MacIntel" {
        cmd.arg("--font-render-hinting=none");
    }

    // custom DNS
    if !fp.dns.is_empty() {
        if fp.dns.starts_with("http") {
            cmd.arg(format!("--dns-over-https-templates={}", fp.dns));
        } else {
            cmd.arg(format!("--dns-over-https-templates=https://{}/dns-query", fp.dns));
        }
    }

    // extensions (plus own's MAIN-world preload for Orbita)
    let mut list: Vec<String> = profile
        .extensions
        .iter()
        .filter_map(|e| crate::profile::extension_path(&profile.id, e))
        .map(|p| p.display().to_string())
        .collect();
    if profile.engine == "orbita" {
        if let Ok(dir) = crate::inject::write_gl_extension(profile) {
            list.push(dir.display().to_string());
        }
    }
    if !list.is_empty() {
        let joined = list.join(",");
        cmd.arg(format!("--load-extension={joined}"));
        cmd.arg(format!("--disable-extensions-except={joined}"));
    }

    // engine switches are single argv entries (they contain spaces)
    for arg in extra {
        cmd.arg(arg);
    }
    // free-form user switches last so they can override
    for arg in &fp.launch_arguments {
        for part in arg.split_whitespace() {
            cmd.arg(part);
        }
    }

    if !proxy_server.is_empty() {
        cmd.arg(format!("--proxy-server={proxy_server}"));
        if fp.webrtc == "off" {
            cmd.arg("--force-webrtc-ip-handling-policy=disable_non_proxied_udp");
        }
    }

    cmd.arg("about:blank");

    let child = cmd.spawn().context("spawn browser")?;
    fs::write(dir.join("pid"), child.id().to_string())?;
    fs::write(dir.join("port"), port.to_string())?;
    Ok((child, port))
}

pub async fn wait_cdp(port: u16, user_data: &std::path::Path) -> Result<String> {
    let client = reqwest::Client::new();
    let mut effective = port;
    for attempt in 0..75 {
        // A second launch may forward to the first instance and pick a different port;
        // Chrome records the real one in DevToolsActivePort.
        if attempt % 5 == 4 {
            if let Ok(txt) = fs::read_to_string(user_data.join("DevToolsActivePort")) {
                if let Some(first) = txt.lines().next() {
                    if let Ok(p) = first.trim().parse::<u16>() {
                        effective = p;
                    }
                }
            }
        }
        if let Ok(r) = client
            .get(format!("http://127.0.0.1:{effective}/json/version"))
            .timeout(std::time::Duration::from_secs(2))
            .send()
            .await
        {
            if let Ok(v) = r.json::<Value>().await {
                if let Some(ws) = v.get("webSocketDebuggerUrl").and_then(|w| w.as_str()) {
                    return Ok(ws.to_string());
                }
            }
        }
        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    }
    bail!("browser did not open a CDP endpoint on port {port}")
}




