use std::io;
use std::sync::Arc;

use anyhow::{Context, Result};
use base64::Engine;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// Local auth-injecting forward proxy.
///
/// Chrome ignores `user:pass` inside `--proxy-server`, so we listen locally,
/// forward to the upstream proxy and add the Proxy-Authorization header.
pub struct LocalProxy {
    pub port: u16,
    handle: tokio::task::JoinHandle<()>,
}

impl LocalProxy {
    pub async fn start(upstream: String, user: String, pass: String) -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let port = listener.local_addr()?.port();
        let auth = format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"))
        );
        let upstream = Arc::new(upstream);
        let auth = Arc::new(auth);
        let handle = tokio::spawn(async move {
            loop {
                let Ok((client, _)) = listener.accept().await else { return };
                let upstream = upstream.clone();
                let auth = auth.clone();
                tokio::spawn(async move {
                    let _ = pipe(client, &upstream, &auth).await;
                });
            }
        });
        Ok(LocalProxy { port, handle })
    }
}

impl Drop for LocalProxy {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

async fn pipe(mut client: TcpStream, upstream: &str, auth: &str) -> io::Result<()> {
    // Read the request head (CONNECT or plain absolute-URI request).
    let mut buf = vec![0u8; 16384];
    let n = client.read(&mut buf).await?;
    if n == 0 {
        return Ok(());
    }
    let raw = String::from_utf8_lossy(&buf[..n]).to_string();
    let split = raw.find("\r\n\r\n").map(|i| i + 4).unwrap_or(raw.len());
    let (head, rest) = raw.split_at(split);
    if head.is_empty() {
        return Ok(());
    }
    let first = head.lines().next().unwrap_or_default().to_string();
    let is_connect = first.starts_with("CONNECT");

    let mut rebuilt: Vec<String> = head
        .lines()
        .filter(|l| !l.to_ascii_lowercase().starts_with("proxy-authorization:"))
        .map(|l| l.to_string())
        .collect();
    while rebuilt.last().map(|l| l.is_empty()).unwrap_or(false) {
        rebuilt.pop();
    }
    rebuilt.push(format!("Proxy-Authorization: {auth}"));
    let out = format!("{}\r\n\r\n", rebuilt.join("\r\n"));

    let mut up = match TcpStream::connect(upstream).await {
        Ok(s) => s,
        Err(e) => {
            let _ = client
                .write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n")
                .await;
            return Err(e);
        }
    };
    up.write_all(out.as_bytes()).await?;

    if is_connect {
        // Never claim the tunnel before the upstream agrees; Chrome would send
        // TLS into a 407 body otherwise.
        let mut resp = Vec::new();
        loop {
            let mut byte = [0u8; 1];
            if up.read(&mut byte).await? == 0 {
                break;
            }
            resp.push(byte[0]);
            if resp.ends_with(b"\r\n\r\n") || resp.len() > 8192 {
                break;
            }
        }
        let text = String::from_utf8_lossy(&resp).to_string();
        if !text.starts_with("HTTP/") || !text.contains(" 200") {
            client.write_all(&resp).await?;
            return Ok(());
        }
        client.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n").await?;
    }

    if !rest.is_empty() {
        up.write_all(rest.as_bytes()).await?;
    }

    let (mut cr, mut cw) = client.into_split();
    let (mut ur, mut uw) = up.into_split();
    let a = tokio::io::copy(&mut cr, &mut uw);
    let b = tokio::io::copy(&mut ur, &mut cw);
    let _ = tokio::try_join!(a, b);
    Ok(())
}

/// Parse `http://user:pass@host:port` into (host:port, user, pass).
pub fn split_proxy_spec(raw: &str) -> Result<(String, String, String)> {
    let rest = raw.split_once("://").map(|(_, r)| r).unwrap_or(raw);
    let (auth, host) = rest.rsplit_once('@').context("proxy needs user:pass@host:port")?;
    let (user, pass) = auth.split_once(':').unwrap_or((auth, ""));
    Ok((host.to_string(), user.to_string(), pass.to_string()))
}
