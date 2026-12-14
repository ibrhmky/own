//! own setup: extracts the payload appended to this executable and installs
//! per-user, so no elevation is needed. `uninstall.exe` (installed) reverses it.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

const MAGIC: &[u8; 8] = b"OWNSETUP";

fn own_exe() -> Result<PathBuf> {
    std::env::current_exe().context("own path")
}

/// Payload offset/length from the 16-byte footer.
fn payload_range(path: &Path) -> Result<(u64, u64)> {
    let mut f = File::open(path)?;
    let size = f.metadata()?.len();
    if size < 16 {
        bail!("no payload (this exe was not packed)");
    }
    f.seek(SeekFrom::End(-16))?;
    let mut foot = [0u8; 16];
    f.read_exact(&mut foot)?;
    if &foot[..8] != MAGIC {
        bail!("no payload footer");
    }
    let len = u64::from_le_bytes(foot[8..16].try_into().unwrap());
    if len == 0 || len + 16 > size {
        bail!("payload length looks wrong");
    }
    Ok((size - 16 - len, len))
}

fn main() -> Result<()> {
    let exe = own_exe()?;
    let (start, len) = payload_range(&exe)?;

    let dest = PathBuf::from(std::env::var("LOCALAPPDATA").context("LOCALAPPDATA")?)
        .join("OwnBrowser")
        .join("app");
    println!("own setup\n  from {}\n  to   {}", exe.display(), dest.display());

    // stage the archive beside us, then unpack
    let tmp = std::env::temp_dir().join(format!("own-setup-{}.zip", std::process::id()));
    {
        let mut src = File::open(&exe)?;
        src.seek(SeekFrom::Start(start))?;
        let mut out = File::create(&tmp)?;
        std::io::copy(&mut src.take(len), &mut out)?;
        out.flush()?;
    }

    if dest.exists() {
        println!("  updating existing install");
        let _ = std::process::Command::new("taskkill")
            .args(["/IM", "own-app.exe", "/F", "/T"])
            .output();
        let _ = std::process::Command::new("taskkill")
            .args(["/IM", "own-mcp.exe", "/F", "/T"])
            .output();
        std::thread::sleep(std::time::Duration::from_millis(800));
        std::fs::remove_dir_all(&dest).ok();
    }
    std::fs::create_dir_all(&dest)?;

    let f = File::open(&tmp)?;
    let mut zip = zip::ZipArchive::new(f)?;
    let total = zip.len();
    for i in 0..total {
        let mut entry = zip.by_index(i)?;
        let Some(rel) = entry.enclosed_name() else { continue };
        let path = dest.join(rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&path)?;
            continue;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&path)?;
        std::io::copy(&mut entry, &mut out)?;
    }
    let _ = std::fs::remove_file(&tmp);
    println!("  {total} files");

    // tolerate a package that carries its own top-level folder
    let mut dest = dest;
    if !dest.join("own-app.exe").exists() {
        if let Ok(mut rd) = std::fs::read_dir(&dest) {
            let dirs: Vec<_> = rd.by_ref().filter_map(|e| e.ok()).filter(|e| e.path().is_dir()).collect();
            if dirs.len() == 1 && dirs[0].path().join("own-app.exe").exists() {
                dest = dirs[0].path();
                println!("  (payload root: {})", dest.display());
            }
        }
    }

    // the renderer sandbox needs read access on the engine
    for sid in ["*S-1-15-2-1:(OI)(CI)(RX)", "*S-1-5-32-545:(OI)(CI)(RX)"] {
        let _ = std::process::Command::new("icacls")
            .arg(dest.join("engine"))
            .arg("/grant")
            .arg(sid)
            .arg("/T")
            .arg("/C")
            .arg("/Q")
            .output();
    }

    // offline licence host; the engine falls back to a public resolver without it
    let hosts = PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into()))
        .join(r"System32\drivers\etc\hosts");
    let added = std::fs::read_to_string(&hosts)
        .map(|t| !t.lines().any(|l| l.trim_start().starts_with("127.0.0.1 own.local")))
        .unwrap_or(false);
    if added {
        match std::fs::OpenOptions::new().append(true).open(&hosts) {
            Ok(mut f) => {
                let _ = f.write_all(b"\r\n127.0.0.1 own.local\r\n");
                println!("  hosts: own.local added");
            }
            Err(_) => println!("  hosts: not writable, using nip.io fallback when online"),
        }
    }

    let programs = PathBuf::from(std::env::var("APPDATA").unwrap_or_default())
        .join(r"Microsoft\Windows\Start Menu\Programs\own.lnk");
    let lnk = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';$s.IconLocation='{}';$s.Save()",
        programs.display(),
        dest.join("own-app.exe").display(),
        dest.display(),
        dest.join("assets\\own.ico").display()
    );
    let _ = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &lnk])
        .output();

    println!("done. launching.");
    let _ = std::process::Command::new(dest.join("own-app.exe")).spawn();
    println!("start 'own' from the Start Menu later.");
    Ok(())
}

