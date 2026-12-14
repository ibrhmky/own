use std::process::Command;

/// Kill a process tree by pid, cross-platform.
pub fn kill_pid(pid: &str) {
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill").args(["/PID", pid, "/T", "/F"]).output();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("kill").args(["-9", pid]).output();
    }
}

/// Kill any browser still holding this profile's user-data-dir.
pub fn kill_existing(user_data: &std::path::Path) {
    #[cfg(windows)]
    {
        let needle = user_data.display().to_string().replace('\'', "''");
        let script = format!(
            "Get-CimInstance Win32_Process -Filter \"Name='chrome.exe'\" | \
             Where-Object {{ $_.CommandLine -like '*{needle}*' }} | ForEach-Object {{ Stop-Process -Id $_.ProcessId -Force }}"
        );
        let _ = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output();
    }
    #[cfg(not(windows))]
    {
        let needle = user_data.display().to_string();
        let _ = Command::new("pkill").args(["-f", &needle]).output();
    }
}

/// Open a URL in the user's default browser. Only called when the caller asks.
pub fn open_url(url: &str) {
    #[cfg(windows)]
    {
        let _ = Command::new("cmd").args(["/C", "start", "", url]).spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("open").arg(url).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = Command::new("xdg-open").arg(url).spawn();
    }
}

/// Debug port of a browser already running on this user-data-dir.
/// GoLogin hands back a stale wsUrl when the profile is already up.
pub fn debug_port_for(user_data: &std::path::Path) -> Option<u16> {
    #[cfg(windows)]
    {
        let needle = user_data.display().to_string().replace('\'', "''");
        let script = format!(
            "Get-CimInstance Win32_Process -Filter \"Name='chrome.exe'\" | \
             Where-Object {{ $_.CommandLine -like '*{needle}*' -and $_.CommandLine -notmatch '--type=' }} | \
             Select-Object -ExpandProperty CommandLine"
        );
        let out = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            if let Some(idx) = line.find("--remote-debugging-port=") {
                let digits: String = line[idx + 24..].chars().take_while(|c| c.is_ascii_digit()).collect();
                if let Ok(port) = digits.parse() {
                    return Some(port);
                }
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        let out = Command::new("pgrep").args(["-af", &user_data.display().to_string()]).output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        for line in text.lines() {
            if let Some(idx) = line.find("--remote-debugging-port=") {
                let digits: String = line[idx + 24..].chars().take_while(|c| c.is_ascii_digit()).collect();
                if let Ok(port) = digits.parse() {
                    return Some(port);
                }
            }
        }
        None
    }
}