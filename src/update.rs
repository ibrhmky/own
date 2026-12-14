//! Update check against our own GitHub releases (public repo, no token).

use anyhow::{Context, Result};

pub struct Latest {
    pub tag: String,
    pub url: String,
}

fn gemver(s: &str) -> (u64, u64, u64) {
    let s = s.trim_start_matches('v');
    let mut it = s.split('.').map(|p| p.trim_matches(|c: char| !c.is_ascii_digit()).parse::<u64>().unwrap_or(0));
    (it.next().unwrap_or(0), it.next().unwrap_or(0), it.next().unwrap_or(0))
}

pub async fn latest() -> Result<Latest> {
    let client = reqwest::Client::builder()
        .user_agent(format!("own/{}", env!("CARGO_PKG_VERSION")))
        .timeout(std::time::Duration::from_secs(15))
        .build()?;
    let v: serde_json::Value = client
        .get("https://api.github.com/repos/ibrhmky/own/releases/latest")
        .send()
        .await?
        .error_for_status()
        .context("GitHub release lookup failed")?
        .json()
        .await?;
    Ok(Latest {
        tag: v.get("tag_name").and_then(|t| t.as_str()).unwrap_or("").to_string(),
        url: v.get("html_url").and_then(|t| t.as_str()).unwrap_or("").to_string(),
    })
}

/// True when `tag` is newer than the running version.
pub fn newer(tag: &str, current: &str) -> bool {
    gemver(tag) > gemver(current)
}

#[cfg(test)]
mod tests {
    use super::newer;

    #[test]
    fn version_compare() {
        assert!(newer("v0.4.0", "0.3.0"));
        assert!(!newer("v0.3.0", "0.3.0"));
        assert!(!newer("v0.2.9", "0.3.0"));
    }
}
