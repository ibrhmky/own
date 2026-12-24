//! MCP (stdio) server: lets an agent drive profiles and the engine.
//!
//! Newline-delimited JSON-RPC 2.0 per the MCP stdio transport. Sessions live in
//! this process so a started browser stays up across calls.

use std::collections::HashMap;
use std::io::{BufRead, Write};

use anyhow::Result;
use serde_json::{json, Value};

use own::profile::{self, Profile};
use own::session::{self, Session};

struct Server {
    sessions: HashMap<String, Session>,
}

impl Server {
    fn new() -> Self {
        Self { sessions: HashMap::new() }
    }

    fn ok(&self, id: Value, result: Value) -> Value {
        json!({ "jsonrpc": "2.0", "id": id, "result": result })
    }

    fn err(&self, id: Value, code: i64, message: &str) -> Value {
        json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
    }

    fn text(&self, id: Value, body: String, failed: bool) -> Value {
        self.ok(
            id,
            json!({
                "content": [{ "type": "text", "text": body }],
                "isError": failed,
            }),
        )
    }

    fn tools(&self) -> Value {
        let s = |props: Value, req: &[&str]| {
            json!({ "type": "object", "properties": props, "required": req, "additionalProperties": false })
        };
        let id = || json!({ "id": { "type": "string" } });
        macro_rules! t {
            ($name:expr, $desc:expr, $props:expr, $req:expr) => {
                json!({ "name": $name, "description": $desc, "inputSchema": s($props, $req) })
            };
        }
        json!({ "tools": [
            t!("own_list_profiles", "List local anti-detect profiles (id, name, locale, engine, running).", json!({}), &[]),
            t!("own_create_profile", "Create a profile. Fingerprint defaults are randomised; engine defaults to the bundled Orbita browser (pass chrome for local Google Chrome).", json!({
                "name": { "type": "string" }, "locale": { "type": "string" }, "start_url": { "type": "string" },
                "engine": { "type": "string", "enum": ["chrome", "orbita", "gologin"] }
            }), &["name"]),
            t!("own_delete_profile", "Stop and delete a profile and its user-data directory.", id(), &["id"]),
            t!("own_set_engine", "Choose the engine: chrome, orbita (bundled patched build) or gologin (needs gologin_id).", json!({
                "id": { "type": "string" }, "engine": { "type": "string", "enum": ["chrome", "orbita", "gologin"] }, "gologin_id": { "type": "string" }
            }), &["id", "engine"]),
            t!("own_start_profile", "Start a profile and return its CDP port.", id(), &["id"]),
            t!("own_stop_profile", "Stop a running profile.", id(), &["id"]),
            t!("own_probe_profile", "Read the live fingerprint of a running profile (cores, memory, timezone, GPU, WebRTC, fonts).", id(), &["id"]),
            t!("own_browse", "Navigate a running profile and return final url and title.", json!({
                "id": { "type": "string" }, "url": { "type": "string" }
            }), &["id", "url"]),
            t!("own_eval", "Evaluate JavaScript in the page; promises are awaited.", json!({
                "id": { "type": "string" }, "expression": { "type": "string" }
            }), &["id", "expression"]),
            t!("own_read", "Read text or HTML of the document or one CSS selector.", json!({
                "id": { "type": "string" }, "selector": { "type": "string" }, "html": { "type": "boolean" }
            }), &["id"]),
            t!("own_click", "Click the first element matching a CSS selector.", json!({
                "id": { "type": "string" }, "selector": { "type": "string" }
            }), &["id", "selector"]),
            t!("own_type", "Set an input/textarea value with native setter and events, then focus it.", json!({
                "id": { "type": "string" }, "selector": { "type": "string" }, "text": { "type": "string" }
            }), &["id", "selector", "text"]),
            t!("own_wait", "Wait for a selector (max 20 s) or a fixed number of milliseconds.", json!({
                "id": { "type": "string" }, "selector": { "type": "string" }, "ms": { "type": "integer" }
            }), &["id"]),
            t!("own_screenshot", "Capture the page as PNG and return the path.", id(), &["id"]),
            t!("own_tabs", "List open tabs of a running profile.", id(), &["id"]),
            t!("own_proxy_set", "Set the proxy policy: mode off|session|sticky, ttl seconds, daily budget seconds.", json!({
                "id": { "type": "string" }, "mode": { "type": "string", "enum": ["off", "session", "sticky"] },
                "ttl": { "type": "integer" }, "daily_seconds": { "type": "integer" }
            }), &["id"]),
            t!("own_proxy_rotate", "Swap to the best healthy proxy for the profile's country now.", id(), &["id"]),
            t!("own_template_save", "Save a profile's fingerprint as a reusable template.", json!({
                "id": { "type": "string" }, "name": { "type": "string" }
            }), &["id", "name"]),
            t!("own_template_new", "Create profiles from a template with drifted seeds/screens/fonts; returns their ids.", json!({
                "name": { "type": "string" }, "count": { "type": "integer" }, "locale": { "type": "string" }
            }), &["name"]),
            t!("own_ext_install", "Install an extension from the Chrome Web Store by its 32-char id; with profile, attach it.", json!({
                "id": { "type": "string" }, "profile": { "type": "string" }
            }), &["id"]),
            t!("own_ext_list", "List extensions installed in the library.", json!({}), &[]),
            t!("own_record_start", "Start recording the profile's screen (~1 fps, 30 min cap).", id(), &["id"]),
            t!("own_record_stop", "Stop recording and return the folder.", id(), &["id"]),
            t!("own_diag", "Write a redacted diagnostics zip for a profile and return its path.", id(), &["id"]),
            t!("own_engine_status", "Engine path, version, hash verdict and whether a newer local build exists.", json!({}), &[]),
            t!("own_engine_pin", "Pin an engine build (newest, or the given version) and rewrite the hash manifest.", json!({
                "version": { "type": "integer" }
            }), &[])
        ] })
    }
    async fn call(&mut self, name: &str, args: &Value) -> Result<String> {
        let sarg = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
        match name {
            "own_list_profiles" => {
                let mut rows = Vec::new();
                for p in profile::list()? {
                    rows.push(format!(
                        "{}\t{}\t{}\t{}\t{}",
                        p.id,
                        p.name,
                        p.fingerprint.locale,
                        if p.engine.is_empty() { "chrome" } else { &p.engine },
                        if self.sessions.contains_key(&p.id) { "running" } else { "stopped" }
                    ));
                }
                Ok(rows.join("\n"))
            }
            "own_create_profile" => {
                let mut p = profile::new_profile(
                    &sarg("name"),
                    "",
                    args.get("locale").and_then(|v| v.as_str()),
                    &args.get("start_url").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                )?;
                p.engine = args
                    .get("engine")
                    .and_then(|v| v.as_str())
                    .unwrap_or("orbita")
                    .to_string();
                profile::save(&p)?;
                Ok(format!("{}\t{}\tengine={}", p.id, p.name, p.engine))
            }
            "own_delete_profile" => {
                let mut p = profile::load(&sarg("id"))?;
                self.stop(&mut p).ok();
                std::fs::remove_dir_all(profile::dir_for(&p.id))?;
                Ok("deleted".into())
            }
            "own_set_engine" => {
                let mut p = profile::load(&sarg("id"))?;
                let engine = sarg("engine");
                p.engine = engine.clone();
                if engine == "gologin" {
                    p.engine_profile = sarg("gologin_id");
                }
                profile::save(&p)?;
                Ok(format!("{} engine={}", p.id, p.engine))
            }
            "own_start_profile" => {
                let p = profile::load(&sarg("id"))?;
                if let Some(s) = self.sessions.get_mut(&p.id) {
                    if s.alive().await {
                        return Ok(format!("{} already running on {}", p.id, s.port));
                    }
                    self.sessions.remove(&p.id);
                }
                let s = session::start(&p).await?;
                let port = s.port;
                self.sessions.insert(p.id.clone(), s);
                Ok(format!("{} on {} (ws available at /json/list)", p.id, port))
            }
            "own_stop_profile" => {
                let mut p = profile::load(&sarg("id"))?;
                self.stop(&mut p)?;
                Ok("stopped".into())
            }
            "own_probe_profile" => {
                let p = profile::load(&sarg("id"))?;
                let port = std::fs::read_to_string(profile::dir_for(&p.id).join("port"))?
                    .trim()
                    .parse::<u16>()?;
                Ok(serde_json::to_string_pretty(&session::probe(&p, port).await?)?)
            }
            "own_browse" => {
                let mut cdp = self.page(&sarg("id")).await?;
                cdp.call("Page.navigate", json!({ "url": sarg("url") })).await?;
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
                while std::time::Instant::now() < deadline {
                    if let Ok(v) = cdp.eval("document.readyState").await {
                        if v.as_str() == Some("complete") {
                            break;
                        }
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                }
                let url = cdp.eval("location.href").await.unwrap_or_default();
                let title = cdp.eval("document.title").await.unwrap_or_default();
                Ok(json!({ "url": url, "title": title }).to_string())
            }
            "own_eval" => {
                let mut cdp = self.page(&sarg("id")).await?;
                let v = cdp.eval(&sarg("expression")).await?;
                Ok(serde_json::to_string_pretty(&v)?)
            }
            "own_read" => {
                let mut cdp = self.page(&sarg("id")).await?;
                let sel = args.get("selector").and_then(|v| v.as_str()).unwrap_or("");
                let prop = if args.get("html").and_then(|v| v.as_bool()).unwrap_or(false) {
                    "outerHTML"
                } else {
                    "innerText"
                };
                let expr = if sel.is_empty() {
                    format!("document.body ? document.body.{prop} : ''")
                } else {
                    format!(
                        "(()=>{{const e=document.querySelector({});return e?e.{prop}:''}})()",
                        serde_json::to_string(sel)?
                    )
                };
                let v = cdp.eval(&expr).await?;
                Ok(v.as_str().unwrap_or_default().to_string())
            }
            "own_click" => {
                let mut cdp = self.page(&sarg("id")).await?;
                let sel = serde_json::to_string(&sarg("selector"))?;
                cdp.eval(&format!(
                    "(()=>{{const e=document.querySelector({sel});if(!e)throw new Error('no element for '+{sel});e.click();return true}})()"
                ))
                .await?;
                Ok("clicked".into())
            }
            "own_type" => {
                let mut cdp = self.page(&sarg("id")).await?;
                let sel = serde_json::to_string(&sarg("selector"))?;
                let text = serde_json::to_string(&sarg("text"))?;
                cdp.eval(&format!(
                    "(()=>{{const e=document.querySelector({sel});if(!e)throw new Error('no element');e.focus();\
                     const set=Object.getOwnPropertyDescriptor(e.constructor.prototype,'value').set;\
                     set.call(e,{text});e.dispatchEvent(new Event('input',{{bubbles:true}}));\
                     e.dispatchEvent(new Event('change',{{bubbles:true}}));return e.value}})()"
                ))
                .await?;
                Ok("typed".into())
            }
            "own_wait" => {
                let mut cdp = self.page(&sarg("id")).await?;
                if let Some(ms) = args.get("ms").and_then(|v| v.as_u64()) {
                    tokio::time::sleep(std::time::Duration::from_millis(ms.min(60_000))).await;
                    return Ok(format!("waited {ms} ms"));
                }
                let sel = serde_json::to_string(&sarg("selector"))?;
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
                while std::time::Instant::now() < deadline {
                    if let Ok(v) = cdp.eval(&format!("!!document.querySelector({sel})")).await {
                        if v.as_bool() == Some(true) {
                            return Ok("found".into());
                        }
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                }
                anyhow::bail!("selector did not appear within 20 s")
            }
            "own_screenshot" => {
                let id = sarg("id");
                let mut cdp = self.page(&id).await?;
                let shot = cdp.call("Page.captureScreenshot", json!({ "format": "png" })).await?;
                let data = shot.get("data").and_then(|v| v.as_str()).unwrap_or("");
                use base64::Engine;
                let bytes = base64::engine::general_purpose::STANDARD.decode(data)?;
                let dir = profile::dir_for(&id).join("shots");
                std::fs::create_dir_all(&dir)?;
                let path = dir.join(format!("{}.png", profile::now()));
                std::fs::write(&path, bytes)?;
                Ok(path.display().to_string())
            }
            "own_tabs" => {
                let id = sarg("id");
                let port: u16 = std::fs::read_to_string(profile::dir_for(&id).join("port"))?
                    .trim()
                    .parse()?;
                let list: Value = reqwest::get(format!("http://127.0.0.1:{port}/json/list"))
                    .await?
                    .json()
                    .await?;
                let mut out = Vec::new();
                for t in list.as_array().cloned().unwrap_or_default() {
                    out.push(format!(
                        "{}\t{}\t{}",
                        t.get("type").and_then(|v| v.as_str()).unwrap_or(""),
                        t.get("title").and_then(|v| v.as_str()).unwrap_or(""),
                        t.get("url").and_then(|v| v.as_str()).unwrap_or("")
                    ));
                }
                Ok(out.join("\n"))
            }
            "own_engine_status" => {
                let mut out = String::new();
                match own::engine_orbita::exe() {
                    Ok(e) => {
                        let v = own::engine_orbita::version_of(&e).map(|v| v.to_string()).unwrap_or_else(|| "?".into());
                        out.push_str(&format!("engine: {}\nversion: {v}\nverified: {}\n", e.display(), own::engine_orbita::verify(&e)));
                    }
                    Err(e) => out.push_str(&format!("no engine: {e}\n")),
                }
                match own::engine_orbita::update_available() {
                    Some(b) => out.push_str(&format!("update available: {} at {} ({})\n", b.version, b.path.display(), b.origin)),
                    None => out.push_str("up to date\n"),
                }
                Ok(out)
            }
            "own_ext_install" => {
                let (dir, name, version) = own::catalog::install_by_id(&sarg("id")).await?;
                let mut out = format!("installed {name} {version} as {dir}");
                if let Some(pid) = args.get("profile").and_then(|v| v.as_str()) {
                    let mut p = profile::load(pid)?;
                    if !p.extensions.contains(&dir) {
                        p.extensions.push(dir.clone());
                    }
                    profile::save(&p)?;
                    out.push_str(&format!("\nattached to {}", p.id));
                }
                Ok(out)
            }
            "own_ext_list" => Ok(profile::library_list().join("\n")),
            "own_template_save" => {
                let p = profile::load(&sarg("id"))?;
                let file = own::template::save(&p, &sarg("name"))?;
                Ok(file.display().to_string())
            }
            "own_template_new" => {
                let t = own::template::load(&sarg("name"))?;
                let count = args.get("count").and_then(|v| v.as_u64()).unwrap_or(1) as usize;
                let locale = args.get("locale").and_then(|v| v.as_str()).map(|s| s.to_string());
                let ids = own::template::instantiate(&t, &t.name, count, locale.as_deref())?;
                Ok(ids.join("\n"))
            }
            "own_proxy_set" => {
                let mut p = profile::load(&sarg("id"))?;
                if let Some(m) = args.get("mode").and_then(|v| v.as_str()) {
                    p.proxy_mode = m.to_string();
                }
                if let Some(t) = args.get("ttl").and_then(|v| v.as_u64()) {
                    p.proxy_ttl = t;
                }
                if let Some(b) = args.get("daily_seconds").and_then(|v| v.as_u64()) {
                    p.proxy_daily_seconds = b;
                }
                profile::save(&p)?;
                Ok(format!("{} mode={} ttl={} budget={}s", p.id, p.proxy_mode, p.proxy_ttl, p.proxy_daily_seconds))
            }
            "own_proxy_rotate" => {
                let mut p = profile::load(&sarg("id"))?;
                let url = own::proxy_rotate::rotate(&mut p)?;
                Ok(url)
            }
            "own_record_start" => {
                let p = profile::load(&sarg("id"))?;
                let dir = own::recorder::begin_capture(&p.id)?;
                Ok(format!("recording -> {}", dir.display()))
            }
            "own_record_stop" => {
                let p = profile::load(&sarg("id"))?;
                match own::recorder::finish(&p.id) {
                    Some(d) => Ok(format!("stopped, {} frames", own::recorder::frames_in(&d))),
                    None => Ok("not recording".into()),
                }
            }
            "own_diag" => {
                let p = profile::load(&sarg("id"))?;
                let path = own::diag::bundle(&p.id)?;
                Ok(path.display().to_string())
            }
            "own_engine_pin" => {
                let want: u32 = args.get("version").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let build = own::engine_orbita::builds()
                    .into_iter()
                    .find(|b| want == 0 || b.version == want)
                    .ok_or_else(|| anyhow::anyhow!("no such build"))?;
                let dest = own::engine_orbita::pin(&build)?;
                Ok(format!("pinned {} -> {}", build.version, dest.display()))
            }
            other => anyhow::bail!("unknown tool {other}"),
        }
    }

    /// Attach to a running profile's page.
    async fn page(&self, id: &str) -> Result<own::cdp::Cdp> {
        let port: u16 = std::fs::read_to_string(profile::dir_for(id).join("port"))
            .map_err(|_| anyhow::anyhow!("profile {id} is not running"))?
            .trim()
            .parse()?;
        own::cdp::Cdp::attach_direct(port).await
    }

    fn stop(&mut self, p: &mut Profile) -> Result<()> {        if let Some(mut s) = self.sessions.remove(&p.id) {
            s.kill();
        }
        let pid = std::fs::read_to_string(profile::dir_for(&p.id).join("pid")).unwrap_or_default();
        if !pid.trim().is_empty() {
            own::sys::kill_pid(pid.trim());
        }
        own::sys::kill_existing(&profile::dir_for(&p.id).join("userdata"));
        std::thread::sleep(std::time::Duration::from_millis(800));
        profile::after_stop(p);
        Ok(())
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    let mut server = Server::new();

    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
        let id = msg.get("id").cloned().unwrap_or(Value::Null);
        let method = msg.get("method").and_then(|m| m.as_str()).unwrap_or("");

        let reply = match method {
            "initialize" => server.ok(
                id,
                json!({
                    "protocolVersion": "2024-11-05",
                    "capabilities": { "tools": {} },
                    "serverInfo": { "name": "own", "version": env!("CARGO_PKG_VERSION") }
                }),
            ),
            "notifications/initialized" | "notifications/cancelled" => continue,
            "ping" => server.ok(id, json!({})),
            "tools/list" => server.ok(id, server.tools()),
            "tools/call" => {
                let name = msg["params"]["name"].as_str().unwrap_or("");
                let args = msg["params"]["arguments"].clone();
                match server.call(name, &args).await {
                    Ok(text) => server.text(id, text, false),
                    Err(e) => server.text(id, format!("{e:#}"), true),
                }
            }
            _ => server.err(id, -32601, "method not found"),
        };
        writeln!(out, "{reply}")?;
        out.flush()?;
    }
    Ok(())
}









