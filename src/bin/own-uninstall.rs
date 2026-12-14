//! own uninstall: stops the app, removes the install, shortcut and hosts line.
//! Profiles in %APPDATA%\OwnBrowser are kept.
//!
//! Windows cannot delete the exe it is running from, so the first invocation
//! copies itself to %TEMP% and re-runs there before the removal.

use std::path::PathBuf;

fn main() {
    let dest = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default())
        .join("OwnBrowser")
        .join("app");

    if std::env::args().nth(1).as_deref() != Some("--detached") {
        println!("own uninstall\n  {}", dest.display());
        let me = std::env::current_exe().unwrap_or_default();
        let tmp = std::env::temp_dir().join("own-uninstall-run.exe");
        if std::fs::copy(&me, &tmp).is_ok() {
            let _ = std::process::Command::new(&tmp).arg("--detached").spawn();
            return;
        }
    }

    for name in ["own-app.exe", "own-mcp.exe", "own.exe"] {
        let _ = std::process::Command::new("taskkill")
            .args(["/IM", name, "/F", "/T"])
            .output();
    }
    std::thread::sleep(std::time::Duration::from_millis(900));

    // a killed browser or the AV scanner can still hold files for a moment
    let mut removed = false;
    for _ in 0..6 {
        if std::fs::remove_dir_all(&dest).is_ok() {
            removed = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(700));
    }

    let lnk = PathBuf::from(std::env::var("APPDATA").unwrap_or_default())
        .join(r"Microsoft\Windows\Start Menu\Programs\own.lnk");
    let _ = std::fs::remove_file(&lnk);

    let hosts = PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into()))
        .join(r"System32\drivers\etc\hosts");
    if let Ok(text) = std::fs::read_to_string(&hosts) {
        if text.contains("own.local") {
            let kept: Vec<&str> = text.lines().filter(|l| !l.contains("own.local")).collect();
            match std::fs::write(&hosts, kept.join("\r\n") + "\r\n") {
                Ok(_) => println!("  hosts line removed"),
                Err(_) => println!("  hosts line kept (not writable)"),
            }
        }
    }

    println!(
        "{}",
        if removed {
            "removed. profiles in %APPDATA%\\OwnBrowser were kept."
        } else {
            "removal incomplete - something still holds the files; re-run uninstall.exe"
        }
    );
    std::thread::sleep(std::time::Duration::from_millis(1500));
}
