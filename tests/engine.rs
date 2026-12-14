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
    let p = std::path::Path::new("x").join("engine").join("orbita-browser-158").join("chrome.exe");
    assert_eq!(own::engine_orbita::version_of(&p), Some(158));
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



#[test]
fn sync_pushes_takes_and_tombstones() {
    let src = temp_dir("sync-store");
    let remote = temp_dir("sync-remote");
    std::env::set_var("OWN_SYNC_DIR", &remote);
    std::env::set_var("OWN_HOME", &src);
    let made = own::profile::new_profile("one", "", None, "").unwrap();
    let id = made.id.clone();
    let pdir = src.join("profiles").join(&id);

    eprintln!("root={:?} listed={:?}", own::profile::root(), own::profile::list().map(|l| l.len()));
    let sent = own::sync_dir::push().unwrap();
    assert_eq!(sent, 1);
    assert!(remote.join("profiles").join(format!("{id}.json")).is_file());

    // remote edit wins on pull
    let mut remote_edit = made.clone();
    remote_edit.name = "two".into();
    // timestamps have second granularity: pass a second, then write
    std::thread::sleep(std::time::Duration::from_millis(1600));
    fs::write(remote.join("profiles").join(format!("{id}.json")), serde_json::to_vec(&remote_edit).unwrap()).unwrap();
    let took = own::sync_dir::pull().unwrap();
    assert_eq!(took, 1);
    let text = fs::read_to_string(pdir.join("profile.json")).unwrap();
    assert!(text.contains("two"));

    // local delete publishes a tombstone and is not resurrected
    fs::remove_dir_all(&pdir).unwrap();
    own::sync_dir::push().unwrap();
    assert!(remote.join("tombstones").join(id).is_file());
    own::sync_dir::pull().unwrap();
    assert!(!pdir.exists());

    std::env::remove_var("OWN_SYNC_DIR");
    std::env::remove_var("OWN_HOME");
    let _ = fs::remove_dir_all(&src);
    let _ = fs::remove_dir_all(&remote);
}









#[test]
fn pin_keeps_three_newest_and_resolves_a_version() {
    let root = temp_dir("pin3");
    std::env::set_var("OWN_ENGINE_DIR", &root);
    for v in [150u32, 151, 152, 153] {
        let src = root.join(format!("src-{v}"));
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("chrome.exe"), b"x").unwrap();
        let b = own::engine_orbita::Build { version: v, path: src, origin: "test".into() };
        own::engine_orbita::pin(&b).unwrap();
    }
    let kept: Vec<String> = fs::read_dir(&root)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.starts_with("orbita-browser-"))
        .collect();
    assert_eq!(kept.len(), 3, "only three builds are kept: {kept:?}");
    assert!(!kept.contains(&"orbita-browser-150".to_string()));
    let pinned = own::engine_orbita::exe_for("153").unwrap();
    assert!(pinned.ends_with("orbita-browser-153/chrome.exe") || pinned.ends_with(r"orbita-browser-153\chrome.exe"));
    assert!(own::engine_orbita::exe_for("999").is_err());
    std::env::remove_var("OWN_ENGINE_DIR");
    let _ = fs::remove_dir_all(&root);
}