use std::collections::HashSet;
use std::time::{Duration, Instant};

use anyhow::Result;
use futures_util::stream::{self, StreamExt};

use crate::proxy_pool::{self, ProxyEntry};

/// Public, key-less proxy list endpoints.
const SOURCES: &[&str] = &[
    "https://api.proxyscrape.com/v4/free-proxy-list/get?request=display_proxies&protocol=http&proxy_format=ipport&format=text",
    "https://raw.githubusercontent.com/TheSpeedX/PROXY-List/master/http.txt",
    "https://raw.githubusercontent.com/monosans/proxy-list/main/proxies/http.txt",
    "https://raw.githubusercontent.com/clarkm-js/proxy-list/master/proxy-list-raw.txt",
    "https://www.proxy-list.download/api/v1/get?type=http",
    "https://openproxylist.geonode.com/api/proxy-list?limit=100&page=1&sort_by=lastChecked&sort_type=desc&protocols=http",
];

fn parse_hosts(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let l = line.trim().trim_matches('"').trim_end_matches(',');
        // spys.me style: "1.2.3.4:8080 RU" — keep only the endpoint
        let l = l.split_whitespace().next().unwrap_or("");
        // keep an explicit scheme (socks5://…), default to plain host:port
        let (scheme, rest) = match l.split_once("://") {
            Some((s, r)) => (Some(s), r),
            None => (None, l),
        };
        let Some((host, port)) = rest.rsplit_once(':') else { continue };
        let ok_host = host.split('.').count() == 4 && host.chars().all(|c| c.is_ascii_digit() || c == '.');
        let ok_port = port.parse::<u16>().map(|p| p > 0).unwrap_or(false);
        if ok_host && ok_port {
            out.push(match scheme {
                Some(s) => format!("{s}://{host}:{port}"),
                None => format!("{host}:{port}"),
            });
        }
    }
    // geonode JSON: "ip":"1.2.3.4","port":"8080"
    if out.is_empty() {
        let mut ip: Option<String> = None;
        for token in text.split('"') {
            if let Some(rest) = token.strip_prefix("ip:") {
                ip = Some(rest.trim().trim_matches(',').trim_matches('"').to_string());
            }
        }
        let _ = ip;
        let re_like: Vec<&str> = text.split("{\"ip\":\"").skip(1).collect();
        for chunk in re_like {
            let host: String = chunk.chars().take_while(|c| *c != '"').collect();
            if let Some(pstart) = chunk.find("\"port\":\"") {
                let after = &chunk[pstart + 8..];
                let port: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
                if !host.is_empty() && !port.is_empty() {
                    out.push(format!("{host}:{port}"));
                }
            }
        }
    }
    out
}

/// Extra lists used when a country is requested: a per-country dump
/// (proxifly) and spys.me, a long-running RU project whose lines carry the
/// country code so entries can be trusted without a geo round-trip.
fn country_sources(cc: &str) -> Vec<String> {
    vec![
        format!("https://raw.githubusercontent.com/proxifly/free-proxy-list/main/proxies/countries/{cc}/data.txt"),
        "https://spys.me/proxy.txt".to_string(),
        "https://raw.githubusercontent.com/roosterkid/openproxylist/main/HTTPS_RAW.txt".to_string(),
    ]
}

/// Download all sources and return unique host:port pairs.
pub async fn gather() -> Vec<String> {
    gather_for(None).await
}

pub async fn gather_for(country: Option<&str>) -> Vec<String> {
    let client = reqwest::Client::builder().timeout(Duration::from_secs(15)).build();
    let Ok(client) = client else { return Vec::new() };
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    let mut urls: Vec<String> = SOURCES.iter().map(|s| s.to_string()).collect();
    if let Some(cc) = country {
        urls.extend(country_sources(&cc.to_uppercase()));
    }
    for url in urls {
        if let Ok(resp) = client.get(&url).send().await {
            if let Ok(text) = resp.text().await {
                for h in parse_hosts(&text) {
                    if seen.insert(h.clone()) {
                        out.push(h);
                    }
                }
            }
        }
    }
    out
}

/// Probe one proxy: reachability + country + latency.
///
/// Plain-HTTP geo first: most free proxies forward HTTP but refuse CONNECT,
/// so an HTTPS-only check throws away working entries.
pub async fn probe(host: &str) -> Option<ProxyEntry> {
    let spec = if host.contains("://") { host.to_string() } else { format!("http://{host}") };
    let proxy = reqwest::Proxy::all(&spec).ok()?;
    let client = reqwest::Client::builder().proxy(proxy).timeout(Duration::from_secs(7)).build().ok()?;
    let started = Instant::now();

    let mut country = String::new();
    if let Ok(resp) = client.get("http://ip-api.com/json/?fields=status,countryCode").send().await {
        if let Ok(j) = resp.json::<serde_json::Value>().await {
            country = j.get("countryCode").and_then(|c| c.as_str()).unwrap_or("").to_string();
        }
    }
    if country.len() != 2 {
        if let Ok(resp) = client.get("https://geo.myip.link/").send().await {
            if let Ok(j) = resp.json::<serde_json::Value>().await {
                country = j.get("country").and_then(|c| c.as_str()).unwrap_or("").to_string();
            }
        }
    }
    if country.len() != 2 {
        return None;
    }
    // most free proxies refuse CONNECT, so only trust ones that carry TLS
    let tls = client
        .get("https://example.com")
        .timeout(Duration::from_secs(4))
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false);
    Some(ProxyEntry {
        tls,
        checks: 0,
        fails: 0,
        url: spec,
        label: "auto".into(),
        country,
        latency_ms: started.elapsed().as_millis() as u64,
        ok: true,
        checked: crate::profile::now(),
        used_seconds: 0,
        budget_seconds: 0,
    })
}

/// Fetch, validate and store working proxies; returns how many were kept.
pub async fn refresh(want_country: Option<&str>, limit: usize) -> Result<Vec<ProxyEntry>> {
    let hosts = gather_for(want_country).await;
    eprintln!("[fetch] gathered {} hosts", hosts.len());
    let take = hosts.len().min(limit.saturating_mul(8).max(64));
    let candidates: Vec<String> = hosts.into_iter().take(take).collect();

    let results: Vec<Option<ProxyEntry>> = stream::iter(candidates)
        .map(|h| async move { probe(&h).await })
        .buffer_unordered(40)
        .collect()
        .await;

    let mut kept: Vec<ProxyEntry> = results.into_iter().flatten().collect();
    eprintln!("[fetch] {} passed validation", kept.len());
    if let Some(cc) = want_country {
        kept.retain(|e| e.country.eq_ignore_ascii_case(cc));
    }
    kept.sort_by_key(|e| e.latency_ms);
    kept.truncate(limit);

    let mut pool = proxy_pool::load();
    for e in &kept {
        let mut fresh = e.clone();
        if let Some(old) = pool.iter().find(|p| p.url == e.url) {
            fresh.checks = old.checks + 1;
            fresh.fails = old.fails;
        } else {
            fresh.checks = 1;
        }
        pool.retain(|p| p.url != e.url);
        pool.push(fresh);
    }
    proxy_pool::save(&pool)?;
    Ok(kept)
}

/// Best stored proxy for a country (lowest latency, healthy).
pub fn best_for(country: &str) -> Option<ProxyEntry> {
    let mut list: Vec<ProxyEntry> = proxy_pool::load()
        .into_iter()
        .filter(|e| e.ok && e.country.eq_ignore_ascii_case(country))
        .filter(|e| e.budget_seconds == 0 || e.used_seconds < e.budget_seconds)
        .collect();
    list.sort_by_key(|e| -proxy_pool::score(e));
    list.into_iter().next()
}

pub fn country_for_locale(locale: &str) -> Option<&'static str> {
    let cc = locale.rsplit_once('-').map(|(_, c)| c).unwrap_or(locale);
    let known = ["DE", "US", "GB", "TR", "FR", "NL", "ES", "PL", "IT", "BR", "ID", "JP", "CA", "RU", "IN", "SG", "AU", "SE", "CH", "AT"];
    known.iter().find(|k| k.eq_ignore_ascii_case(cc)).copied()
}



