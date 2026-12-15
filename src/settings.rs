use std::fs;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::profile::root;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Settings {
    pub language: String,
    /// FNV of the PIN; empty = no lock.
    pub pin_hash: String,
    pub max_profiles: u32,
    pub api_token: String,
    pub update_url: String,
    pub current_user: String,
    pub auto_update: bool,
    /// folder to mirror profiles into (share, Syncthing, Drive mount)
    #[serde(default)]
    pub sync_dir: String,
    #[serde(default = "d_sync_minutes")]
    pub sync_minutes: u64,
}

fn d_sync_minutes() -> u64 {
    15
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            language: "en".into(),
            pin_hash: String::new(),
            max_profiles: 0,
            api_token: random_token(),
            update_url: String::new(),
            current_user: "local".into(),
            auto_update: false,
            sync_dir: String::new(),
            sync_minutes: 15,
        }
    }
}

pub fn random_token() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1);
    format!("{:016x}{:016x}", hash(nanos), hash(nanos ^ 0x9E3779B97F4A7C15))
}

pub fn hash(v: u64) -> u64 {
    let mut x = v ^ 0x9E3779B97F4A7C15;
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D049BB133111EB);
    x ^ (x >> 31)
}

pub fn hash_str(s: &str) -> String {
    let mut acc: u64 = 0xCBF29CE484222325;
    for b in s.bytes() {
        acc = hash(acc ^ b as u64);
    }
    format!("{acc:016x}")
}

fn file() -> std::path::PathBuf {
    root().join("settings.json")
}

pub fn load() -> Settings {
    fs::read_to_string(file())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

pub fn save(s: &Settings) -> Result<()> {
    fs::create_dir_all(root())?;
    fs::write(file(), serde_json::to_vec_pretty(s)?)?;
    Ok(())
}

pub fn pin_set() -> bool {
    !load().pin_hash.is_empty()
}

pub fn pin_ok(pin: &str) -> bool {
    let s = load();
    s.pin_hash.is_empty() || s.pin_hash == hash_str(pin)
}


