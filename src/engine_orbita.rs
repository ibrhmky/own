//! Standalone Orbita engine: a local licence server that satisfies
//! `gologin/license/secure_auth.cc`, so the patched Chromium runs with no
//! GoLogin account and no GoLogin app.
//!
//! The exchange is a X25519 `crypto_box` handshake:
//!
//! 1. browser `POST /browser/features/{id}/profile-params-session-token`
//!    with `{machineId, pubKey}` and `Authorization: Bearer <run token>`
//! 2. server answers encrypted `{message, nonce}` plus `passkey_key` and a
//!    session JWT whose `pubKey` claim carries the server public key
//! 3. browser sends `{"message": "Hello from Orbita"}` to the same endpoint,
//!    then `"passkey_key"` to `<new_beautiful_endpoint>`; the answer arrives
//!    inside the encrypted payload
//!
//! The run token's signature is never verified (`jwt_validator.cc`: "Signature
//! verification passed (not implemented, always true)"), only its shape and
//! `exp`, so any forged HS256 token with a future expiry is accepted.
//!
//! The `api_domain` pref is validated against
//! `^https?://([a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]{2,}(:\d+)?$`, which
//! rejects a bare `127.0.0.1` or `localhost`; we therefore publish
//! `http://127.0.0.1.localhost:<port>` (resolves to loopback, no DNS needed).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{Context, Result};
use crypto_box::aead::Aead;
use crypto_box::{PublicKey, SalsaBox, SecretKey};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::profile::Profile;

struct Session {
    client: PublicKey,
    server: SecretKey,
}

#[derive(Default)]
struct State {
    sessions: HashMap<String, Session>,
}

static PORT: OnceLock<u16> = OnceLock::new();

/// Preferences document handed to the engine when it fetches profile params.
/// Set per launch; the engine prefers these over the copy on disk.
static PAYLOAD: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

fn b64u(raw: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw)
}

/// Forged session token. Only shape and `exp` are checked; the signature is
/// literal filler.
fn session_token(server_pub_hex: &str) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let head = b64u(br#"{"alg":"HS256","typ":"JWT"}"#);
    let payload = json!({
        "exp": now + 30 * 24 * 3600,
        "iat": now,
        "sub": "own",
        "pubKey": server_pub_hex,
    });
    format!("{head}.{}.c2ln", b64u(payload.to_string().as_bytes()))
}

fn random32() -> [u8; 32] {
    use rand::RngCore;
    let mut buf = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut buf);
    buf
}

fn random24() -> [u8; 24] {
    use rand::RngCore;
    let mut buf = [0u8; 24];
    rand::thread_rng().fill_bytes(&mut buf);
    buf
}

/// One-shot HTTP request reader: request line, headers, then `content-length` bytes.
async fn read_request(sock: &mut TcpStream) -> Option<(String, String)> {
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while head.len() < 16 * 1024 {
        let n = sock.read(&mut byte).await.ok()?;
        if n == 0 {
            return None;
        }
        head.push(byte[0]);
        if head.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    let head = String::from_utf8_lossy(&head).to_string();
    let path = head.lines().next()?.split_whitespace().nth(1)?.to_string();

    let len = head
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);

    let mut body = vec![0u8; len];
    if len > 0 {
        sock.read_exact(&mut body).await.ok()?;
    }
    Some((path, String::from_utf8_lossy(&body).to_string()))
}

async fn handle(mut sock: TcpStream, state: Arc<Mutex<State>>) {
    let Some((path, body)) = read_request(&mut sock).await else {
        return;
    };
    let log_on = std::env::var("OWN_LIC_LOG").is_ok();
    let mut log = |s: &str| {
        if log_on {
            use std::io::Write;
            let p = std::env::temp_dir().join("own-lic.log");
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
                let _ = writeln!(f, "{s}");
            }
        }
    };
    log(&format!("{path} :: {}", &body[..body.len().min(200)]));
    let req: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let reply: Value = if path.contains("profile-params-session-token") {
        let client_hex = req.get("pubKey").and_then(|v| v.as_str()).unwrap_or("");
        match hex::decode(client_hex).ok().and_then(|b| <[u8; 32]>::try_from(b).ok()) {
            Some(client) => {
                let client = PublicKey::from(client);
                let server = SecretKey::from(random32());
                let server_pub = hex::encode(server.public_key().as_bytes());
                let nonce = random24();
                let box_ = SalsaBox::new(&client, &server);
                let msg = box_
                    .encrypt((&nonce).into(), br#"{"passkey":"own"}"#.as_slice())
                    .unwrap_or_default();
                let machine = req.get("machineId").and_then(|v| v.as_str()).unwrap_or("x");
                state.lock().unwrap().sessions.insert(
                    machine.to_string(),
                    Session { client, server },
                );
                json!({
                    "message": hex::encode(msg),
                    "nonce": hex::encode(nonce),
                    "passkey_key": server_pub,
                    "token": session_token(&server_pub),
                })
            }
            None => json!({ "message": null, "nonce": null }),
        }
    } else if path.contains("new_beautiful_endpoint") || path.contains("profile-params-for-orbita") {
        let machine = req.get("machineId").and_then(|v| v.as_str()).unwrap_or("x");
        let guard = state.lock().unwrap();
        let opened = guard.sessions.get(machine).and_then(|s| {
            let nonce: [u8; 24] = hex::decode(req.get("nonce")?.as_str()?).ok()?.try_into().ok()?;
            let msg = hex::decode(req.get("message")?.as_str()?).ok()?;
            SalsaBox::new(&s.client, &s.server)
                .decrypt((&nonce).into(), msg.as_ref())
                .ok()
                .map(|p| String::from_utf8_lossy(&p).to_string())
        });
        match (opened, guard.sessions.get(machine)) {
            (Some(plain), Some(s)) => {
                // The browser asks for the profile passkey by name; everything
                // else is an ordinary preferences fetch.
                let doc_for = |path: &str| -> Option<String> {
                    let guard = PAYLOAD.lock().unwrap();
                    let map = guard.as_ref()?;
                    map.iter()
                        .find(|(id, _)| path.contains(id.as_str()))
                        .map(|(_, v)| v.clone())
                };
                let payload = if plain.trim() == "passkey_key" {
                    // the passkey reply carries the profile document too
                    let mut doc: Value = doc_for(&path)
                        .and_then(|p| serde_json::from_str(&p).ok())
                        .unwrap_or_else(|| json!({}));
                    doc["passkey_key"] = json!(hex::encode(random32()));
                    doc.to_string()
                } else {
                    doc_for(&path).unwrap_or_else(|| "{}".to_string())
                };
                log(&format!("payload: {}", &payload[..payload.len().min(4000)]));
                let nonce = random24();
                let msg = SalsaBox::new(&s.client, &s.server)
                    .encrypt((&nonce).into(), payload.as_bytes())
                    .unwrap_or_default();
                json!({
                    "message": hex::encode(msg),
                    "nonce": hex::encode(nonce),
                    "passkey_key": hex::encode(random32())
                })
            }
            _ => json!({ "message": null, "nonce": null }),
        }
    } else {
        json!({})
    };

    let body = reply.to_string();
    let head = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    let _ = sock.write_all(head.as_bytes()).await;
    let _ = sock.write_all(body.as_bytes()).await;
}

async fn serve(listener: TcpListener, state: Arc<Mutex<State>>) {
    loop {
        if let Ok((sock, _)) = listener.accept().await {
            let state = state.clone();
            tokio::spawn(handle(sock, state));
        }
    }
}

/// Start the licence server once per process and return its port.
pub async fn licence_port() -> Result<u16> {
    if let Some(p) = PORT.get() {
        return Ok(*p);
    }
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    eprintln!("[lic] listening on {port}");
    let _ = PORT.set(port);
    tokio::spawn(serve(listener, Arc::new(Mutex::new(State::default()))));
    Ok(port)
}

pub struct Build {
    pub version: u32,
    pub path: PathBuf,
    pub origin: String,
}

fn engine_roots() -> Vec<(PathBuf, String)> {
    let mut roots = Vec::new();
    if let Ok(me) = std::env::current_exe() {
        if let Some(dir) = me.parent() {
            roots.push((dir.join("engine"), "bundled".to_string()));
            roots.push((dir.join("..").join("..").join("engine"), "bundled".to_string()));
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        roots.push((PathBuf::from(local).join("OwnBrowser").join("engine"), "bundled".to_string()));
    }
    if let Ok(home) = std::env::var("USERPROFILE") {
        roots.push((PathBuf::from(home).join(".gologin").join("browser"), "gologin".to_string()));
    }
    if let Ok(dir) = std::env::var("OWN_ENGINE_DIR") {
        roots.push((PathBuf::from(dir), "bundled".to_string()));
    }
    roots
}

/// Every build we can see, newest first. `origin` tells where it came from:
/// a build under `.gologin` appears when their app updates itself.
pub fn builds() -> Vec<Build> {
    let mut out: Vec<Build> = Vec::new();
    for (root, origin) in engine_roots() {
        let Ok(rd) = std::fs::read_dir(&root) else { continue };
        for dir in rd.flatten() {
            let name = dir.file_name().to_string_lossy().to_string();
            let Some(ver) = name.strip_prefix("orbita-browser-") else { continue };
            let Ok(ver) = ver.parse::<u32>() else { continue };
            if dir.path().join("chrome.exe").is_file() {
                out.push(Build { version: ver, path: dir.path(), origin: origin.clone() });
            }
        }
    }
    out.sort_by(|a, b| b.version.cmp(&a.version));
    out.dedup_by(|a, b| a.path == b.path);
    out
}

/// A build newer than the one currently in use, if any.
pub fn update_available() -> Option<Build> {
    let current = exe().ok().and_then(|e| version_of(&e))?;
    builds().into_iter().find(|b| b.version > current)
}

pub fn version_of(exe: &std::path::Path) -> Option<u32> {
    exe.ancestors()
        .filter_map(|a| a.file_name()?.to_str())
        .find_map(|n| n.strip_prefix("orbita-browser-")?.parse::<u32>().ok())
}

/// Install a build into our own engine directory, rotate the previous pin and
/// rewrite the hash manifest, so an update is an explicit act with evidence.
pub fn pin(build: &Build) -> Result<PathBuf> {
    let root = engine_dir()?;
    let dest = root.join(format!("orbita-browser-{}", build.version));
    // copy beside first: the source may be the very directory we replace
    let tmp = root.join(format!(".tmp-{}", build.version));
    let _ = std::fs::remove_dir_all(&tmp);
    copy_tree(&build.path, &tmp)?;
    if dest.exists() && dest != build.path {
        std::fs::remove_dir_all(&dest)?;
    } else if dest == build.path {
        // already in place and now duplicated in tmp
        std::fs::remove_dir_all(&dest)?;
    }
    std::fs::rename(&tmp, &dest)?;

    // keep the three newest builds for rollback; older ones and legacy old-* go
    let mut versions: Vec<(u32, PathBuf)> = Vec::new();
    for other in std::fs::read_dir(&root)?.flatten() {
        let name = other.file_name().to_string_lossy().to_string();
        if name.starts_with("old-") || name.starts_with(".tmp-") {
            let _ = std::fs::remove_dir_all(other.path());
            continue;
        }
        if let Some(v) = name.strip_prefix("orbita-browser-").and_then(|v| v.parse::<u32>().ok()) {
            versions.push((v, other.path()));
        }
    }
    versions.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in versions.iter().skip(3) {
        let _ = std::fs::remove_dir_all(path);
    }

    write_manifest_all(&root, &versions.into_iter().take(3).collect::<Vec<_>>())?;
    Ok(dest)
}

fn write_manifest_all(root: &std::path::Path, builds: &[(u32, PathBuf)]) -> Result<()> {
    let mut text = String::new();
    for (ver, dir) in builds {
        let sub = format!("orbita-browser-{ver}");
        if let Some(h) = sha256(&dir.join("chrome.exe")) {
            text.push_str(&format!("{h}  {sub}/chrome.exe\n"));
        }
        if let Ok(rd) = std::fs::read_dir(dir) {
            for d in rd.flatten() {
                let dll = d.path().join("chrome.dll");
                if dll.is_file() {
                    if let Some(h) = sha256(&dll) {
                        let name = d.file_name().to_string_lossy().to_string();
                        text.push_str(&format!("{h}  {sub}/{name}/chrome.dll\n"));
                    }
                }
            }
        }
    }
    std::fs::write(root.join("engine.sha256"), text)?;
    Ok(())
}

/// Resolve a specific pinned version, falling back to the newest build.
pub fn exe_for(pin: &str) -> Result<PathBuf> {
    if pin.is_empty() {
        return exe();
    }
    let want: u32 = pin.parse().unwrap_or(0);
    builds()
        .into_iter()
        .find(|b| b.version == want)
        .map(|b| b.path.join("chrome.exe"))
        .ok_or_else(|| anyhow::anyhow!("pinned engine {pin} is not installed"))
}

/// Where our own engine builds live (next to the app or in the dev tree).
pub fn engine_dir() -> Result<PathBuf> {
    if let Ok(dir) = std::env::var("OWN_ENGINE_DIR") {
        std::fs::create_dir_all(&dir).ok();
        return Ok(PathBuf::from(dir));
    }
    let me = std::env::current_exe()?;
    let dir = me.parent().context("no exe dir")?;
    let bundled = dir.join("engine");
    if bundled.exists() {
        return Ok(bundled);
    }
    let dev = dir.join("..").join("..").join("engine");
    if dev.exists() {
        return Ok(dev);
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let p = PathBuf::from(local).join("OwnBrowser").join("engine");
        std::fs::create_dir_all(&p).ok();
        return Ok(p);
    }
    Ok(bundled)
}

fn copy_tree(from: &std::path::Path, to: &std::path::Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)?.flatten() {
        let src = entry.path();
        let dst = to.join(entry.file_name());
        if src.is_dir() {
            copy_tree(&src, &dst)?;
        } else {
            std::fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

fn write_manifest(root: &std::path::Path, dest: &std::path::Path) -> Result<()> {
    let sub = dest.file_name().context("dest name")?.to_string_lossy().to_string();
    let mut entries = vec![(format!("{sub}/chrome.exe"), dest.join("chrome.exe"))];
    if let Ok(rd) = std::fs::read_dir(dest) {
        for d in rd.flatten() {
            let dll = d.path().join("chrome.dll");
            if dll.is_file() {
                let name = d.file_name().to_string_lossy().to_string();
                entries.push((format!("{sub}/{name}/chrome.dll"), dll));
            }
        }
    }
    let mut text = String::new();
    for (rel, path) in entries {
        if let Some(h) = sha256(&path) {
            text.push_str(&format!("{h}  {rel}\n"));
        }
    }
    std::fs::write(root.join("engine.sha256"), text)?;
    Ok(())
}

/// SHA-256 of a file, streaming.
fn sha256(path: &std::path::Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let mut f = std::fs::File::open(path).ok()?;
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h).ok()?;
    Some(hex::encode(h.finalize()))
}

/// Compare the shipped binary with `engine.sha256` (written at packaging time).
/// A mismatch means the engine was swapped or updated underneath us.
fn verify_bundle(root: &std::path::Path) -> bool {
    let Ok(text) = std::fs::read_to_string(root.join("engine.sha256")) else {
        return true; // no manifest: nothing to pin
    };
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let (Some(want), Some(rel)) = (it.next(), it.next()) else { continue };
        let Some(have) = sha256(&root.join(rel)) else {
            return false;
        };
        if have != want {
            eprintln!("[engine] hash mismatch for {rel}: bundle changed");
            return false;
        }
    }
    true
}

/// Public wrapper used by status tools: does this binary match the manifest?
pub fn verify(exe: &std::path::Path) -> bool {
    match exe.parent() {
        Some(root) => verify_bundle(root),
        None => false,
    }
}

/// Locate the patched binary: `OWN_ORBITA`, a bundled `engine/` next to the
/// exe (or two levels up in a dev tree), then an installed GoLogin copy.
pub fn exe() -> Result<PathBuf> {
    if let Ok(p) = std::env::var("OWN_ORBITA") {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Ok(p);
        }
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(me) = std::env::current_exe() {
        if let Some(dir) = me.parent() {
            roots.push(dir.join("engine"));
            roots.push(dir.join("..").join("..").join("engine"));
        }
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        roots.push(PathBuf::from(local).join("OwnBrowser").join("engine"));
    }
    if let Ok(home) = std::env::var("USERPROFILE") {
        roots.push(PathBuf::from(home).join(".gologin").join("browser"));
    }
    for root in roots {
        if let Some(found) = newest_in(&root) {
            if !verify_bundle(&root) {
                eprintln!("[engine] warning: {} differs from the shipped hash", found.display());
            }
            return Ok(found);
        }
    }
    anyhow::bail!(
        "no Orbita build found; expected engine\\orbita-browser-*\\chrome.exe next to the exe"
    )
}

fn newest_in(root: &std::path::Path) -> Option<PathBuf> {
    let mut best: Option<(u32, PathBuf)> = None;
    for dir in std::fs::read_dir(root).ok()?.flatten() {
        let name = dir.file_name().to_string_lossy().to_string();
        let Some(ver) = name.strip_prefix("orbita-browser-") else {
            continue;
        };
        let Ok(ver) = ver.parse::<u32>() else { continue };
        let candidate = dir.path().join("chrome.exe");
        if candidate.is_file() && best.as_ref().map(|(b, _)| ver > *b).unwrap_or(true) {
            best = Some((ver, candidate));
        }
    }
    best.map(|(_, p)| p)
}

/// Pick a hostname that the browser can resolve for the licence check. The
/// `api_domain` regex needs dots and an alphabetic TLD, so `127.0.0.1` is not
/// enough; `own.local` (hosts file) works offline, the wildcard resolvers cover
/// a machine without one.
fn licence_host(port: u16) -> Result<String> {
    use std::net::ToSocketAddrs;

    let mut candidates = Vec::new();
    if let Ok(d) = std::env::var("OWN_LIC_DOMAIN") {
        candidates.push(d);
    }
    for c in ["own.local", "127.0.0.1.nip.io", "127.0.0.1.sslip.io"] {
        candidates.push(c.to_string());
    }
    for c in candidates {
        let resolves = (c.as_str(), port)
            .to_socket_addrs()
            .map(|mut i| i.next().is_some())
            .unwrap_or(false);
        if resolves {
            return Ok(c);
        }
    }
    anyhow::bail!(
        "no licence hostname resolves; add `127.0.0.1 own.local` to your hosts file or set OWN_LIC_DOMAIN"
    )
}

/// Real reachability test: many proxies accept the TCP connection and then
/// fail the tunnel, so ask for a URL through them.
async fn proxy_alive(spec: &str) -> bool {
    let Ok(proxy) = reqwest::Proxy::all(spec) else {
        return false;
    };
    let Ok(client) = reqwest::Client::builder()
        .proxy(proxy)
        .timeout(std::time::Duration::from_secs(3))
        .build()
    else {
        return false;
    };
    client
        .get("http://gstatic.com/generate_204")
        .send()
        .await
        .map(|r| r.status().is_success() || r.status().as_u16() == 204)
        .unwrap_or(false)
}

/// The renderer sandbox needs read access on the binary; a GoLogin-installed
/// tree often lacks the `ALL APPLICATION PACKAGES` / `Users` ACEs that stock
/// Chrome has, and pages then die with `STATUS_BREAKPOINT`. Grant them once.
fn ensure_acl(exe: &std::path::Path) -> Result<()> {
    let root = exe.parent().context("binary has no directory")?;
    let marker = root.join(".own-acl");
    if marker.exists() {
        return Ok(());
    }
    for sid in ["*S-1-15-2-1:(OI)(CI)(RX)", "*S-1-5-32-545:(OI)(CI)(RX)"] {
        let mut c = std::process::Command::new("icacls");
        crate::sys::hidden(&mut c);
        let _ = c
            .arg(root)
            .arg("/grant")
            .arg(sid)
            .arg("/T")
            .arg("/C")
            .arg("/Q")
            .output();
    }
    let _ = std::fs::write(&marker, b"");
    Ok(())
}

/// Hostname/IP part of a proxy URL such as `http://user:pass@host:port`.
fn proxy_host(spec: &str) -> String {
    let s = spec.split("://").last().unwrap_or(spec);
    let s = s.rsplit('@').next().unwrap_or(s);
    if let Some(rest) = s.strip_prefix('[') {
        return rest.split(']').next().unwrap_or("").trim().to_string();
    }
    s.split(':').next().unwrap_or("").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::proxy_host;

    #[test]
    fn proxy_host_extracts_host_from_all_forms() {
        assert_eq!(proxy_host("http://20.98.234.24:8080"), "20.98.234.24");
        assert_eq!(proxy_host("20.98.234.24:8080"), "20.98.234.24");
        assert_eq!(proxy_host("http://user:pass@proxy.example:3128"), "proxy.example");
        assert_eq!(proxy_host("socks5://[::1]:1080"), "::1");
    }
}

/// Prepare the profile for the licence check and launch the patched browser.
pub async fn start(p: &Profile, proxy_server: &str) -> Result<(std::process::Child, u16)> {
    let exe = if p.engine_pin.is_empty() { exe()? } else { exe_for(&p.engine_pin)? };
    if let Some(b) = update_available() {
        eprintln!("[engine] newer build available: {} at {} (own engine pin {})", b.version, b.path.display(), b.version);
    }
    ensure_acl(&exe)?;
    let port = licence_port().await?;
    let host = licence_host(port)?;

    // A dead proxy would leave the profile on an error page, and the resolver
    // rule below only works when something resolves names.
    let mut proxy_server = proxy_server.to_string();
    if !proxy_server.is_empty() && !proxy_alive(&proxy_server).await {
        crate::activity::log("engine", &p.id, "proxy unreachable, launching direct");
        proxy_server.clear();
    }
    let proxy_server = proxy_server.as_str();

    // The engine reads the licence data from its own prefs, not argv.
    crate::prefs::write_prefs(p)?;
    let dir = crate::profile::dir_for(&p.id).join("userdata");
    let default = dir.join("Default");
    let path = default.join("Preferences");
    let mut root: serde_json::Map<String, Value> = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let mut g = root
        .remove("gologin")
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    g.insert(
        "api_domain".into(),
        json!(format!("http://{host}:{port}")),
    );
    g.insert("profile_id".into(), json!(p.id));
    let run_token = session_token("pending");
    g.insert("profile_token".into(), json!(run_token));
    g.insert("userId".into(), json!("own"));
    g.insert("userPlanName".into(), json!("Forever Free"));
    root.insert("gologin".into(), Value::Object(g.clone()));
    std::fs::write(&path, serde_json::to_vec_pretty(&Value::Object(root))?)?;

    // The engine asks the licence server for the profile parameters and lets
    // them win over the copy on disk, so serve the same block back.
    let shape = std::env::var("OWN_LIC_SHAPE").unwrap_or_else(|_| "cloud".into());
    let payload = if shape == "none" {
        "{}".to_string()
    } else {
        // The engine parses the fetched document into its own typed profile, so
        // it has to be the cloud schema rather than the pref keys.
        let mut doc = json!({});
        crate::engine_gologin::apply(&mut doc, p);
        doc.to_string()
    };
    PAYLOAD
        .lock()
        .unwrap()
        .get_or_insert_with(HashMap::new)
        .insert(p.id.clone(), payload);

    // A renderer that crashed in an earlier run is restored as a zombie target
    // that never answers CDP; start from a clean session instead of it.
    for f in ["Sessions", "Current Session", "Current Tabs", "Last Session", "Last Tabs"] {
        let _ = std::fs::remove_dir_all(default.join(f));
        let _ = std::fs::remove_file(default.join(f));
    }

    // Its presence alone clears the exit-403 gate.
    std::fs::write(dir.join("orbita.config"), b"{}")?;

    // The switches the GoLogin manager itself passes to this build. The IP
    // policy is what makes ICE publish a public (srflx) candidate instead of
    // local ones; `--font-masking-mode` drives the C++ glyph masking.
    let mut extra = vec![
        "--webrtc-ip-handling-policy=default_public_interface_only".to_string(),
        "--font-masking-mode=1".to_string(),
    ];
    // Their telemetry answers nothing we use; point it at loopback so it fails
    // locally. With a proxy, everything else resolves into the void except the
    // licence host, which has to stay reachable.
    let mut rules = "MAP orbita-telemetry.gologin.com 127.0.0.1".to_string();
    if proxy_server.is_empty() {
        // without this the engine installs an empty proxy and every request dies
        extra.push("--no-proxy-server".to_string());
    } else {
        // The wildcard MAP also matches the proxy host itself; without an
        // explicit EXCLUDE Chromium resolves the proxy to 0.0.0.0:port and
        // every page fails with ERR_PROXY_CONNECTION_FAILED.
        let phost = proxy_host(proxy_server);
        rules.push_str(" , MAP * 0.0.0.0");
        if !phost.is_empty() {
            rules.push_str(&format!(" , EXCLUDE {phost}"));
        }
        rules.push_str(" , EXCLUDE 127.0.0.1 , EXCLUDE localhost");
        rules.push_str(&format!(" , EXCLUDE {host} , EXCLUDE api.gologin.com"));
    }
    extra.push(format!("--host-resolver-rules={rules}"));
    // older builds only read the token from argv
    extra.push(format!("--gologin-run-token={run_token}"));
    extra.push(format!("--gologin-profile-token={run_token}"));

    crate::launch::launch_with(&exe, p, proxy_server, false, &extra)
}



















