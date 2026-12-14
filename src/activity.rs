use std::fs;
use std::io::Write;

use serde::{Deserialize, Serialize};

use crate::profile::{now, root};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub at: String,
    pub kind: String,
    pub detail: String,
    #[serde(default)]
    pub profile: String,
}

fn file() -> std::path::PathBuf {
    root().join("activity.jsonl")
}

pub fn log(kind: &str, profile_id: &str, detail: &str) {
    let entry = Entry { at: now(), kind: kind.into(), detail: detail.into(), profile: profile_id.into() };
    if fs::create_dir_all(root()).is_err() {
        return;
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(file()) {
        let _ = writeln!(f, "{}", serde_json::to_string(&entry).unwrap_or_default());
    }
}

pub fn tail(n: usize) -> Vec<Entry> {
    let txt = fs::read_to_string(file()).unwrap_or_default();
    let mut out: Vec<Entry> = txt
        .lines()
        .rev()
        .take(n)
        .filter_map(|l| serde_json::from_str::<Entry>(l).ok())
        .collect();
    out.reverse();
    out
}
