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

/// Strip the CRX wrapper (Cr24 header) and return the inner zip bytes.
pub fn crx_payload(bytes: &[u8]) -> Option<&[u8]> {
    if bytes.len() < 16 || &bytes[..4] != b"Cr24" {
        return None;
    }
    let version = u32::from_le_bytes(bytes[4..8].try_into().ok()?);
    let start = match version {
        3 => {
            let header = u32::from_le_bytes(bytes[8..12].try_into().ok()?) as usize;
            12 + header
        }
        2 => {
            let key = u32::from_le_bytes(bytes[8..12].try_into().ok()?) as usize;
            let sig = u32::from_le_bytes(bytes[12..16].try_into().ok()?) as usize;
            16 + key + sig
        }
        _ => return None,
    };
    bytes.get(start..)
}

/// Fetch an extension from the Chrome Web Store by id into the library and
/// return (directory name, manifest name, version).
pub async fn install_by_id(id: &str) -> Result<(String, String, String)> {
    if id.len() != 32 || !id.bytes().all(|b| (b'a'..=b'p').contains(&b)) {
        bail!("not a Chrome Web Store id: {id}");
    }
    // step 1: update-check XML names the CRX url; step 2: download it
    let url = format!(
        "https://clients2.google.com/service/update2/crx?x=id%3D{id}%26uc&prodversion=120.0.6099.109&acceptformat=crx2,crx3"
    );
    let client = reqwest::Client::builder()
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/158.0.0.0 Safari/537.36")
        .timeout(std::time::Duration::from_secs(60))
        .build()?;
    let xml = client.get(&url).send().await?.error_for_status()?.text().await?;
    let attr = |name: &str| -> Option<String> {
        let pat = format!("{name}=\"");
        let i = xml.find(&pat)? + pat.len();
        let end = xml[i..].find('"')?;
        Some(xml[i..i + end].to_string())
    };
    let Some(codebase) = attr("codebase") else {
        bail!("{id} has no downloadable CRX in the store (status: {})", attr("status").unwrap_or_default());
    };
    let bytes = client.get(&codebase).send().await?.error_for_status()?.bytes().await?;
    let payload = crx_payload(&bytes).context("not a CRX (or unknown CRX version)")?;

    let tmp = root().join("cache").join(format!("cws-{id}.zip"));
    fs::create_dir_all(tmp.parent().unwrap())?;
    fs::write(&tmp, payload)?;
    let dest = library_dir().join(id);
    if dest.exists() {
        fs::remove_dir_all(&dest)?;
    }
    fs::create_dir_all(&dest)?;
    extract_flat(&tmp, &dest)?;
    let _ = fs::remove_file(&tmp);

    let manifest: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(dest.join("manifest.json")).context("no manifest.json in the CRX")?,
    )?;
    let version = manifest.get("version").and_then(|v| v.as_str()).unwrap_or("?").to_string();
    let mut name = manifest.get("name").and_then(|v| v.as_str()).unwrap_or(id).to_string();
    if let Some(key) = name.strip_prefix("__MSG_").and_then(|k| k.strip_suffix("__")) {
        let locale = manifest.get("default_locale").and_then(|v| v.as_str()).unwrap_or("en");
        let msg = dest.join("_locales").join(locale).join("messages.json");
        if let Ok(text) = fs::read_to_string(msg) {
            if let Ok(j) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(n) = j.get(key).and_then(|m| m.get("message")).and_then(|m| m.as_str()) {
                    name = n.to_string();
                }
            }
        }
    }
    fs::write(dest.join("own-meta.json"), serde_json::to_vec_pretty(&serde_json::json!({
        "id": id, "name": name, "version": version, "source": "chrome-web-store"
    }))?)?;
    Ok((id.to_string(), name, version))
}

/// Plain extractor that keeps the archive's own layout.
fn extract_flat(zip_path: &std::path::Path, dest: &std::path::Path) -> Result<()> {
    let f = fs::File::open(zip_path)?;
    let mut zip = zip::ZipArchive::new(f)?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let Some(rel) = entry.enclosed_name() else { continue };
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

#[cfg(test)]
mod crx_tests {
    use super::crx_payload;

    #[test]
    fn unwraps_crx3() {
        // Cr24, version 3, header length 4, 4 bytes of header, then payload
        let mut b = Vec::new();
        b.extend_from_slice(b"Cr24");
        b.extend_from_slice(&3u32.to_le_bytes());
        b.extend_from_slice(&4u32.to_le_bytes());
        b.extend_from_slice(&[1, 2, 3, 4]);
        b.extend_from_slice(b"PK\x03\x04rest");
        assert_eq!(crx_payload(&b).unwrap(), b"PK\x03\x04rest");
        assert!(crx_payload(b"not a crx").is_none());
    }
}

