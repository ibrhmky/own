use std::sync::Arc;

use anyhow::Result;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex as AsyncMutex;

use crate::profile::{self, Profile};
use crate::session::{self, Registry};

const UI: &str = include_str!("../ui/index.html");

pub async fn serve(port: u16) -> Result<()> {
    let registry: Registry = Arc::new(AsyncMutex::new(Default::default()));
    // Busy flags so a profile cannot be started twice concurrently.
    let busy: Arc<AsyncMutex<std::collections::HashSet<String>>> = Default::default();
    let frames: Arc<AsyncMutex<std::collections::HashMap<String, crate::stream::Frame>>> = Default::default();
    let listener = TcpListener::bind(("127.0.0.1", port)).await?;
    let url = format!("http://127.0.0.1:{port}/");
    println!("{url}");
    // Never open a browser on our own: a tab steals the foreground.
    // `own serve --open` (or OWN_OPEN=1) is the explicit opt-in.
    if std::env::var("OWN_OPEN").is_ok() {
        crate::sys::open_url(&url);
    }

    loop {
        let (stream, _) = listener.accept().await?;
        crate::proxy_rotate::spawn_health();
        crate::sync_dir::spawn();
        let registry = registry.clone();
        let busy = busy.clone();
        let frames = frames.clone();
        tokio::spawn(async move {
            let _ = handle(stream, registry, busy, frames).await;
        });
    }
}

async fn handle(
    mut stream: TcpStream,
    registry: Registry,
    busy: Arc<AsyncMutex<std::collections::HashSet<String>>>,
    frames: Arc<AsyncMutex<std::collections::HashMap<String, crate::stream::Frame>>>,
) -> Result<()> {
    let mut buf = vec![0u8; 65536];
    let n = stream.read(&mut buf).await?;
    if n == 0 {
        return Ok(());
    }
    let raw = String::from_utf8_lossy(&buf[..n]).to_string();
    let mut lines = raw.lines();
    let request = lines.next().unwrap_or_default().to_string();
    let mut parts = request.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts.next().unwrap_or("/").to_string();

    let auth = raw
        .lines()
        .find(|l| l.to_ascii_lowercase().starts_with("authorization:"))
        .map(|l| l[14..].trim().to_string())
        .unwrap_or_default();
    let open = std::env::var("OWN_API_OPEN").is_ok();
    let mut role = String::from("owner");
    if !open && (path.starts_with("/api/") || path.starts_with("/view/")) {
        let token = auth.strip_prefix("Bearer ").map(|t| t.trim()).unwrap_or("");
        let master = crate::settings::load().api_token;
        if token == master {
            role = "owner".into();
        } else if let Some(user) = crate::users::by_token(token) {
            role = user.role;
        } else if path.starts_with("/view/") || path.ends_with("/frame") {
            // the viewer is loaded in a browser tab, which cannot send headers
            role = "viewer".into();
        } else {
            return respond(&mut stream, 401, "application/json", r#"{"error":"bad token"}"#).await;
        }
    }
    // audit trail: one line per API call, with the resolved role
    if path.starts_with("/api/") || path.starts_with("/view/") {
        crate::activity::log("api", "-", &format!("{role} {method} {path}"));
    }
    let destructive = path.ends_with("/delete") || path.ends_with("/repair") || (method == "POST" && path == "/api/settings");
    if destructive && !crate::users::can_admin(&role) {
        return respond(&mut stream, 403, "application/json", r#"{"error":"requires admin"}"#).await;
    }

    let body_start = raw.find("\r\n\r\n").map(|i| i + 4).unwrap_or(raw.len());
    let body = raw[body_start..].to_string();

    if method == "GET" && (path == "/" || path.starts_with("/?")) {
        return respond(&mut stream, 200, "text/html; charset=utf-8", UI).await;
    }
    if method == "GET" && path == "/api/state" {
        let viewer = if role == "owner" || role == "admin" { None } else { crate::users::by_token(auth.strip_prefix("Bearer ").map(|t| t.trim()).unwrap_or("")).map(|u| u.name) };
        return respond(&mut stream, 200, "application/json", &state_json(&registry, viewer).await).await;
    }
    if method == "POST" && path == "/api/profiles" {
        let input: Value = serde_json::from_str(&body).unwrap_or(json!({}));
        let name = input.get("name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        if name.is_empty() {
            return respond(&mut stream, 400, "application/json", r#"{"error":"name required"}"#).await;
        }
        let locale = input.get("locale").and_then(|v| v.as_str()).map(|s| s.to_string());
        let proxy = input.get("proxy").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let url = input.get("url").and_then(|v| v.as_str()).unwrap_or("https://browserleaks.com/canvas").to_string();
        let p = profile::new_profile(&name, &proxy, locale.as_deref(), &url)?;
        return respond(&mut stream, 200, "application/json", &serde_json::to_string(&p)?).await;
    }

    if method == "GET" && path.starts_with("/test/") {
        let id = path.trim_start_matches("/test/").to_string();
        return respond(&mut stream, 200, "text/html; charset=utf-8", &crate::selftest::test_html(&id)).await;
    }
    if method == "GET" && path.starts_with("/view/") {
        let id = path.trim_start_matches("/view/").to_string();
        return respond(&mut stream, 200, "text/html; charset=utf-8", &crate::stream::viewer_html(&id)).await;
    }
    if method == "GET" && path.starts_with("/api/profiles/") && path.ends_with("/frame") {
        let id = path.trim_start_matches("/api/profiles/").trim_end_matches("/frame").trim_end_matches('/').to_string();
        let port = registry.lock().await.get(&id).map(|s| s.port);
        let Some(port) = port else {
            return respond(&mut stream, 409, "application/json", r#"{"error":"not running"}"#).await;
        };
        if let Some(frame) = frames.lock().await.get(&id).cloned() {
            let bytes = frame.lock().map(|f| f.clone()).unwrap_or_default();
            if !bytes.is_empty() {
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
                    bytes.len()
                );
                use tokio::io::AsyncWriteExt;
                let _ = stream.write_all(head.as_bytes()).await;
                let _ = stream.write_all(&bytes).await;
                return Ok(());
            }
        }
        return respond(&mut stream, 204, "image/png", "").await;
    }
    if method == "GET" && path == "/api/sync/pull" {
        let bundle = crate::sync::bundle()?;
        return respond(&mut stream, 200, "application/json", &serde_json::to_string(&bundle)?).await;
    }
    if method == "POST" && path == "/api/sync/push" {
        let v: Value = serde_json::from_str(&body)?;
        let n = crate::sync::apply_bundle(&v)?;
        return respond(&mut stream, 200, "application/json", &json!({ "merged": n }).to_string()).await;
    }
    if path.starts_with("/api/profiles/") && path.ends_with("/selftest") {
        let id = path.trim_start_matches("/api/profiles/").trim_end_matches("/selftest").trim_end_matches('/').to_string();
        let port = registry.lock().await.get(&id).map(|s| s.port);
        let Some(port) = port else {
            return respond(&mut stream, 409, "application/json", r#"{"error":"not running"}"#).await;
        };
        return match crate::selftest::selftest(port).await {
            Ok(v) => respond(&mut stream, 200, "application/json", &serde_json::to_string(&v)?).await,
            Err(e) => respond(&mut stream, 500, "application/json", &json!({ "error": e.to_string() }).to_string()).await,
        };
    }
    if method == "GET" && path == "/api/users" {
        return respond(&mut stream, 200, "application/json", &serde_json::to_string(&crate::users::load())?).await;
    }
    if method == "GET" && path == "/api/settings" {
        return respond(&mut stream, 200, "application/json", &serde_json::to_string(&crate::settings::load())?).await;
    }
    if method == "POST" && path == "/api/settings" {
        let mut cur = crate::settings::load();
        let patch: Value = serde_json::from_str(&body).unwrap_or(json!({}));
        if let Some(v) = patch.get("language").and_then(|x| x.as_str()) { cur.language = v.into(); }
        if let Some(v) = patch.get("max_profiles").and_then(|x| x.as_u64()) { cur.max_profiles = v as u32; }
        if let Some(v) = patch.get("current_user").and_then(|x| x.as_str()) { cur.current_user = v.into(); }
        if let Some(v) = patch.get("update_url").and_then(|x| x.as_str()) { cur.update_url = v.into(); }
        if patch.get("rotate_token").and_then(|x| x.as_bool()).unwrap_or(false) {
            cur.api_token = crate::settings::random_token();
        }
        crate::settings::save(&cur)?;
        return respond(&mut stream, 200, "application/json", &serde_json::to_string(&cur)?).await;
    }
    if method == "GET" && path.starts_with("/api/activity") {
        let n = path.split("limit=").nth(1).and_then(|v| v.parse().ok()).unwrap_or(50);
        return respond(&mut stream, 200, "application/json", &serde_json::to_string(&crate::activity::tail(n))?).await;
    }
    if method == "GET" && path == "/api/sites" {
        return respond(&mut stream, 200, "application/json", &serde_json::to_string(&crate::sites::load().0)?).await;
    }
    if method == "POST" && path.starts_with("/api/sites/") {
        let host = path.trim_start_matches("/api/sites/").to_string();
        let rule: crate::sites::SiteRule = serde_json::from_str(&body).unwrap_or_default();
        crate::sites::set(&host, rule)?;
        return respond(&mut stream, 200, "application/json", r#"{"ok":true}"#).await;
    }
    if method == "GET" && path == "/api/catalog" {
        return respond(&mut stream, 200, "application/json", &serde_json::to_string(&crate::catalog::load())?).await;
    }
    if method == "POST" && path.starts_with("/api/catalog/") {
        let name = path.trim_start_matches("/api/catalog/").to_string();
        match crate::catalog::fetch(&name).await {
            Ok(_) => return respond(&mut stream, 200, "application/json", r#"{"ok":true}"#).await,
            Err(e) => return respond(&mut stream, 500, "application/json", &json!({ "error": e.to_string() }).to_string()).await,
        }
    }
    if method == "POST" && path == "/api/robot" {
        let job: crate::robot::Job = serde_json::from_str(&body)?;
        crate::robot::save(&job)?;
        let results = crate::robot::run(&job).await?;
        return respond(&mut stream, 200, "application/json", &serde_json::to_string(&results)?).await;
    }
    if method == "POST" && path.starts_with("/api/sync/") {
        let dir = std::path::PathBuf::from(path.trim_start_matches("/api/sync/"));
        let n = crate::sync::export_all(&dir)?;
        return respond(&mut stream, 200, "application/json", &json!({ "exported": n }).to_string()).await;
    }
    if method == "GET" && path == "/api/update" {
        let s = crate::settings::load();
        if s.update_url.is_empty() {
            return respond(&mut stream, 409, "application/json", r#"{"error":"no update_url in settings"}"#).await;
        }
        match reqwest::get(&s.update_url).await {
            Ok(r) => {
                let txt = r.text().await.unwrap_or_default();
                return respond(&mut stream, 200, "application/json", &json!({ "current": env!("CARGO_PKG_VERSION"), "remote": txt.trim() }).to_string()).await;
            }
            Err(e) => return respond(&mut stream, 500, "application/json", &json!({ "error": e.to_string() }).to_string()).await,
        }
    }

    // /api/profiles/{id}/{action}
    let segs: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    if segs.len() >= 4 && segs[0] == "api" && segs[1] == "profiles" {
        let id = segs[2].to_string();
        let action = segs[3];
        let found = profile::list()?.into_iter().find(|p| p.id == id);
        let Some(p) = found else {
            return respond(&mut stream, 404, "application/json", r#"{"error":"no profile"}"#).await;
        };
        match action {
            "run" => {
                {
                    let mut b = busy.lock().await;
                    if !b.insert(id.clone()) {
                        return respond(&mut stream, 409, "application/json", r#"{"error":"already starting"}"#).await;
                    }
                }
                let already = {
                    let mut reg = registry.lock().await;
                    match reg.get_mut(&id) {
                        Some(s) => s.alive().await,
                        None => false,
                    }
                };
                if !already {
                    match session::start(&p).await {
                        Ok(s) => {
                            registry.lock().await.insert(id.clone(), s);
                        }
                        Err(e) => {
                            busy.lock().await.remove(&id);
                            let body = json!({ "error": e.to_string() }).to_string();
                            return respond(&mut stream, 500, "application/json", &body).await;
                        }
                    }
                }
                busy.lock().await.remove(&id);
                if let Some(port) = registry.lock().await.get(&id).map(|s| s.port) {
                    let frame = {
                        let mut map = frames.lock().await;
                        map.entry(id.clone()).or_insert_with(crate::stream::new_frame).clone()
                    };
                    tokio::spawn(async move {
                        let rec = crate::recorder::active(&id);
                        let _ = crate::stream::pump(port, frame, rec).await;
                    });
                }
                return respond(&mut stream, 200, "application/json", r#"{"ok":true}"#).await;
            }
            "stop" => {
                registry.lock().await.remove(&id);
                let _ = crate::recorder::finish(&id);
                stop_by_profile(&p)?;
                return respond(&mut stream, 200, "application/json", r#"{"ok":true}"#).await;
            }
            "rec" => {
                let op = segs.get(4).copied().unwrap_or("start");
                if op == "stop" {
                    let dir = crate::recorder::finish(&id);
                    let body = json!({ "stopped": dir.map(|d| d.display().to_string()) }).to_string();
                    return respond(&mut stream, 200, "application/json", &body).await;
                }
                match crate::recorder::begin_capture(&id) {
                    Ok(dir) => {
                        let body = json!({ "recording": dir.display().to_string() }).to_string();
                        return respond(&mut stream, 200, "application/json", &body).await;
                    }
                    Err(e) => {
                        let body = json!({ "error": e.to_string() }).to_string();
                        return respond(&mut stream, 500, "application/json", &body).await;
                    }
                }
            }
            "fp" => {
                let mut reg = registry.lock().await;
                let Some(s) = reg.get_mut(&id) else {
                    return respond(&mut stream, 409, "application/json", r#"{"error":"not running"}"#).await;
                };
                match session::probe_live(s).await {
                    Ok(v) => return respond(&mut stream, 200, "application/json", &serde_json::to_string(&v)?).await,
                    Err(e) => {
                        return respond(&mut stream, 500, "application/json", &json!({ "error": e.to_string() }).to_string()).await
                    }
                }
            }
            "repair" => {
                registry.lock().await.remove(&id);
                stop_by_profile(&p)?;
                profile::repair(&id)?;
                return respond(&mut stream, 200, "application/json", r#"{"ok":true}"#).await;
            }
            "cookies" => {
                let port = registry.lock().await.get(&id).map(|s| s.port);
                let Some(port) = port else {
                    return respond(&mut stream, 409, "application/json", r#"{"error":"not running"}"#).await;
                };
                let path = profile::dir_for(&id).join("cookies.json");
                match segs.get(4).copied().unwrap_or("") {
                    "export" => match session::cookies_export(port).await {
                        Ok(v) => {
                            let n = v.as_array().map(|a| a.len()).unwrap_or(0);
                            let _ = std::fs::write(&path, serde_json::to_vec_pretty(&v)?);
                            return respond(&mut stream, 200, "application/json", &json!({ "exported": n }).to_string()).await;
                        }
                        Err(e) => return respond(&mut stream, 500, "application/json", &json!({ "error": e.to_string() }).to_string()).await,
                    },
                    "import" => {
                        let txt = match std::fs::read_to_string(&path) {
                            Ok(t) => t,
                            Err(_) => return respond(&mut stream, 404, "application/json", r#"{"error":"no cookie file"}"#).await,
                        };
                        let v: serde_json::Value = serde_json::from_str(&txt).unwrap_or(json!([]));
                        match session::cookies_import(port, &v).await {
                            Ok(n) => return respond(&mut stream, 200, "application/json", &json!({ "imported": n }).to_string()).await,
                            Err(e) => return respond(&mut stream, 500, "application/json", &json!({ "error": e.to_string() }).to_string()).await,
                        }
                    }
                    "clear" => {
                        let _ = session::cookies_clear(port).await;
                        return respond(&mut stream, 200, "application/json", r#"{"ok":true}"#).await;
                    }
                    other => return respond(&mut stream, 404, "application/json", &json!({ "error": format!("unknown cookie op {other}") }).to_string()).await,
                }
            }
            "delete" => {
                registry.lock().await.remove(&id);
                stop_by_profile(&p).ok();
                std::fs::remove_dir_all(profile::dir_for(&id)).ok();
                return respond(&mut stream, 200, "application/json", r#"{"ok":true}"#).await;
            }
            _ => return respond(&mut stream, 404, "application/json", r#"{"error":"unknown action"}"#).await,
        }
    }

    respond(&mut stream, 404, "text/plain", "not found").await
}

fn stop_by_profile(p: &Profile) -> Result<()> {
    if let Ok(pid) = std::fs::read_to_string(profile::dir_for(&p.id).join("pid")) {
        crate::sys::kill_pid(pid.trim());
    }
    Ok(())
}
async fn state_json(registry: &Registry, viewer: Option<String>) -> String {
    let mut reg = registry.lock().await;
    let profiles = profile::list().unwrap_or_default();
    let mut items: Vec<Value> = Vec::new();
    for p in profiles.iter() {
        if let Some(name) = &viewer {
            if &p.owner != name {
                continue;
            }
        }
        let running = if let Some(s) = reg.get_mut(&p.id) { s.alive().await } else { false };
        items.push(json!({
            "id": p.id,
            "name": p.name,
            "locale": p.fingerprint.locale,
            "timezone": p.fingerprint.timezone,
            "screen": format!("{}x{}@{}", p.fingerprint.screen_w, p.fingerprint.screen_h, p.fingerprint.dpr),
            "gpu": p.fingerprint.gpu_renderer.split(',').nth(1).unwrap_or("").trim().to_string(),
            "proxy": p.proxy,
            "url": p.start_url,
            "folder": p.folder,
            "tags": p.tags,
            "status": p.status,
            "running": running,
        }));
    }
    serde_json::to_string(&json!({ "profiles": items })).unwrap_or_else(|_| "{}".into())
}

async fn respond(stream: &mut TcpStream, code: u16, ctype: &str, body: &str) -> Result<()> {
    let head = format!(
        "HTTP/1.1 {code} OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body.as_bytes()).await?;
    stream.flush().await?;
    Ok(())
}






