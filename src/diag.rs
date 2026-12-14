//! Diagnostics bundle: one zip that makes a bug report reproducible.
//!
//! Contains versions, engine verdict, recent activity, the tail of the browser
//! log, crash-dump inventory and the fingerprint. Never cookies, never tokens —
//! everything passes through a redactor.

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::json;

use crate::engine_orbita;
use crate::profile::{self, Profile};

const TAIL: usize = 200;

/// Mask bearer tokens, API tokens and proxy passwords in free text.
pub fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        let mut l = line.to_string();
        if let Some(i) = l.find("Bearer ") {
            let start = i + 7;
            let end = l[start..]
                .find(char::is_whitespace)
                .map(|e| start + e)
                .unwrap_or(l.len());
            let tok = &l[start..end];
            l = format!("{}Bearer {}…{}", &l[..i], &tok[..tok.len().min(6)], &l[end..]);
        }
        for key in ["\"api_token\": \"", "\"pin\": \"", "token="] {
            if let Some(i) = l.find(key) {
                let tail = &l[i + key.len()..];
                let end = tail.find(['"', ' ', '&']).unwrap_or(tail.len());
                l = format!("{}{key}{}…{}", &l[..i], &tail[..end.min(6)], &tail[end..]);
            }
        }
        if let Some(at) = l.find('@') {
            if let Some(colon) = l[..at].rfind(':') {
                let scheme_dots = l[..colon].rfind('/').map(|s| s + 1).unwrap_or(0);
                if colon > scheme_dots {
                    let head = &l[..colon + 1];
                    let l2 = format!("{head}***{}", &l[at..]);
                    l = l2;
                }
            }
        }
        out.push_str(&l);
        out.push('\n');
    }
    out
}

fn tail(path: &Path, n: usize) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(n);
    Some(lines[start..].join("\n"))
}

fn engine_section(out: &mut String) {
    match engine_orbita::exe() {
        Ok(e) => {
            out.push_str(&format!(
                "engine: {}\nversion: {:?}\nverified: {}\n",
                e.display(),
                engine_orbita::version_of(&e),
                engine_orbita::verify(&e)
            ));
        }
        Err(e) => out.push_str(&format!("engine: none ({e})\n")),
    }
    match engine_orbita::update_available() {
        Some(b) => out.push_str(&format!("update available: {} at {}\n", b.version, b.path.display())),
        None => out.push_str("update available: no\n"),
    }
}

fn crash_section(userdata: &Path) -> String {
    let mut out = String::new();
    for dir in ["Crashpad", "Crashpad/reports", "Crash Reports"] {
        let p = userdata.join(dir);
        if let Ok(rd) = std::fs::read_dir(&p) {
            for f in rd.flatten() {
                let meta = f.metadata().ok();
                out.push_str(&format!(
                    "{}  {} bytes\n",
                    f.path().display(),
                    meta.map(|m| m.len()).unwrap_or(0)
                ));
            }
        }
    }
    if out.is_empty() {
        out.push_str("no crash dumps\n");
    }
    out
}

fn activity_section(id: &str) -> String {
    let path = profile::root().join("activity.jsonl");
    let Some(text) = tail(&path, 2000) else { return "no activity log\n".into() };
    let own: Vec<&str> = text.lines().filter(|l| l.contains(id)).collect();
    let start = own.len().saturating_sub(TAIL);
    if own.is_empty() {
        "no activity for this profile\n".into()
    } else {
        own[start..].join("\n")
    }
}

/// Write a bundle and return its path.
pub fn bundle(id: &str) -> Result<PathBuf> {
    let p: Profile = profile::load(id)?;
    let dir = profile::dir_for(&p.id);
    let userdata = dir.join("userdata");
    let stamp = profile::now();

    let mut summary = String::new();
    summary.push_str(&format!(
        "own {} — diagnostics\nprofile: {} ({})\nengine mode: {}\nheadless: {}\nos: {}\nran: {}\n\n",
        env!("CARGO_PKG_VERSION"),
        p.name,
        p.id,
        p.engine,
        p.headless,
        std::env::var("OS").unwrap_or_else(|_| "windows".into()),
        profile::now()
    ));
    engine_section(&mut summary);
    summary.push_str(&format!(
        "\nproxy: {}\nstart url: {}\n\nfingerprint:\n{}\n",
        if p.proxy.is_empty() { "none".into() } else { redact(&p.proxy) },
        p.start_url,
        serde_json::to_string_pretty(&p.fingerprint).unwrap_or_default()
    ));
    if let Ok(settings) = std::fs::read_to_string(profile::root().join("settings.json")) {
        summary.push_str("\nsettings (redacted):\n");
        summary.push_str(&redact(&settings));
    }

    let mut prefs = String::new();
    if let Ok(text) = std::fs::read_to_string(userdata.join("Default").join("Preferences")) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
            prefs = serde_json::to_string_pretty(&json!({ "gologin": v.get("gologin") })).unwrap_or_default();
        }
    }

    let path = dir.join(format!("diag-{stamp}.zip"));
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&path)?);
    let opts = zip::write::SimpleFileOptions::default();
    let mut add = |zip: &mut zip::ZipWriter<std::fs::File>, name: &str, body: &str| -> Result<()> {
        zip.start_file(name, opts)?;
        zip.write_all(body.as_bytes())?;
        Ok(())
    };
    add(&mut zip, "summary.txt", &summary)?;
    add(&mut zip, "activity.txt", &redact(&activity_section(&p.id)))?;
    add(&mut zip, "crashes.txt", &crash_section(&userdata))?;
    if !prefs.is_empty() {
        add(&mut zip, "prefs-gologin.json", &prefs)?;
    }
    if let Some(log) = tail(&userdata.join("chrome_debug.log"), TAIL) {
        add(&mut zip, "chrome_debug.log", &redact(&log))?;
    }
    zip.finish()?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::redact;

    #[test]
    fn masks_secrets() {
        let r = redact("Authorization: Bearer abcdefghijkl \"api_token\": \"zzzzzzzzzz\" http://u:secret@host:1");
        assert!(!r.contains("abcdefghij"));
        assert!(!r.contains("zzzzzzzzzz"));
        assert!(!r.contains("secret"));
        assert!(r.contains("***@host"));
    }
}


