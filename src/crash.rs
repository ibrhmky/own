//! Crash capture: when a browser dies unexpectedly, keep a small report and
//! mark the profile so the UI can point at diagnostics instead of pretending
//! everything is fine.

use std::path::PathBuf;

use serde_json::json;

use crate::profile;

/// Write a crash report for a profile. `exit` is the child exit code when the
/// process object survived; a killed/forwarding launcher leaves it `None`.
pub fn record(id: &str, exit: Option<i32>, port: u16) -> PathBuf {
    let dir = profile::dir_for(id);
    let stamp = profile::now();
    let log = std::fs::read_to_string(dir.join("userdata").join("chrome_debug.log")).unwrap_or_default();
    let tail: Vec<&str> = log.lines().rev().take(60).collect();
    let dumps = std::fs::read_dir(dir.join("userdata").join("Crashpad"))
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().to_string())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let report = json!({
        "at": stamp,
        "port": port,
        "exit": exit,
        "crashpad": dumps,
        "log_tail": tail.into_iter().rev().collect::<Vec<_>>().join("\n"),
    });
    let path = dir.join(format!("crash-{stamp}.json"));
    let _ = std::fs::write(&path, serde_json::to_string_pretty(&report).unwrap_or_default());

    if let Ok(mut p) = profile::load(id) {
        p.status = "crashed".into();
        let _ = profile::save(&p);
    }
    crate::activity::log(
        "crash",
        id,
        &format!("exit={:?} report={}", exit, path.file_name().unwrap_or_default().to_string_lossy()),
    );
    path
}

#[cfg(test)]
mod tests {
    #[test]
    fn writes_a_report_and_marks_the_profile() {
        let Ok(Some(p)) = crate::profile::list().map(|l| l.into_iter().next()) else { return };
        let path = super::record(&p.id, Some(9), 1);
        assert!(path.is_file());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"exit\": 9"));
        assert_eq!(crate::profile::load(&p.id).unwrap().status, "crashed");
        let _ = std::fs::remove_file(path);
    }
}
