use std::collections::BTreeMap;
use std::fs;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::profile::root;

/// Per-site overrides (GoLogin per-site conflict list).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SiteRule {
    #[serde(default)]
    pub canvas: String,
    #[serde(default)]
    pub webrtc: String,
    #[serde(default)]
    pub client_rects: String,
    #[serde(default)]
    pub fonts_real: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Rules(pub BTreeMap<String, SiteRule>);

fn file() -> std::path::PathBuf {
    root().join("sites.json")
}

pub fn load() -> Rules {
    fs::read_to_string(file())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save(r: &Rules) -> Result<()> {
    fs::create_dir_all(root())?;
    fs::write(file(), serde_json::to_vec_pretty(r)?)?;
    Ok(())
}

pub fn set(host: &str, rule: SiteRule) -> Result<()> {
    let mut r = load();
    r.0.insert(host.trim().to_lowercase(), rule);
    save(&r)
}

pub fn remove(host: &str) -> Result<()> {
    let mut r = load();
    r.0.remove(&host.to_lowercase());
    save(&r)
}
