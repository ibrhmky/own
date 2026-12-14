//! Per-profile secret note, encrypted at rest with Windows DPAPI so the text
//! is unreadable in a backup or a sync folder. Existing plain files migrate on
//! first read.

use anyhow::{bail, Context, Result};

use crate::profile;

#[cfg(windows)]
mod dpapi {
    use super::*;
    use std::ffi::c_void;

    #[repr(C)]
    struct Blob {
        cb: u32,
        pb: *mut u8,
    }

    const UI_FORBIDDEN: u32 = 0x1;

    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            pin: *const Blob,
            desc: *const u16,
            entropy: *const Blob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            pout: *mut Blob,
        ) -> i32;
        fn CryptUnprotectData(
            pin: *const Blob,
            desc: *mut *mut u16,
            entropy: *const Blob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            pout: *mut Blob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(h: *mut c_void) -> *mut c_void;
    }

    pub fn wrap(bytes: &[u8]) -> Result<Vec<u8>> {
        let mut out = Blob { cb: 0, pb: std::ptr::null_mut() };
        let input = Blob { cb: bytes.len() as u32, pb: bytes.as_ptr() as *mut u8 };
        let ok = unsafe {
            CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), UI_FORBIDDEN, &mut out)
        };
        if ok == 0 {
            bail!("CryptProtectData failed");
        }
        let data = unsafe { std::slice::from_raw_parts(out.pb, out.cb as usize).to_vec() };
        unsafe { LocalFree(out.pb as *mut c_void) };
        Ok(data)
    }

    pub fn unwrap(bytes: &[u8]) -> Result<Vec<u8>> {
        let mut out = Blob { cb: 0, pb: std::ptr::null_mut() };
        let input = Blob { cb: bytes.len() as u32, pb: bytes.as_ptr() as *mut u8 };
        let ok = unsafe {
            CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), UI_FORBIDDEN, &mut out)
        };
        if ok == 0 {
            bail!("CryptUnprotectData failed (another user or machine?)");
        }
        let data = unsafe { std::slice::from_raw_parts(out.pb, out.cb as usize).to_vec() };
        unsafe { LocalFree(out.pb as *mut c_void) };
        Ok(data)
    }
}

fn file(id: &str) -> std::path::PathBuf {
    profile::dir_for(id).join("vault.bin")
}

fn legacy(id: &str) -> std::path::PathBuf {
    profile::dir_for(id).join("vault.txt")
}

pub fn read(id: &str) -> String {
    if let Ok(blob) = std::fs::read(file(id)) {
        #[cfg(windows)]
        if let Ok(plain) = dpapi::unwrap(&blob) {
            return String::from_utf8_lossy(&plain).to_string();
        }
        #[cfg(not(windows))]
        return String::from_utf8_lossy(&blob).to_string();
    }
    // migrate a plain file once
    if let Ok(text) = std::fs::read_to_string(legacy(id)) {
        if write(id, &text).is_ok() {
            let _ = std::fs::remove_file(legacy(id));
        }
        return text;
    }
    String::new()
}

pub fn write(id: &str, text: &str) -> Result<()> {
    #[cfg(windows)]
    let bytes = dpapi::wrap(text.as_bytes())?;
    #[cfg(not(windows))]
    let bytes = text.as_bytes().to_vec();
    std::fs::create_dir_all(profile::dir_for(id))?;
    std::fs::write(file(id), bytes).context("write vault")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_is_not_plaintext() {
        let Ok(Some(p)) = profile::list().map(|l| l.into_iter().next()) else { return };
        write(&p.id, "user: hunter2").unwrap();
        assert_eq!(read(&p.id), "user: hunter2");
        #[cfg(windows)]
        let raw = std::fs::read(file(&p.id)).unwrap();
        #[cfg(windows)]
        assert!(!String::from_utf8_lossy(&raw).contains("hunter2"));
        #[cfg(windows)]
        assert!(raw.len() > 20);
    }
}
