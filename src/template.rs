//! Profile templates: a fingerprint recipe that can be stamped out many times
//! with controlled drift, so a batch looks like a fleet rather than clones.
//!
//! Identity (name, id, proxy, cookies, storage) is never part of a template.

use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use crate::profile::{self, Fingerprint, Profile};

const SCREENS: &[(u32, u32, f64)] = &[
    (1920, 1080, 1.0),
    (1600, 900, 1.0),
    (1536, 864, 1.25),
    (1440, 900, 1.0),
    (1366, 768, 1.0),
    (2560, 1440, 1.0),
    (1680, 1050, 1.0),
];

#[derive(Serialize, Deserialize, Clone)]
pub struct Template {
    pub name: String,
    pub created: String,
    pub fingerprint: Fingerprint,
    #[serde(default)]
    pub engine: String,
    #[serde(default)]
    pub os_spec: String,
}

fn dir() -> PathBuf {
    profile::root().join("templates")
}

fn path(name: &str) -> Result<PathBuf> {
    let safe: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    if safe.is_empty() {
        bail!("empty template name");
    }
    Ok(dir().join(format!("{safe}.json")))
}

pub fn save(p: &Profile, name: &str) -> Result<PathBuf> {
    std::fs::create_dir_all(dir())?;
    let t = Template {
        name: name.to_string(),
        created: profile::now(),
        fingerprint: p.fingerprint.clone(),
        engine: p.engine.clone(),
        os_spec: p.os_spec.clone(),
    };
    let file = path(name)?;
    std::fs::write(&file, serde_json::to_vec_pretty(&t)?)?;
    Ok(file)
}

pub fn list() -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(dir())
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().to_string();
                    n.strip_suffix(".json").map(|s| s.to_string())
                })
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

pub fn load(name: &str) -> Result<Template> {
    let file = path(name)?;
    let text = std::fs::read_to_string(&file).with_context(|| format!("no template {name}"))?;
    Ok(serde_json::from_str(&text)?)
}

/// Small, seeded changes: the fields that should differ between instances.
fn drift(fp: &mut Fingerprint, seed: u64, idx: usize) {
    let mut s = seed | 1;
    let mut next = |n: usize| -> usize {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s % n as u64) as usize
    };
    fp.canvas_seed = fp.canvas_seed.wrapping_add((idx as u64 + 1) * 104_729 + next(90) as u64);
    fp.audio_seed = fp.audio_seed.wrapping_add((idx as u64 + 1) * 7_901 + next(90) as u64);
    let screen = SCREENS[next(SCREENS.len())];
    fp.screen_w = screen.0;
    fp.screen_h = screen.1;
    fp.dpr = screen.2;
    fp.hardware_concurrency = [4u32, 6, 8, 12, 16][next(5)];
    fp.device_memory = [8u32, 16, 32][next(3)];
    // drop a third of the font set so two instances never expose the same list
    let mut fonts = fp.fonts.clone();
    fonts.retain(|_| next(3) != 0);
    fp.fonts = fonts;
}

/// Create `count` profiles from a template, named `<prefix>-1..n`.
pub fn instantiate(t: &Template, prefix: &str, count: usize, locale: Option<&str>) -> Result<Vec<String>> {
    if count == 0 || count > 200 {
        bail!("count must be 1..200");
    }
    let mut ids = Vec::new();
    for i in 0..count {
        let name = format!("{prefix}-{}", i + 1);
        let mut p = profile::new_profile(&name, "", None, "https://browserleaks.com/canvas")?;
        let mut fp = t.fingerprint.clone();
        let seed = fp.canvas_seed ^ (i as u64).wrapping_mul(0x9E3779B97F4A7C15);
        drift(&mut fp, seed | ((i as u64 + 1) << 32), i);
        if let Some(l) = locale {
            fp.locale = l.to_string();
        }
        p.fingerprint = fp;
        p.engine = t.engine.clone();
        p.os_spec = t.os_spec.clone();
        profile::save(&p)?;
        ids.push(p.id);
    }
    Ok(ids)
}
