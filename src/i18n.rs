//! Tiny string table: JSON files under `assets/lang/` compiled in, plus an
//! optional user override in `%APPDATA%/OwnBrowser/lang/<code>.json`.
//! Lookup order: user (language) → builtin (language) → builtin (en) → key.

use std::collections::HashMap;
use std::sync::OnceLock;

const LANGS: &[(&str, &str)] = &[
    ("en", include_str!("../assets/lang/en.json")),
    ("tr", include_str!("../assets/lang/tr.json")),
    ("de", include_str!("../assets/lang/de.json")),
    ("es", include_str!("../assets/lang/es.json")),
    ("ru", include_str!("../assets/lang/ru.json")),
];

type Table = HashMap<String, String>;

fn builtin() -> &'static HashMap<String, Table> {
    static T: OnceLock<HashMap<String, Table>> = OnceLock::new();
    T.get_or_init(|| {
        LANGS
            .iter()
            .map(|(code, json)| (code.to_string(), serde_json::from_str::<Table>(json).unwrap_or_default()))
            .collect()
    })
}

fn user(code: &str) -> Table {
    let path = crate::profile::root().join("lang").join(format!("{code}.json"));
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<Table>(&t).ok())
        .unwrap_or_default()
}

pub fn tr(lang: &str, key: &str) -> String {
    let lang = if lang.is_empty() { "en" } else { lang };
    let base = lang.split(['-', '_']).next().unwrap_or("en");
    if let Some(v) = user(lang).get(key) {
        return v.clone();
    }
    if let Some(v) = builtin().get(base).and_then(|t| t.get(key)) {
        return v.clone();
    }
    if let Some(v) = builtin().get("en").and_then(|t| t.get(key)) {
        return v.clone();
    }
    key.to_string()
}

pub fn languages() -> Vec<String> {
    LANGS.iter().map(|(c, _)| c.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::tr;

    #[test]
    fn falls_back_to_english_then_key() {
        assert_eq!(tr("tr", "profiles"), "Profiller");
        assert_eq!(tr("de", "profiles"), "Profile");
        // a key absent from a stub locale falls back to English
        assert_eq!(tr("de", "randomize"), "Randomize");
        // an unknown key is echoed
        assert_eq!(tr("tr", "no_such_key"), "no_such_key");
        assert_eq!(tr("zz", "profiles"), "Profiles");
    }
}
