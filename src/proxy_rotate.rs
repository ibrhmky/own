//! Proxy rotation policy: off, per-session or sticky with a lifetime, plus the
//! daily budget counter and a background health sweep.

use anyhow::{bail, Result};

use crate::profile::{self, Profile};
use futures_util::stream::StreamExt;
use crate::proxy_pool;
use crate::proxysource;

/// Seconds a proxy stayed on a profile before this start (for the budget).
pub fn account_usage(p: &mut Profile) {
    let today = &profile::now()[..10];
    if p.proxy_day != today {
        p.proxy_day = today.to_string();
        p.proxy_used_today = 0;
    }
    if let Ok(launched) = std::fs::read_to_string(profile::dir_for(&p.id).join("launched_at")) {
        if let Ok(prev) = launched.trim().parse::<u64>() {
            let now = profile::now().parse::<u64>().unwrap_or(0);
            let ran = now.saturating_sub(prev).min(86_400);
            p.proxy_used_today = p.proxy_used_today.saturating_add(ran);
        }
    }
}

pub fn budget_exhausted(p: &Profile) -> Option<String> {
    if p.proxy_daily_seconds > 0 && p.proxy_used_today >= p.proxy_daily_seconds {
        Some(format!(
            "proxy budget used up today ({}s of {}s)",
            p.proxy_used_today, p.proxy_daily_seconds
        ))
    } else {
        None
    }
}

fn country(p: &Profile) -> String {
    proxysource::country_for_locale(&p.fingerprint.locale)
        .unwrap_or("US")
        .to_string()
}

fn current_country(p: &Profile) -> Option<String> {
    proxy_pool::load()
        .into_iter()
        .find(|e| e.url == p.proxy)
        .map(|e| e.country)
}

/// Pick a healthy proxy for the profile's country, avoiding the current one.
pub fn rotate(p: &mut Profile) -> Result<String> {
    let cc = current_country(p).unwrap_or_else(|| country(p));
    let want_tls = p.start_url.starts_with("https");
    let pool = proxy_pool::load();
    let mut usable = |need_tls: bool| {
        let mut v: Vec<_> = pool
            .iter()
            .filter(|e| e.ok && e.country.eq_ignore_ascii_case(&cc) && e.url != p.proxy)
            .filter(|e| !need_tls || e.tls)
            .filter(|e| e.budget_seconds == 0 || e.used_seconds < e.budget_seconds)
            .cloned()
            .collect();
        v.sort_by_key(|e| -proxy_pool::score(e));
        v
    };
    let mut candidates = usable(want_tls);
    if candidates.is_empty() {
        candidates = usable(false);
    }
    let Some(best) = candidates.into_iter().next() else {
        bail!("no healthy proxy for {cc}; run `own fetch {cc} 10`");
    };
    let old = p.proxy.clone();
    p.proxy = best.url.clone();
    p.proxy_rotated_at = profile::now();
    profile::save(p)?;
    crate::activity::log(
        "proxy",
        &p.id,
        &format!("rotated {old} -> {} ({cc}, {}ms)", best.url, best.latency_ms),
    );
    Ok(best.url)
}

/// Apply the profile's policy without touching the budget (caller does that).
pub fn apply(p: &mut Profile) {
    match p.proxy_mode.as_str() {
        "session" => {
            if !proxy_pool::load().is_empty() {
                rotate(p).ok();
            }
        }
        "sticky" => {
            let stale = p.proxy_rotated_at.is_empty()
                || p.proxy_rotated_at
                    .parse::<u64>()
                    .map(|t| {
                        profile::now().parse::<u64>().unwrap_or(0).saturating_sub(t) > p.proxy_ttl.max(60)
                    })
                    .unwrap_or(true);
            if stale {
                rotate(p).ok();
            }
        }
        _ => {}
    }
    if p.proxy.is_empty() {
        let cc = country(p);
        if let Some(best) = proxysource::best_for(&cc) {
            p.proxy = best.url;
            p.proxy_rotated_at = profile::now();
            let _ = profile::save(p);
        }
    }
}

/// Budget-aware convenience used by the cli and mcp.
pub fn resolve(p: &mut Profile) -> Result<String> {
    account_usage(p);
    if let Some(msg) = budget_exhausted(p) {
        bail!(msg);
    }
    apply(p);
    Ok(p.proxy.clone())
}

/// Background sweep: re-check stored proxies and top the pool up when a
/// country runs dry. Runs until the process ends.
pub fn spawn_health() {
    static ONCE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    if ONCE.set(()).is_err() {
        return;
    }
    tokio::spawn(async {
        loop {
            health_pass().await;
            tokio::time::sleep(std::time::Duration::from_secs(600)).await;
        }
    });
}

pub async fn health_pass() {
    let entries = proxy_pool::load();
    if entries.is_empty() {
        return;
    }
    // re-probe a bounded slice per pass, oldest checks first
    let mut ordered = entries;
    ordered.sort_by_key(|e| e.checked.clone());
    let sample: Vec<_> = ordered.into_iter().take(40).collect();
    let results: Vec<(String, bool)> = futures_util::stream::iter(sample)
        .map(|e| async move {
            let ok = proxysource::probe(&e.url).await.is_some();
            (e.url, ok)
        })
        .buffer_unordered(16)
        .collect()
        .await;
    let mut pool = proxy_pool::load();
    for (url, ok) in results {
        if let Some(e) = pool.iter_mut().find(|e| e.url == url) {
            e.checks = e.checks.saturating_add(1);
            if !ok {
                e.fails = e.fails.saturating_add(1);
            }
            e.ok = ok;
            e.checked = profile::now();
        }
    }
    let _ = proxy_pool::save(&pool);

    // top up countries that fell below the floor
    for cc in ["US", "DE", "GB", "TR", "IN", "BR", "FR", "NL"] {
        let healthy = pool.iter().filter(|e| e.ok && e.country.eq_ignore_ascii_case(cc)).count();
        if healthy < 3 {
            let _ = proxysource::refresh(Some(cc), 5).await;
        }
    }
    crate::activity::log("proxy", "-", "health pass done");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake(mode: &str, budget: u64, used: u64) -> Option<Profile> {
        let mut p = match profile::list().ok().and_then(|l| l.into_iter().next()) {
            Some(p) => p,
            None => profile::new_profile("budget-test", "", None, "").ok()?,
        };
        p.proxy_mode = mode.into();
        p.proxy_daily_seconds = budget;
        p.proxy_used_today = used;
        Some(p)
    }

    #[test]
    fn budget_blocks_when_used_up() {
        let Some(p) = fake("session", 100, 100) else { return };
        assert!(budget_exhausted(&p).is_some());
        let Some(p) = fake("session", 0, 5000) else { return };
        assert!(budget_exhausted(&p).is_none());
    }
}





