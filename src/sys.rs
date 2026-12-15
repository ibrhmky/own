use std::process::Command;

/// Keep console helper processes (powershell, taskkill, icacls, cmd) from
/// flashing a console window when called from the GUI build.
pub fn hidden(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Kill a process tree by pid, cross-platform.
pub fn kill_pid(pid: &str) {
    #[cfg(windows)]
    {
        let mut c = Command::new("taskkill");
        let _ = hidden(&mut c).args(["/PID", pid, "/T", "/F"]).output();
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
        let mut c = Command::new("powershell");
        let _ = hidden(&mut c)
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
        let mut c = Command::new("cmd");
        let _ = hidden(&mut c).args(["/C", "start", "", url]).spawn();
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
        let mut c = Command::new("powershell");
        let out = hidden(&mut c)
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