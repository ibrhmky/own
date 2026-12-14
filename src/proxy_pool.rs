use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::profile::root;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyEntry {
    pub url: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub country: String,
    #[serde(default)]
    pub latency_ms: u64,
    #[serde(default)]
    pub ok: bool,
    /// probe outcomes so far; the score prefers proven entries
    #[serde(default)]
    pub checks: u32,
    #[serde(default)]
    pub fails: u32,
    /// carries TLS (CONNECT); many free HTTP proxies only forward plain HTTP
    #[serde(default)]
    pub tls: bool,
    #[serde(default)]
    pub checked: String,
    #[serde(default)]
    pub used_seconds: u64,
    /// 0 = unlimited; launch is refused once used reaches it.
    #[serde(default)]
    pub budget_seconds: u64,
}

fn file() -> PathBuf {
    root().join("proxies.json")
}

pub fn load() -> Vec<ProxyEntry> {
    fs::read_to_string(file())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save(list: &[ProxyEntry]) -> Result<()> {
    fs::create_dir_all(root())?;
    fs::write(file(), serde_json::to_vec_pretty(list)?)?;
    Ok(())
}

/// Add entries, one per line ("url" or "label|url"), skipping duplicates.
pub fn add(text: &str) -> Result<usize> {
    let mut list = load();
    let mut n = 0;
    for line in text.lines().map(|l| l.trim()).filter(|l| !l.is_empty()) {
        let (label, url) = match line.split_once('|') {
            Some((l, u)) => (l.trim().to_string(), u.trim().to_string()),
            None => (String::new(), line.to_string()),
        };
        if list.iter().any(|e| e.url == url) {
            continue;
        }
        list.push(ProxyEntry { url, label, country: String::new(), latency_ms: 0, ok: false, tls: false, checks: 0, fails: 0, checked: String::new(), used_seconds: 0, budget_seconds: 0 });
        n += 1;
    }
    save(&list)?;
    Ok(n)
}

pub fn remove(url: &str) -> Result<()> {
    let mut list = load();
    list.retain(|e| e.url != url);
    save(&list)
}

/// Reachability + geo through the proxy itself.
pub async fn check(entry: &ProxyEntry) -> ProxyEntry {
    let mut e = entry.clone();
    e.ok = false;
    e.latency_ms = 0;
    e.checked = crate::profile::now();

    let Some((upstream, user, pass)) = split(&entry.url) else {
        return e;
    };
    // Reuse the injecting proxy so credentials in the URL work.
    let Ok(lp) = crate::proxy::LocalProxy::start(upstream, user, pass).await else {
        return e;
    };
    let client = match reqwest::Proxy::all(format!("http://127.0.0.1:{}", lp.port)) {
        Ok(p) => reqwest::Client::builder().proxy(p).timeout(Duration::from_secs(12)).build(),
        Err(_) => return e,
    };
    let Ok(client) = client else { return e };
    let started = Instant::now();
    match client.get("https://geo.myip.link/").send().await {
        Ok(r) => {
            e.latency_ms = started.elapsed().as_millis() as u64;
            if let Ok(j) = r.json::<serde_json::Value>().await {
                e.country = j.get("country").and_then(|c| c.as_str()).unwrap_or("").to_string();
                e.ok = e.country.len() == 2;
            }
        }
        Err(_) => {}
    }
    // persist the result so the pool carries it
    let mut list = load();
    if let Some(slot) = list.iter_mut().find(|x| x.url == e.url) {
        *slot = e.clone();
        let _ = save(&list);
    }
    e
}

fn split(raw: &str) -> Option<(String, String, String)> {
    let rest = raw.split_once("://").map(|(_, r)| r).unwrap_or(raw);
    match rest.rsplit_once('@') {
        Some((auth, host)) => {
            let (u, p) = auth.split_once(':').unwrap_or((auth, ""));
            Some((host.to_string(), u.to_string(), p.to_string()))
        }
        None => Some((rest.to_string(), String::new(), String::new())),
    }
}

/// Account usage time against the proxy URL a profile used.
pub fn add_usage(url: &str, seconds: u64) {
    let mut list = load();
    if let Some(slot) = list.iter_mut().find(|e| e.url == url) {
        slot.used_seconds = slot.used_seconds.saturating_add(seconds);
        let _ = save(&list);
    }
}
pub fn set_budget(url: &str, seconds: u64) -> Result<()> {
    let mut list = load();
    if let Some(slot) = list.iter_mut().find(|e| e.url == url) {
        slot.budget_seconds = seconds;
    }
    save(&list)
}

/// Error text when the proxy has no budget left.
/// Higher is better: healthy first, TLS-capable next, then latency, penalising
/// entries that failed earlier probes.
pub fn score(e: &ProxyEntry) -> i64 {
    if !e.ok {
        return -1;
    }
    let base = if e.tls { 10_000 } else { 0 };
    base + 4_000 - e.latency_ms.min(4_000) as i64 - (e.fails as i64) * 300
}

pub fn budget_error(url: &str) -> Option<String> {
    load()
        .into_iter()
        .find(|e| e.url == url)
        .filter(|e| e.budget_seconds > 0 && e.used_seconds >= e.budget_seconds)
        .map(|e| format!("proxy budget exhausted ({}/{}s)", e.used_seconds, e.budget_seconds))
}

