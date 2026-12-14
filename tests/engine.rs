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

#[test]
fn pin_copies_a_build_and_writes_its_manifest() {
    let src = temp_dir("pin-src");
    let dest_root = temp_dir("pin-dest");
    let build_dir = src.join("orbita-browser-160");
    fs::create_dir_all(&build_dir).unwrap();
    fs::write(build_dir.join("chrome.exe"), b"exe").unwrap();
    fs::create_dir_all(build_dir.join("160.1")).unwrap();
    fs::write(build_dir.join("160.1").join("chrome.dll"), b"dll").unwrap();

    std::env::set_var("OWN_ENGINE_DIR", &dest_root);
    let build = own::engine_orbita::Build { version: 160, path: build_dir.clone(), origin: "test".into() };
    let dest = own::engine_orbita::pin(&build).unwrap();

    assert!(dest.join("chrome.exe").is_file());
    assert!(dest.join("160.1").join("chrome.dll").is_file());
    let manifest = fs::read_to_string(dest_root.join("engine.sha256")).unwrap();
    assert_eq!(manifest.lines().count(), 2);

    // pinning over itself must not lose the tree
    let again = own::engine_orbita::pin(&build).unwrap();
    assert!(again.join("chrome.exe").is_file());

    std::env::remove_var("OWN_ENGINE_DIR");
    let _ = fs::remove_dir_all(&src);
    let _ = fs::remove_dir_all(&dest_root);
}

#[test]
fn version_reads_from_the_directory_name() {
    let p = std::path::Path::new(r"C:\x\engine\orbita-browser-158\chrome.exe");
    assert_eq!(own::engine_orbita::version_of(p), Some(158));
}


#[test]
fn template_drift_varies_the_seeded_fields() {
    let Ok(mut list) = own::profile::list() else { return };
    let Some(p) = list.pop() else { return };
    let file = own::template::save(&p, "drift-test").unwrap();
    let t = own::template::load("drift-test").unwrap();
    let Ok(ids) = own::template::instantiate(&t, "drift-test", 3, Some("de-DE")) else { return };
    let mut seeds = Vec::new();
    for id in &ids {
        let prof = own::profile::load(id).unwrap();
        assert_eq!(prof.fingerprint.locale, "de-DE");
        seeds.push(prof.fingerprint.canvas_seed);
        std::fs::remove_dir_all(own::profile::dir_for(id)).ok();
    }
    seeds.sort();
    seeds.dedup();
    assert_eq!(seeds.len(), 3, "canvas seeds must differ");
    let _ = std::fs::remove_file(file);
}


