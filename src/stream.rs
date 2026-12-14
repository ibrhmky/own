use std::sync::{Arc, Mutex};

use anyhow::Result;
use serde_json::json;

use crate::cdp::Cdp;

/// Latest screencast frame of a running profile, for remote viewing
/// (the local stand-in for GoLogin's Cloud Browser).
pub type Frame = Arc<Mutex<Vec<u8>>>;

pub fn new_frame() -> Frame {
    Arc::new(Mutex::new(Vec::new()))
}

pub async fn pump(port: u16, frame: Frame) -> Result<()> {
    let ver: serde_json::Value = reqwest::get(format!("http://127.0.0.1:{port}/json/version")).await?.json().await?;
    let ws = ver
        .get("webSocketDebuggerUrl")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow::anyhow!("no browser websocket"))?
        .to_string();
    let mut cdp = Cdp::attach_page(&ws, Default::default()).await?;
    cdp.call("Page.enable", json!({})).await.ok();
    cdp.call(
        "Page.startScreencast",
        json!({ "format": "png", "quality": 60, "maxWidth": 1280, "maxHeight": 800, "everyNthFrame": 2 }),
    )
    .await?;

    loop {
        let Some(ev) = cdp.events.recv().await else { break };
        match ev.get("method").and_then(|m| m.as_str()) {
            Some("Page.screencastFrame") => {
                let data = ev.pointer("/params/data").and_then(|d| d.as_str()).unwrap_or("");
                if let Ok(bytes) = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, data) {
                    if let Ok(mut slot) = frame.lock() {
                        *slot = bytes;
                    }
                }
                if let Some(sid) = ev.pointer("/params/sessionId").and_then(|s| s.as_i64()) {
                    cdp.call("Page.screencastFrameAck", json!({ "sessionId": sid })).await.ok();
                }
            }
            Some("Page.screencastVisibilityChanged") => {}
            None => {}
            _ => {}
        }
    }
    Ok(())
}

pub fn viewer_html(id: &str) -> String {
    format!(
        r#"<!doctype html><meta charset="utf-8"><title>own · {id}</title>
<style>html,body{{margin:0;background:#0b0d10;color:#8b97a5;font:13px system-ui}}
img{{display:block;width:100%;height:auto}}#s{{padding:6px 10px}}</style>
<div id="s">live view · <span id="t">connecting</span></div>
<img id="v" src="/api/profiles/{id}/frame">
<script>
const v=document.getElementById('v'),t=document.getElementById('t');
let n=0;
setInterval(()=>{{v.src='/api/profiles/{id}/frame?t='+(++n);}},700);
v.onload=()=>t.textContent='frame '+n;
v.onerror=()=>t.textContent='no frame (profile stopped?)';
</script>"#
    )
}
