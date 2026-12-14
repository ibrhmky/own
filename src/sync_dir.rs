//! Cloud-lite sync: newest-wins mirror of profile configurations into a folder
//! the user already syncs (share, Syncthing, Drive mount). No backend.
//!
//! Deletions are detected by diffing against the last published id list and are
//! recorded as tombstones, so a pull cannot resurrect what was removed.

use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::profile;

pub fn dir() -> Option<PathBuf> {
    if let Ok(d) = std::env::var("OWN_SYNC_DIR") {
        if !d.trim().is_empty() {
            return Some(PathBuf::from(d));
        }
    }
    let s = crate::settings::load().sync_dir;
    if s.trim().is_empty() {
        None
    } else {
        Some(PathBuf::from(s.trim()))
    }
}

fn stamp() -> u64 {
    profile::now().parse().unwrap_or(0)
}

fn state_ids(root: &Path) -> Vec<String> {
    let file = root.join("state.json");
    std::fs::read_to_string(file)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("ids").and_then(|i| i.as_array()).cloned())
        .map(|a| a.iter().filter_map(|s| s.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default()
}

fn remote_mtime(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn copy_if_newer(src: &Path, dst: &Path) -> Result<bool> {
    let src_at = remote_mtime(src);
    if dst.exists() && remote_mtime(dst) >= src_at {
        return Ok(false);
    }
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(src, dst)?;
    // keep the source time so the next comparison stays meaningful
    if let Ok(m) = std::fs::metadata(src).and_then(|m| m.modified()) {
        let _ = filetime_set(dst, m);
    }
    Ok(true)
}

#[cfg(windows)]
fn filetime_set(path: &Path, mtime: std::time::SystemTime) -> std::io::Result<()> {
    let f = std::fs::OpenOptions::new().write(true).open(path)?;
    f.set_modified(mtime)
}

#[cfg(not(windows))]
fn filetime_set(path: &Path, mtime: std::time::SystemTime) -> std::io::Result<()> {
    let f = std::fs::OpenOptions::new().write(true).open(path)?;
    f.set_modified(mtime)
}

/// Publish local profiles; ids that disappeared since the last push become
/// tombstones.
pub fn push() -> Result<usize> {
    let Some(root) = dir() else { anyhow::bail!("sync dir not set (own sync dir <path>)") };
    let profiles = root.join("profiles");
    let tombs = root.join("tombstones");
    std::fs::create_dir_all(&profiles)?;
    std::fs::create_dir_all(&tombs)?;

    let local = profile::list()?;
    let mut wrote = 0;
    for p in &local {
        let src = profile::dir_for(&p.id).join("profile.json");
        if !src.exists() {
            continue;
        }
        let dst = profiles.join(format!("{}.json", p.id));
        if copy_if_newer(&src, &dst)? {
            wrote += 1;
        }
        let vsrc = profile::dir_for(&p.id).join("vault.bin");
        if vsrc.exists() {
            let vdst = profiles.join(format!("{}.vault", p.id));
            copy_if_newer(&vsrc, &vdst).ok();
        }
    }

    let now: Vec<String> = local.iter().map(|p| p.id.clone()).collect();
    let before = state_ids(&root);
    for gone in before.iter().filter(|id| !now.contains(id)) {
        std::fs::write(tombs.join(gone), stamp().to_string())?;
        let _ = std::fs::remove_file(profiles.join(format!("{gone}.json")));
        let _ = std::fs::remove_file(profiles.join(format!("{gone}.vault")));
    }
    std::fs::write(root.join("state.json"), serde_json::to_vec_pretty(&serde_json::json!({ "ids": now, "at": stamp() }))?)?;
    crate::activity::log("sync", "-", &format!("pushed {wrote}"));
    Ok(wrote)
}

/// Take newer remote profiles, honour tombstones.
pub fn pull() -> Result<usize> {
    let Some(root) = dir() else { anyhow::bail!("sync dir not set (own sync dir <path>)") };
    let profiles = root.join("profiles");
    let tombs = root.join("tombstones");
    if !profiles.exists() {
        return Ok(0);
    }
    let mut took = 0;
    for entry in std::fs::read_dir(&profiles)?.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(id) = name.strip_suffix(".json") else { continue };
        let tomb = tombs.join(id);
        let remote_at = remote_mtime(&entry.path());
        if tomb.exists() {
            let dead_at: u64 = std::fs::read_to_string(&tomb).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0);
            if dead_at >= remote_at {
                let _ = std::fs::remove_dir_all(profile::dir_for(id));
                continue;
            }
        }
        let dst = profile::dir_for(id).join("profile.json");
        if copy_if_newer(&entry.path(), &dst)? {
            took += 1;
        }
        let vsrc = profiles.join(format!("{id}.vault"));
        if vsrc.exists() {
            copy_if_newer(&vsrc, &profile::dir_for(id).join("vault.bin")).ok();
        }
    }
    if took > 0 {
        crate::activity::log("sync", "-", &format!("pulled {took}"));
    }
    Ok(took)
}

pub fn run_once() -> Result<(usize, usize)> {
    let sent = push()?;
    let got = pull()?;
    Ok((sent, got))
}

/// Periodic sync while the app or server runs.
pub fn spawn() {
    static ONCE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    if ONCE.set(()).is_err() {
        return;
    }
    tokio::spawn(async {
        loop {
            let minutes = crate::settings::load().sync_minutes.max(1);
            tokio::time::sleep(std::time::Duration::from_secs(minutes * 60)).await;
            if dir().is_some() {
                let _ = run_once();
            }
        }
    });
}

