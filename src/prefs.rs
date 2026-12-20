use std::fs;
use std::path::Path;

use anyhow::Result;
use serde_json::{json, Map, Value};

use crate::profile::{dir_for, Profile};

/// Chrome pref names use dots as object hierarchy (`gologin.timezone.id` is
/// `gologin: { timezone: { id: ... } }`), not literal dotted keys.
fn put_path(map: &mut Map<String, Value>, key: &str, value: Value) {
    match key.split_once('.') {
        None => {
            map.insert(key.to_string(), value);
        }
        Some((head, rest)) => {
            let entry = map.entry(head.to_string()).or_insert_with(|| Value::Object(Map::new()));
            if !entry.is_object() {
                *entry = Value::Object(Map::new());
            }
            put_path(entry.as_object_mut().unwrap(), rest, value);
        }
    }
}

/// Write the `gologin.*` preference block that a patched Chromium reads.
///
/// The native Orbita build consumes these keys from `Default/Preferences`
/// (see PATCHES.md); writing them keeps `own` compatible with such a build and
/// gives the preload a single source of truth.
pub fn write_prefs(p: &Profile) -> Result<()> {
    let default = dir_for(&p.id).join("userdata").join("Default");
    fs::create_dir_all(&default)?;
    let path = default.join("Preferences");

    let mut root: Map<String, Value> = fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();

    let fp = &p.fingerprint;
    let mut g: Map<String, Value> = Map::new();
    let mut put = |k: &str, v: Value| {
        put_path(&mut g, k, v);
    };

    put("canvasMode", json!(fp.canvas));
    put("canvasNoise", json!((fp.canvas_seed % 100) as f64 / 100.0));
    put("canvasCntPixels", json!(0));
    put("audioContext.enable", json!(fp.audio != "real"));
    put("audioContext.noiseValue", json!(fp.audio_seed % 100));
    // The fetched document carries `fonts.enableMasking`; that path masks without\r\n    // hiding glyphs. Setting this pref as well blanks text, so keep it off.\r\n    put("fonts_masking", json!(false));
    // Masking with an empty family list hides every glyph, so always ship one.
    let families = if fp.fonts.is_empty() {
        crate::profile::default_windows_fonts()
    } else {
        fp.fonts.clone()
    };
    put("fonts.families", json!(families));
    put("client_rects_noise_enable", json!(fp.client_rects != "real"));
    put("get_client_rects_noise", json!(if fp.client_rects == "real" { 0.0 } else { (fp.canvas_seed % 64) as f64 / 20.0 + 1.0 }));
    put("plugins.all_enable", json!(true));
    put("plugins.flash_enable", json!(false));
    put("storage.enable", json!(fp.storage.local_storage));
    put("hardwareConcurrency", json!(fp.hardware_concurrency));
    put("deviceMemory", json!(fp.device_memory as u64 * 1024));
    // The engine derives the emulated OS from the user agent; empty means
    // "not Windows" and the timezone/GPU overrides are then skipped.
    let ua = {
        let ver = if fp.ua_version.is_empty() { "158" } else { fp.ua_version.as_str() };
        if fp.platform.contains("Mac") {
            format!("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{ver} Safari/537.36")
        } else {
            format!("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{ver} Safari/537.36")
        }
    };
    put("userAgent", json!(ua));
    put("navigator.platform", json!(fp.platform));
    put("navigator.max_touch_points", json!(if p.android { 5 } else { 0 }));
    put("languages", json!(format!("{},{}", fp.locale, fp.locale.split('-').next().unwrap_or("en"))));
    put("locale", json!(fp.locale));
    put("doNotTrack", json!(false));
    put("screenWidth", json!(fp.screen_w));
    put("screenHeight", json!(fp.screen_h));
    put("webgl.metadata.mode", json!("mask"));
    put("webgl.metadata.vendor", json!(fp.gpu_vendor));
    put("webgl.metadata.renderer", json!(fp.gpu_renderer));
    put("webglParams.glParamValues", Value::Object(fp.webgl_params.clone()));
    put("webglParams.antialiasing", fp.webgl_metadata.get("antialias").cloned().unwrap_or(json!(true)));
    put("webgl_noise_enable", json!(fp.canvas == "noise"));
    put("webgl_noise_value", json!((fp.canvas_seed % 100) as f64 / 100.0));
    put("webgpu_mask_enable", json!(true));
    put("webGpu.supportedAdapters.highPerformance", Value::Object(fp.webgpu.clone()));
    put("webRtc.mode", json!(fp.webrtc));
    put("webRtc.public_ip", json!(fp.webrtc_ip));
    put("webrtc.enable", json!(fp.webrtc != "off"));
    put("webrtc.should_fill_empty_ice_list", json!(fp.webrtc == "public"));
    put("geoLocation.mode", json!("manual"));
    put("geoLocation.latitude", json!(fp.latitude));
    put("geoLocation.longitude", json!(fp.longitude));
    put("geoLocation.accuracy", json!(40));
    put("timezone.id", json!(fp.timezone));
    put("dns", json!(fp.dns));
    put("mediaDevices.enable", json!(true));
    put("mediaDevices.audioInputs", fp.media_devices.get("audioinput").cloned().unwrap_or(json!(0)));
    put("mediaDevices.audioOutputs", fp.media_devices.get("audiooutput").cloned().unwrap_or(json!(0)));
    put("mediaDevices.videoInputs", fp.media_devices.get("videoinput").cloned().unwrap_or(json!(0)));
    put("mobile.enable", json!(p.android));
    put("mobile.width", json!(if p.android { 412 } else { 0 }));
    put("mobile.height", json!(if p.android { 915 } else { 0 }));
    put("mobile.device_scale_factor", json!(if p.android { 2.625 } else { 1.0 }));
    put("profile_id", json!(p.id));
    put("name", json!(p.name));
    put("startup_urls", json!(p.startup_tabs));
    put("startupUrl", json!(p.start_url));
    put("battery.is_masking", json!(false));
    // The engine starts its network service only when this is set; a proxy is
    // not required for it.
    put("network.enable", json!(true));
    put("proxy.mode", json!(if p.proxy.is_empty() { "none" } else { "http" }));

    root.insert("gologin".into(), Value::Object(g));
    fs::write(&path, serde_json::to_vec_pretty(&Value::Object(root))?)?;
    Ok(())
}

/// Read back the block (used by tests and the fingerprint page).
pub fn read_prefs(id: &str) -> Value {
    let path = dir_for(id).join("userdata").join("Default").join("Preferences");
    fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.get("gologin").cloned())
        .unwrap_or(Value::Null)
}

pub fn ensure_dir(p: &Path) -> Result<()> {
    fs::create_dir_all(p)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dotted_pref_keys_are_written_as_nested_objects() {
        let mut map = Map::new();
        put_path(&mut map, "timezone.id", json!("America/New_York"));
        put_path(&mut map, "geoLocation.mode", json!("manual"));
        put_path(&mut map, "hardwareConcurrency", json!(12));
        assert_eq!(map["timezone"]["id"], json!("America/New_York"));
        assert_eq!(map["geoLocation"]["mode"], json!("manual"));
        assert_eq!(map["hardwareConcurrency"], json!(12));
        assert!(map.get("timezone.id").is_none());
    }
}


