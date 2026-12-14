use std::io::Read;

#[test]
fn bundle_has_summary_and_masks_tokens() {
    let Ok(mut list) = own::profile::list() else { return };
    let Some(p) = list.pop() else { return };
    let path = own::diag::bundle(&p.id).expect("bundle");
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    assert!(zip.by_name("summary.txt").is_ok());
    assert!(zip.by_name("activity.txt").is_ok());
    let mut summary = String::new();
    zip.by_name("summary.txt").unwrap().read_to_string(&mut summary).unwrap();
    assert!(summary.contains("own "));
    assert!(summary.contains(&p.id));
    // a JWT in the prefs/token path must never appear whole
    assert!(!summary.contains("eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9."));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn redactor_masks_proxy_password() {
    let out = own::diag::redact("http://alice:hunter2@1.2.3.4:8080");
    assert!(out.contains("***@1.2.3.4"));
    assert!(!out.contains("hunter2"));
}

#[test]
fn recorder_throttles_frames_and_writes_a_manifest() {
    let Ok(mut list) = own::profile::list() else { return };
    let Some(p) = list.pop() else { return };
    let dir = own::recorder::start(&p.id).expect("start");
    assert!(dir.push(b"first").unwrap());
    // immediately again: throttled
    assert!(!dir.push(b"second").unwrap());
    assert_eq!(own::recorder::frames_in(dir.dir()), 1);
    let manifest = std::fs::read_to_string(dir.dir().join("manifest.json")).unwrap();
    assert!(manifest.contains("frame-00001.png"));
    std::thread::sleep(std::time::Duration::from_millis(950));
    assert!(dir.push(b"third").unwrap());
    assert_eq!(own::recorder::frames_in(dir.dir()), 2);
    let _ = std::fs::remove_dir_all(dir.dir());
}
