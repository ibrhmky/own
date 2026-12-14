use std::fs;
use std::path::Path;

use anyhow::Result;
use base64::Engine;
use serde_json::{json, Value};

use crate::profile::{self, root};

const FILES: &[&str] = &["workspace.json", "settings.json", "proxies.json", "sites.json", "catalog.json"];
const B64: base64::engine::general_purpose::GeneralPurpose = base64::engine::general_purpose::STANDARD;

pub fn export_all(dir: &Path) -> Result<usize> {
    fs::create_dir_all(dir)?;
    let mut n = 0;
    for f in FILES {
        let src = root().join(f);
        if src.exists() {
            fs::copy(&src, dir.join(f))?;
            n += 1;
        }
    }
    let pdir = dir.join("profiles");
    fs::create_dir_all(&pdir)?;
    for p in profile::list()? {
        let src = profile::dir_for(&p.id);
        let dst = pdir.join(&p.id);
        fs::create_dir_all(&dst)?;
        for name in ["profile.json", "vault.txt", "cookies.json"] {
            let from = src.join(name);
            if from.exists() {
                fs::copy(&from, dst.join(name))?;
            }
        }
        n += 1;
    }
    Ok(n)
}

pub fn import_all(dir: &Path) -> Result<usize> {
    let mut n = 0;
    for f in FILES {
        let from = dir.join(f);
        if from.exists() {
            fs::create_dir_all(root())?;
            fs::copy(&from, root().join(f))?;
            n += 1;
        }
    }
    let pdir = dir.join("profiles");
    if pdir.exists() {
        for entry in fs::read_dir(&pdir)? {
            let entry = entry?;
            if !entry.path().is_dir() {
                continue;
            }
            let txt = fs::read_to_string(entry.path().join("profile.json"))?;
            let mut p: profile::Profile = serde_json::from_str(&txt)?;
            let fresh = profile::new_profile(&p.name, &p.proxy, Some(&p.fingerprint.locale), &p.start_url)?;
            p.id = fresh.id;
            profile::save(&p)?;
            for extra in ["vault.txt", "cookies.json"] {
                let from = entry.path().join(extra);
                if from.exists() {
                    fs::copy(&from, profile::dir_for(&p.id).join(extra))?;
                }
            }
            n += 1;
        }
    }
    Ok(n)
}

/// Whole store as one JSON document (files + profiles), for LAN transfer.
pub fn bundle() -> Result<Value> {
    let mut files = serde_json::Map::new();
    for f in FILES {
        if let Ok(bytes) = fs::read(root().join(f)) {
            files.insert((*f).to_string(), json!(B64.encode(bytes)));
        }
    }
    let mut profiles = Vec::new();
    for p in profile::list()? {
        let dir = profile::dir_for(&p.id);
        let mut entry = serde_json::Map::new();
        entry.insert("id".into(), json!(p.id));
        for name in ["profile.json", "vault.txt", "cookies.json"] {
            if let Ok(bytes) = fs::read(dir.join(name)) {
                entry.insert(name.to_string(), json!(B64.encode(bytes)));
            }
        }
        profiles.push(Value::Object(entry));
    }
    Ok(json!({ "files": files, "profiles": profiles }))
}

/// Merge a bundle into the local store, assigning fresh ids to incoming profiles.
pub fn apply_bundle(v: &Value) -> Result<usize> {
    let mut n = 0;
    if let Some(files) = v.get("files").and_then(|f| f.as_object()) {
        fs::create_dir_all(root())?;
        for (name, b64) in files {
            if !FILES.contains(&name.as_str()) {
                continue;
            }
            if let Some(s) = b64.as_str() {
                if let Ok(bytes) = B64.decode(s) {
                    fs::write(root().join(name), bytes)?;
                    n += 1;
                }
            }
        }
    }
    if let Some(list) = v.get("profiles").and_then(|p| p.as_array()) {
        for entry in list {
            let Some(p64) = entry.get("profile.json").and_then(|x| x.as_str()) else { continue };
            let Ok(bytes) = B64.decode(p64) else { continue };
            let Ok(mut p) = serde_json::from_slice::<profile::Profile>(&bytes) else { continue };
            let fresh = profile::new_profile(&p.name, &p.proxy, Some(&p.fingerprint.locale), &p.start_url)?;
            p.id = fresh.id.clone();
            profile::save(&p)?;
            for name in ["vault.txt", "cookies.json"] {
                if let Some(s) = entry.get(name).and_then(|x| x.as_str()) {
                    if let Ok(b) = B64.decode(s) {
                        fs::write(profile::dir_for(&p.id).join(name), b)?;
                    }
                }
            }
            n += 1;
        }
    }
    Ok(n)
}
