use std::fs;
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::profile::{library_dir, library_list, root};

/// Curated extension catalog: name, description, zip URL.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    pub name: String,
    pub description: String,
    pub url: String,
}

const SEED: &[(&str, &str, &str)] = &[
    ("ublock-origin", "wide-spectrum blocker", "https://github.com/gorhill/uBlock/releases/download/1.59.0/uBlock0_1.59.0.chromium.zip"),
    ("dark-reader", "dark mode for every site", "https://github.com/darkreader/darkreader/releases/download/v4.9.105/darkreader-chrome-4.9.105.zip"),
    ("bitwarden", "password manager", "https://github.com/bitwarden/clients/releases/download/desktop-v2024.6.2/dist-chrome-2024.6.2.zip"),
];

fn file() -> PathBuf {
    root().join("catalog.json")
}

pub fn load() -> Vec<Item> {
    let stored: Vec<Item> = fs::read_to_string(file())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    if stored.is_empty() {
        SEED.iter()
            .map(|(n, d, u)| Item { name: n.to_string(), description: d.to_string(), url: u.to_string() })
            .collect()
    } else {
        stored
    }
}

pub fn save(items: &[Item]) -> Result<()> {
    fs::create_dir_all(root())?;
    fs::write(file(), serde_json::to_vec_pretty(items)?)?;
    Ok(())
}

pub fn installed(name: &str) -> bool {
    library_list().iter().any(|n| n == name)
}

pub fn remove(name: &str) -> Result<()> {
    let dir = library_dir().join(name);
    if dir.exists() {
        fs::remove_dir_all(dir)?;
    }
    Ok(())
}

/// Download and unpack a catalog item into the library.
pub async fn fetch(name: &str) -> Result<()> {
    let item = load().into_iter().find(|i| i.name == name).context("no such catalog item")?;
    let bytes = reqwest::get(&item.url).await?.error_for_status()?.bytes().await?;
    let tmp = root().join("cache").join(format!("{name}.zip"));
    fs::create_dir_all(tmp.parent().unwrap())?;
    fs::write(&tmp, &bytes)?;
    let dest = library_dir().join(name);
    fs::create_dir_all(&dest)?;
    extract(&tmp, &dest)?;
    let _ = fs::remove_file(&tmp);
    if !dest.join("manifest.json").exists() {
        bail!("downloaded archive has no manifest.json at its root");
    }
    Ok(())
}

fn extract(zip_path: &std::path::Path, dest: &std::path::Path) -> Result<()> {
    let f = fs::File::open(zip_path)?;
    let mut zip = zip::ZipArchive::new(f)?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let Some(rel) = entry.enclosed_name() else { continue };
        // flatten a single top-level folder
        let mut rel = rel.to_path_buf();
        if rel.components().count() > 1 {
            rel = rel.components().skip(1).map(|c| c.as_os_str()).collect();
        }
        let out = dest.join(&rel);
        if entry.is_dir() {
            fs::create_dir_all(&out)?;
        } else {
            if let Some(p) = out.parent() {
                fs::create_dir_all(p)?;
            }
            let mut w = fs::File::create(&out)?;
            std::io::copy(&mut entry, &mut w)?;
        }
    }
    Ok(())
}
