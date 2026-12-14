use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use anyhow::{anyhow, bail, Context, Result};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot, Mutex};
use tokio_tungstenite::tungstenite::Message;

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;
type Sink = futures_util::stream::SplitSink<Ws, Message>;

#[derive(Clone, Default)]
pub struct ProxyCreds {
    pub user: String,
    pub pass: String,
    pub enabled: bool,
}

pub struct Cdp {
    sink: Arc<Mutex<Sink>>,
    pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Value>>>>,
    next_id: AtomicU64,
    session: Arc<Mutex<String>>,
    creds: ProxyCreds,
    pub events: mpsc::UnboundedReceiver<Value>,
    /// Reader task; aborting it drops the stream half so the socket really closes.
    task: Arc<std::sync::OnceLock<tokio::task::JoinHandle<()>>>,
}

impl Drop for Cdp {
    fn drop(&mut self) {
        if let Some(t) = self.task.get() {
            t.abort();
        }
    }
}

impl Cdp {
    pub fn from_socket(ws: Ws, creds: ProxyCreds) -> Self {
        let (sink, mut stream) = ws.split();
        let sink = Arc::new(Mutex::new(sink));
        let pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Value>>>> = Arc::new(Mutex::new(HashMap::new()));
        let (tx, rx) = mpsc::unbounded_channel();
        let pending_reader = pending.clone();
        let sink_reader = sink.clone();
        let auth_id = Arc::new(AtomicU64::new(9_000_000));
        let creds_reader = creds.clone();

        let handle = tokio::spawn(async move {
            while let Some(Ok(frame)) = stream.next().await {
                let text = match frame {
                    Message::Text(t) => t,
                    Message::Binary(b) => String::from_utf8_lossy(&b).into_owned(),
                    Message::Close(_) => break,
                    _ => continue,
                };
                let Ok(v) = serde_json::from_str::<Value>(&text) else { continue };
                if let Some(id) = v.get("id").and_then(|i| i.as_u64()) {
                    if let Some(slot) = pending_reader.lock().await.remove(&id) {
                        let _ = slot.send(v);
                    }
                    continue;
                }
                if creds_reader.enabled {
                    if v.get("method").and_then(|m| m.as_str()) == Some("Fetch.requestPaused") {
                        if let Some(rid) = v.pointer("/params/requestId").and_then(|r| r.as_str()) {
                            let id = auth_id.fetch_add(1, Ordering::Relaxed);
                            let msg = json!({ "id": id, "method": "Fetch.continueRequest", "params": { "requestId": rid } });
                            let _ = sink_reader.lock().await.send(Message::Text(msg.to_string())).await;
                        }
                    }
                }
                if creds_reader.enabled && v.get("method").and_then(|m| m.as_str()) == Some("Fetch.authRequired") {
                    if let Some(rid) = v.pointer("/params/requestId").and_then(|r| r.as_str()) {
                        let id = auth_id.fetch_add(1, Ordering::Relaxed);
                        let msg = json!({
                            "id": id,
                            "method": "Fetch.continueWithAuth",
                            "params": {
                                "requestId": rid,
                                "authChallengeResponse": {
                                    "response": "ProvideCredentials",
                                    "username": creds_reader.user,
                                    "password": creds_reader.pass
                                }
                            }
                        });
                        let _ = sink_reader.lock().await.send(Message::Text(msg.to_string())).await;
                    }
                }
                let _ = tx.send(v);
            }
        });

        let task = Arc::new(std::sync::OnceLock::new());
        let _ = task.set(handle);

        Cdp {
            sink,
            pending,
            next_id: AtomicU64::new(1),
            session: Arc::new(Mutex::new(String::new())),
            creds,
            events: rx,
            task,
        }
    }

    pub async fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);
        let mut msg = json!({ "id": id, "method": method, "params": params });
        let session = self.session.lock().await.clone();
        if !session.is_empty() {
            msg["sessionId"] = json!(session);
        }
        self.sink.lock().await.send(Message::Text(msg.to_string())).await?;
        let v = rx.await.map_err(|_| anyhow!("cdp socket closed"))?;
        if let Some(err) = v.get("error") {
            bail!("{method}: {err}");
        }
        Ok(v.get("result").cloned().unwrap_or(Value::Null))
    }

    /// Leave the target session so another client can drive the page.
    pub async fn detach(&mut self) {
        let session = self.session.lock().await.clone();
        if session.is_empty() {
            return;
        }
        // must go out on the browser channel, not inside the session
        self.session.lock().await.clear();
        let _ = self
            .call("Target.detachFromTarget", json!({ "sessionId": session }))
            .await;
    }

    /// Attach straight to a page's own devtools socket. No target session is
    /// created, so closing the socket really releases the page.
    pub async fn attach_direct(port: u16) -> Result<Self> {
        let list: Value = reqwest::get(format!("http://127.0.0.1:{port}/json/list"))
            .await?
            .json()
            .await?;
        let url = list
            .as_array()
            .and_then(|a| a.iter().find(|t| t.get("type").and_then(|v| v.as_str()) == Some("page")))
            .and_then(|t| t.get("webSocketDebuggerUrl"))
            .and_then(|v| v.as_str())
            .ok_or_else(|| anyhow!("no page target"))?
            .to_string();
        let (ws, _) = tokio_tungstenite::connect_async(&url).await.context("connect cdp")?;
        let mut cdp = Cdp::from_socket(ws, ProxyCreds::default());
        cdp.call("Page.enable", json!({})).await.ok();
        cdp.call("Runtime.enable", json!({})).await.ok();
        Ok(cdp)
    }

    pub async fn attach_page(ws_url: &str, creds: ProxyCreds) -> Result<Self> {
        let (ws, _) = tokio_tungstenite::connect_async(ws_url).await.context("connect cdp")?;
        let mut cdp = Cdp::from_socket(ws, creds);
        let list = cdp.call("Target.getTargets", json!({})).await?;
        let existing = list
            .get("targetInfos")
            .and_then(|t| t.as_array())
            .and_then(|a| a.iter().find(|t| t.get("type").and_then(|v| v.as_str()) == Some("page")))
            .and_then(|t| t.get("targetId").and_then(|v| v.as_str()))
            .map(|s| s.to_string());
        let target = match existing {
            Some(t) => t,
            None => {
                let made = cdp.call("Target.createTarget", json!({ "url": "about:blank" })).await?;
                made.get("targetId").and_then(|v| v.as_str()).unwrap_or_default().to_string()
            }
        };
        let attached = cdp
            .call("Target.attachToTarget", json!({ "targetId": target, "flatten": true }))
            .await?;
        *cdp.session.lock().await =
            attached.get("sessionId").and_then(|v| v.as_str()).unwrap_or_default().to_string();
        cdp.call("Page.enable", json!({})).await.ok();
        cdp.call("Runtime.enable", json!({})).await.ok();
        if cdp.creds.enabled {
            cdp.call("Fetch.enable", json!({ "handleAuthRequests": true, "patterns": [{ "urlPattern": "*" }] }))
                .await
                .ok();
        }
        Ok(cdp)
    }

    pub async fn eval(&mut self, expr: &str) -> Result<Value> {
        let res = self
            .call(
                "Runtime.evaluate",
                json!({ "expression": expr, "awaitPromise": true, "returnByValue": true, "userGesture": true }),
            )
            .await?;
        if let Some(ex) = res.get("exceptionDetails") {
            let msg = ex
                .get("exception")
                .and_then(|e| e.get("description"))
                .or_else(|| ex.get("text"))
                .and_then(|t| t.as_str())
                .unwrap_or("eval failed");
            bail!("js: {msg}");
        }
        Ok(res.get("result").and_then(|r| r.get("value")).cloned().unwrap_or(Value::Null))
    }
}






