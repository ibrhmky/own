use std::process::Command;

use anyhow::{bail, Result};

/// A device reachable through the Android platform tools.
#[derive(Debug, Clone)]
pub struct Device {
    pub serial: String,
    pub model: String,
    pub state: String,
}

pub fn adb() -> &'static str {
    if cfg!(windows) {
        "adb.exe"
    } else {
        "adb"
    }
}

pub fn devices() -> Vec<Device> {
    let out = match Command::new(adb()).arg("devices").arg("-l").output() {
        Ok(o) => o,
        Err(_) => return Vec::new(),
    };
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .skip(1)
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let mut parts = l.split_whitespace();
            let serial = parts.next().unwrap_or("").to_string();
            let state = parts.next().unwrap_or("").to_string();
            let model = l
                .split_whitespace()
                .find_map(|p| p.strip_prefix("model:"))
                .unwrap_or("")
                .replace('_', " ");
            Device { serial, model, state }
        })
        .filter(|d| !d.serial.is_empty())
        .collect()
}

/// Forward a local port to the device's Chrome devtools socket.
pub fn forward(serial: &str, port: u16) -> Result<()> {
    let out = Command::new(adb())
        .args(["-s", serial, "forward", &format!("tcp:{port}"), "localabstract:chrome_devtools_remote"])
        .output()?;
    if !out.status.success() {
        bail!("adb forward failed: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(())
}

/// Make sure Chrome is running with remote debugging on the device.
pub fn ensure_chrome(serial: &str) -> Result<()> {
    let probe = Command::new(adb())
        .args(["-s", serial, "shell", "pidof", "com.android.chrome"])
        .output()?;
    let running = !String::from_utf8_lossy(&probe.stdout).trim().is_empty();
    if !running {
        let _ = Command::new(adb())
            .args([
                "-s",
                serial,
                "shell",
                "am",
                "start",
                "-n",
                "com.android.chrome/com.google.android.apps.chrome.Main",
                "about:blank",
            ])
            .output()?;
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
    Ok(())
}

pub fn clear_forward(serial: &str) {
    let _ = Command::new(adb()).args(["-s", serial, "forward", "--remove-all"]).output();
}
