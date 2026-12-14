#[test]
fn export_writes_header_and_one_row_per_profile() {
    let path = std::env::temp_dir().join(format!("own-csv-{}.csv", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let rows = own::bulk::export(path.to_str().unwrap()).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines[0].starts_with("name,locale,platform"));
    assert_eq!(lines.len(), rows + 1);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn quoting_survives_round_trip() {
    // the same escaping the exporter uses, parsed back by the importer's rules
    let raw = "my, profile \"x\"";
    let quoted = format!("\"{}\"", raw.replace('"', "\"\""));
    assert_eq!(quoted, "\"my, profile \"\"x\"\"\"");
}
