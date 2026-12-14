use std::fs;

use anyhow::Result;

use crate::profile::{self, Profile};

const HEADER: &str = "name,locale,platform,screen_w,screen_h,dpr,cores,memory,gpu,canvas,audio,webrtc,proxy,start_url,folder,tags,notes";

fn esc(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

pub fn export(path: &str) -> Result<usize> {
    let mut out = String::from(HEADER);
    out.push('\n');
    let list = profile::list()?;
    for p in &list {
        let f = &p.fingerprint;
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
            esc(&p.name),
            esc(&f.locale),
            esc(&f.platform),
            f.screen_w,
            f.screen_h,
            f.dpr,
            f.hardware_concurrency,
            f.device_memory,
            esc(&f.gpu_renderer),
            esc(&f.canvas),
            esc(&f.audio),
            esc(&f.webrtc),
            esc(&p.proxy),
            esc(&p.start_url),
            esc(&p.folder),
            esc(&p.tags.join("|")),
            esc(&p.notes),
        ));
    }
    fs::write(path, out)?;
    Ok(list.len())
}

fn split_csv(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut q = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if q => {
                if chars.peek() == Some(&'"') {
                    cur.push('"');
                    chars.next();
                } else {
                    q = false;
                }
            }
            '"' => q = true,
            ',' if !q => {
                out.push(cur.clone());
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

pub fn import(path: &str) -> Result<usize> {
    let text = fs::read_to_string(path)?;
    let mut n = 0;
    for (i, line) in text.lines().enumerate() {
        if i == 0 || line.trim().is_empty() {
            continue;
        }
        let cols = split_csv(line);
        if cols.len() < 3 {
            continue;
        }
        let get = |idx: usize| cols.get(idx).map(|s| s.trim().to_string()).unwrap_or_default();
        let name = get(0);
        let mut p = profile::new_profile(&name, &get(12), Some(&get(1)), &get(13))?;
        let f = &mut p.fingerprint;
        if !get(2).is_empty() {
            f.platform = get(2);
        }
        if let Ok(v) = get(3).parse() {
            f.screen_w = v;
        }
        if let Ok(v) = get(4).parse() {
            f.screen_h = v;
        }
        if let Ok(v) = get(5).parse() {
            f.dpr = v;
        }
        if let Ok(v) = get(6).parse() {
            f.hardware_concurrency = v;
        }
        if let Ok(v) = get(7).parse() {
            f.device_memory = v;
        }
        if !get(8).is_empty() {
            f.gpu_renderer = get(8);
        }
        if !get(9).is_empty() {
            f.canvas = get(9);
        }
        if !get(10).is_empty() {
            f.audio = get(10);
        }
        if !get(11).is_empty() {
            f.webrtc = get(11);
        }
        p.folder = get(14);
        p.tags = get(15).split('|').filter(|t| !t.is_empty()).map(|t| t.to_string()).collect();
        p.notes = get(16);
        profile::save(&p)?;
        n += 1;
    }
    Ok(n)
}

/// Apply an action to every profile whose name contains `filter` ("" = all).
pub fn bulk(action: &str, filter: &str) -> Result<Vec<(String, String)>> {
    let list: Vec<Profile> = profile::list()?
        .into_iter()
        .filter(|p| filter.is_empty() || p.name.to_lowercase().contains(&filter.to_lowercase()))
        .collect();
    let mut out = Vec::new();
    for p in list {
        match action {
            "delete" => {
                if let Ok(pid) = fs::read_to_string(profile::dir_for(&p.id).join("pid")) {
                    crate::sys::kill_pid(pid.trim());
                }
                let ok = fs::remove_dir_all(profile::dir_for(&p.id)).is_ok();
                out.push((p.id, if ok { "deleted".into() } else { "failed".to_string() }));
            }
            "stop" => {
                if let Ok(pid) = fs::read_to_string(profile::dir_for(&p.id).join("pid")) {
                    crate::sys::kill_pid(pid.trim());
                }
                out.push((p.id, "stopped".into()));
            }
            "repair" => {
                profile::repair(&p.id)?;
                out.push((p.id, "repaired".into()));
            }
            _ => out.push((p.id, "unknown".into())),
        }
    }
    Ok(out)
}
