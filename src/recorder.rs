//! Session recording: throttled screencast frames plus a manifest, bounded by
//! time and disk. Frames are JPEG-ish (the screencast gives PNG here) and land
//! in `profiles/<id>/rec/<ts>/`.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use serde_json::json;

const MIN_INTERVAL: Duration = Duration::from_millis(900);
const MAX_MINUTES: u64 = 30;
const MAX_BYTES: u64 = 300 * 1024 * 1024;

pub struct Recorder {
    dir: PathBuf,
    started: Instant,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    frames: u32,
    bytes: u64,
    last: Option<Instant>,
}

pub type Handle = Arc<Recorder>;

/// Start a recording directory for a profile.
pub fn start(id: &str) -> Result<Handle> {
    let stamp = crate::profile::now();
    let dir = crate::profile::dir_for(id).join("rec").join(&stamp);
    std::fs::create_dir_all(&dir)?;
    let rec = Arc::new(Recorder {
        dir: dir.clone(),
        started: Instant::now(),
        state: Mutex::new(State::default()),
    });
    std::fs::write(
        dir.join("manifest.json"),
        serde_json::to_string_pretty(&json!({
            "profile": id,
            "started": stamp,
            "format": "png",
            "max_minutes": MAX_MINUTES,
            "frames": []
        }))?,
    )?;
    Ok(rec)
}

impl Recorder {
    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    /// Store one frame unless it is too soon, or the caps are hit. Returns
    /// whether it was written; `false` with `done` means the caps stopped it.
    pub fn push(&self, bytes: &[u8]) -> Result<bool> {
        let mut st = self.state.lock().unwrap();
        if self.started.elapsed() > Duration::from_secs(MAX_MINUTES * 60) || st.bytes > MAX_BYTES {
            return Ok(false);
        }
        if let Some(last) = st.last {
            if last.elapsed() < MIN_INTERVAL {
                return Ok(false);
            }
        }
        let n = st.frames + 1;
        let name = format!("frame-{n:05}.png");
        std::fs::write(self.dir.join(&name), bytes)?;
        st.frames = n;
        st.bytes += bytes.len() as u64;
        st.last = Some(Instant::now());

        // keep the manifest current; it is small and rewritten, not appended
        let manifest = self.dir.join("manifest.json");
        let mut doc: serde_json::Value = std::fs::read_to_string(&manifest)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_else(|| json!({ "frames": [] }));
        if let Some(list) = doc.get_mut("frames").and_then(|f| f.as_array_mut()) {
            list.push(json!({ "file": name, "at_ms": self.started.elapsed().as_millis() as u64 }));
        }
        doc["updated"] = json!(crate::profile::now());
        std::fs::write(manifest, serde_json::to_string_pretty(&doc)?)?;
        Ok(true)
    }

    pub fn frames(&self) -> u32 {
        self.state.lock().unwrap().frames
    }
}

struct Entry {
    rec: Handle,
    task: Option<tokio::task::JoinHandle<()>>,
}

fn registry() -> &'static Mutex<std::collections::HashMap<String, Entry>> {
    static R: std::sync::OnceLock<Mutex<std::collections::HashMap<String, Entry>>> = std::sync::OnceLock::new();
    R.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

pub fn begin(id: &str) -> Result<PathBuf> {
    let mut reg = registry().lock().unwrap();
    if let Some(existing) = reg.get(id) {
        return Ok(existing.rec.dir().to_path_buf());
    }
    let rec = start(id)?;
    let dir = rec.dir().to_path_buf();
    reg.insert(id.to_string(), Entry { rec, task: None });
    Ok(dir)
}

/// Begin recording and drive the capture here, for callers without a pump.
pub fn begin_capture(id: &str) -> Result<PathBuf> {
    let dir = begin(id)?;
    let port = std::fs::read_to_string(crate::profile::dir_for(id).join("port"))
        .ok()
        .and_then(|p| p.trim().parse::<u16>().ok());
    eprintln!("[rec] recording {} -> {}", id, dir.display());
    let Some(port) = port else { return Ok(dir) };
    let mut reg = registry().lock().unwrap();
    if let Some(e) = reg.get_mut(id) {
        if e.task.is_none() {
            let rec = e.rec.clone();
            e.task = Some(tokio::spawn(async move { capture(port, rec).await }));
        }
    }
    Ok(dir)
}

async fn capture(port: u16, rec: Handle) {
    let mut cdp: Option<crate::cdp::Cdp> = None;
    let mut last = std::time::Instant::now();
    loop {
        if cdp.is_none() {
            cdp = match tokio::time::timeout(
                std::time::Duration::from_secs(4),
                crate::cdp::Cdp::attach_direct(port),
            )
            .await
            {
                Ok(Ok(c)) => Some(c),
                Ok(Err(e)) => { eprintln!("[rec] attach failed: {e}"); None }
                Err(_) => None,
            };
            if let Some(c) = cdp.as_mut() {
                let _ = c
                    .call(
                        "Page.startScreencast",
                        json!({ "format": "png", "quality": 55, "maxWidth": 960, "maxHeight": 600 }),
                    )
                    .await;
                last = std::time::Instant::now();
            }
        }
        let Some(c) = cdp.as_mut() else {
            tokio::time::sleep(Duration::from_millis(1200)).await;
            continue;
        };

        // change-driven frames, with a slow screenshot fallback for static pages
        let ev = tokio::select! {
            ev = c.events.recv() => ev,
            _ = tokio::time::sleep(Duration::from_secs(2)) => {
                if last.elapsed() >= Duration::from_secs(2) {
                    let shot = tokio::time::timeout(
                        Duration::from_secs(3),
                        c.call("Page.captureScreenshot", json!({ "format": "png" })),
                    )
                    .await;
                    if let Ok(Ok(shot)) = shot {
                        let data = shot.get("data").and_then(|d| d.as_str()).unwrap_or("");
                        use base64::Engine as _;
                        if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(data) {
                            if rec.push(&bytes).unwrap_or(false) {
                                last = std::time::Instant::now();
                            }
                        }
                    }
                }
                continue;
            }
        };

        match ev {
            Some(v) if v.get("method").and_then(|m| m.as_str()) == Some("Page.screencastFrame") => {
                let data = v.pointer("/params/data").and_then(|d| d.as_str()).unwrap_or("");
                use base64::Engine as _;
                if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(data) {
                    if rec.push(&bytes).unwrap_or(false) {
                        last = std::time::Instant::now();
                    }
                }
                if let Some(sid) = v.pointer("/params/sessionId").and_then(|s| s.as_i64()) {
                    let _ = c.call("Page.screencastFrameAck", json!({ "sessionId": sid })).await;
                }
            }
            Some(_) => {}
            None => { cdp = None; }
        }
    }
}
pub fn finish(id: &str) -> Option<PathBuf> {
    let entry = registry().lock().unwrap().remove(id)?;
    if let Some(t) = entry.task {
        t.abort();
    }
    let dir = entry.rec.dir().to_path_buf();
    let manifest = dir.join("manifest.json");
    if let Ok(text) = std::fs::read_to_string(&manifest) {
        if let Ok(mut doc) = serde_json::from_str::<serde_json::Value>(&text) {
            doc["stopped"] = json!(crate::profile::now());
            let _ = std::fs::write(&manifest, serde_json::to_string_pretty(&doc).unwrap_or_default());
        }
    }
    Some(dir)
}

pub fn active(id: &str) -> Option<Handle> {
    registry().lock().unwrap().get(id).map(|e| e.rec.clone())
}

/// Count written frames in a recording directory.
pub fn frames_in(dir: &std::path::Path) -> u32 {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with("frame-"))
                .count() as u32
        })
        .unwrap_or(0)
}















