use std::fs;

use sha2::{Digest, Sha256};

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("own-test-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn manifest_accepts_matching_hashes() {
    let dir = temp_dir("manifest-ok");
    let exe = dir.join("chrome.exe");
    fs::write(&exe, b"engine bytes").unwrap();
    let hash = hex::encode(Sha256::digest(b"engine bytes"));
    fs::write(dir.join("engine.sha256"), format!("{hash}  chrome.exe\n")).unwrap();
    assert!(own::engine_orbita::verify(&exe));

    // a swapped byte has to be reported
    fs::write(&exe, b"engine bytez").unwrap();
    assert!(!own::engine_orbita::verify(&exe));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn missing_manifest_is_not_a_failure() {
    let dir = temp_dir("manifest-none");
    let exe = dir.join("chrome.exe");
    fs::write(&exe, b"x").unwrap();
    assert!(own::engine_orbita::verify(&exe));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn env_override_wins_for_engine_path() {
    let dir = temp_dir("override");
    let exe = dir.join("chrome.exe");
    fs::write(&exe, b"x").unwrap();
    std::env::set_var("OWN_ORBITA", &exe);
    assert_eq!(own::engine_orbita::exe().unwrap(), exe);
    std::env::remove_var("OWN_ORBITA");
}

#[test]
fn locale_maps_to_country() {
    assert_eq!(own::proxysource::country_for_locale("de-DE"), Some("DE"));
    assert_eq!(own::proxysource::country_for_locale("xx-YY"), None);
}
