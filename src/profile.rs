use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Storage persistence switches (GoLogin `storage.*`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Storage {
    pub local_storage: bool,
    pub indexed_db: bool,
    pub passwords: bool,
    pub tabs: bool,
    pub history: bool,
    pub bookmarks: bool,
}

impl Default for Storage {
    fn default() -> Self {
        Storage { local_storage: true, indexed_db: true, passwords: true, tabs: true, history: true, bookmarks: true }
    }
}

/// Site permission states granted at start (GoLogin `permissions.*`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Permissions {
    pub geolocation: bool,
    pub notifications: bool,
    pub clipboard: bool,
    pub media: bool,
    pub midi: bool,
}

impl Default for Permissions {
    fn default() -> Self {
        Permissions { geolocation: true, notifications: true, clipboard: true, media: false, midi: false }
    }
}

/// Canned, internally-consistent fingerprints. Every profile gets one, so no two
/// profiles share the same machine identity.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Fingerprint {
    #[serde(default = "d_platform")]
    pub platform: String,
    #[serde(default = "d_noise")]
    pub canvas: String, // real | noise | block
    #[serde(default = "d_noise")]
    pub audio: String, // real | noise | masked
    #[serde(default)]
    pub ua_version: String,
    #[serde(default = "d_vendor")]
    pub vendor: String,
    #[serde(default)]
    pub oscpu: String,
    pub locale: String,
    #[serde(default)]
    pub auto_lang: bool,
    pub timezone: String,
    pub latitude: f64,
    pub longitude: f64,
    pub screen_w: u32,
    pub screen_h: u32,
    pub dpr: f64,
    pub hardware_concurrency: u32,
    pub device_memory: u32,
    pub gpu_vendor: String,
    pub gpu_renderer: String,
    /// GL parameter overrides, GoLogin `webglParams` shape.
    #[serde(default)]
    pub webgl_params: serde_json::Map<String, Value>,
    /// WebGPU adapter identity, GoLogin `webGpu` shape.
    #[serde(default)]
    pub webgpu: serde_json::Map<String, Value>,
    #[serde(default = "d_noise")]
    pub client_rects: String, // real | noise
    #[serde(default)]
    pub webgl_metadata: serde_json::Map<String, Value>,
    #[serde(default)]
    pub check_cookies: bool,
    #[serde(default = "d_true")]
    pub google_services: bool,
    #[serde(default)]
    pub debug_mode: bool,
    #[serde(default)]
    pub fonts: Vec<String>,
    #[serde(default = "d_real")]
    pub font_mode: String, // real | masked | custom
    #[serde(default = "d_media")]
    pub media_devices: Value,
    #[serde(default)]
    pub dns: String,
    #[serde(default)]
    pub launch_arguments: Vec<String>,
    pub canvas_seed: u64,
    pub audio_seed: u64,
    pub webrtc: String, // public | off | real | custom
    #[serde(default)]
    pub webrtc_ip: String,
    #[serde(default)]
    pub storage: Storage,
    #[serde(default)]
    pub permissions: Permissions,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    /// Owning user (multi-tenant filter).
    #[serde(default)]
    pub owner: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub folder: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub last_launch: String,
    #[serde(default)]
    pub status: String,
    pub name: String,
    pub created: String,
    pub fingerprint: Fingerprint,
    #[serde(default)]
    pub proxy: String,
    /// engine build to use (158), empty = newest
    #[serde(default)]
    pub engine_pin: String,
    /// off | session | sticky — rotation policy for the proxy above.
    #[serde(default = "d_proxy_mode")]
    pub proxy_mode: String,
    /// sticky lifetime in seconds
    #[serde(default = "d_proxy_ttl")]
    pub proxy_ttl: u64,
    #[serde(default)]
    pub proxy_rotated_at: String,
    /// local day (YYYY-MM-DD) the daily counter belongs to
    #[serde(default)]
    pub proxy_day: String,
    #[serde(default)]
    pub proxy_used_today: u64,
    /// 0 = unlimited
    #[serde(default)]
    pub proxy_daily_seconds: u64,
    #[serde(default)]
    pub start_url: String,
    /// Attach to an already-running remote browser instead of launching locally.
    #[serde(default)]
    pub remote_ws: String,
    #[serde(default = "d_osspec")]
    pub os_spec: String,
    /// "chrome" (own-launched) or "gologin" (licensed Orbita via GoLogin).
    #[serde(default = "d_engine")]
    pub engine: String,
    /// GoLogin profile id to drive when engine = gologin.
    #[serde(default)]
    pub engine_profile: String,
    #[serde(default)]
    pub headless: bool,
    /// Mobile profile: Android UA + touch + mobile viewport (local stand-in for Cloud Android).
    #[serde(default)]
    pub android: bool,
    /// ADB serial for a real device; empty = local emulation.
    #[serde(default)]
    pub android_serial: String,
    #[serde(default = "d_device")]
    pub device: String,
    #[serde(default)]
    pub startup_tabs: Vec<String>,
    #[serde(default)]
    pub bookmarks: Vec<[String; 2]>,
    #[serde(default)]
    pub extensions: Vec<String>,
}

const LOCALES: &[(&str, &str, f64, f64)] = &[
    ("de-DE", "Europe/Berlin", 52.5200, 13.4050),
    ("en-US", "America/New_York", 40.7128, -74.0060),
    ("en-GB", "Europe/London", 51.5072, -0.1276),
    ("tr-TR", "Europe/Istanbul", 41.0082, 28.9784),
    ("fr-FR", "Europe/Paris", 48.8566, 2.3522),
    ("nl-NL", "Europe/Amsterdam", 52.3676, 4.9041),
    ("es-ES", "Europe/Madrid", 40.4168, -3.7038),
    ("pl-PL", "Europe/Warsaw", 52.2297, 21.0122),
    ("it-IT", "Europe/Rome", 41.9028, 12.4964),
    ("pt-BR", "America/Sao_Paulo", -23.5505, -46.6333),
    ("id-ID", "Asia/Jakarta", -6.2088, 106.8456),
    ("ja-JP", "Asia/Tokyo", 35.6762, 139.6503),
];

const GPUS: &[(&str, &str)] = &[
    ("Google Inc. (Intel)", "ANGLE (Intel, Intel(R) Iris(R) Xe Graphics (0x00009A49) Direct3D11 vs_5_0 ps_5_0, D3D11)"),
    ("Google Inc. (Intel)", "ANGLE (Intel, Intel(R) UHD Graphics 630 (0x00003E9B) Direct3D11 vs_5_0 ps_5_0, D3D11)"),
    ("Google Inc. (NVIDIA)", "ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 Direct3D11 vs_5_0 ps_5_0, D3D11)"),
    ("Google Inc. (AMD)", "ANGLE (AMD, AMD Radeon RX 6600 Direct3D11 vs_5_0 ps_5_0, D3D11)"),
    ("Google Inc. (Intel)", "ANGLE (Intel, Intel(R) Arc(TM) A770 Graphics (0x000056A0) Direct3D11 vs_5_0 ps_5_0, D3D11)"),
];

const SCREENS: &[(u32, u32, f64)] = &[
    (1920, 1080, 1.0),
    (1536, 864, 1.25),
    (1366, 768, 1.0),
    (2560, 1440, 1.25),
    (1600, 900, 1.0),
    (1440, 900, 1.0),
];

/// Windows font stack a fresh install actually has.
const WIN_FONTS: &[&str] = &[
    "Arial", "Calibri", "Cambria", "Cambria Math", "Candara", "Comic Sans MS", "Consolas", "Constantia",
    "Corbel", "Courier New", "Ebrima", "Franklin Gothic Medium", "Gabriola", "Gadugi", "Georgia",
    "Impact", "Ink Free", "Javanese Text", "Leelawadee UI", "Lucida Console", "Lucida Sans Unicode",
    "Malgun Gothic", "Marlett", "Microsoft Himalaya", "Microsoft JhengHei", "Microsoft Sans Serif",
    "Microsoft YaHei", "MingLiU-ExtB", "Mongolian Baiti", "MS Gothic", "MV Boli", "Myanmar Text",
    "Nirmala UI", "Palatino Linotype", "Segoe MDL2 Assets", "Segoe Print", "Segoe Script", "Segoe UI",
    "Segoe UI Emoji", "Segoe UI Historic", "Segoe UI Symbol", "SimSun", "Sitka", "Sylfaen", "Symbol",
    "Tahoma", "Times New Roman", "Trebuchet MS", "Verdana", "Webdings", "Wingdings", "Yu Gothic",
];

pub fn default_windows_fonts() -> Vec<String> {
    WIN_FONTS.iter().map(|f| f.to_string()).collect()
}

/// SplitMix64 — deterministic picks from a seed.
fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E3779B97F4A7C15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
    z ^ (z >> 31)
}

fn pick(seed: u64, salt: u64, n: usize) -> usize {
    (mix(seed ^ salt) % n as u64) as usize
}

fn d_platform() -> String { "Win32".into() }
fn d_proxy_mode() -> String {
    "off".into()
}
fn d_proxy_ttl() -> u64 {
    900
}
fn d_osspec() -> String { "win11".into() }
fn d_engine() -> String { "chrome".into() }
fn d_device() -> String { "Pixel 7".into() }
fn d_noise() -> String { "noise".into() }
fn d_real() -> String { "real".into() }
fn d_true() -> bool { true }
fn d_vendor() -> String { "Google Inc.".into() }
fn d_media() -> Value {
    serde_json::json!({ "audioinput": 1, "audiooutput": 2, "videoinput": 1 })
}

/// GL parameter table matching the selected GPU (GoLogin `webglParams`).
fn gl_params_for(renderer: &str) -> serde_json::Map<String, Value> {
    let mut m = serde_json::Map::new();
    let (tex, viewport, vert_uniform, frag_uniform, tex_units) = if renderer.contains("RTX 3060") {
        (32768, 32768, 4096, 4096, 32)
    } else if renderer.contains("RX 6600") || renderer.contains("Arc(TM) A770") {
        (16384, 16384, 4096, 1024, 32)
    } else {
        (16384, 16384, 4096, 1024, 16)
    };
    m.insert("MAX_TEXTURE_SIZE".into(), tex.into());
    m.insert("MAX_VIEWPORT_DIMS".into(), serde_json::json!([viewport, viewport]));
    m.insert("MAX_VERTEX_UNIFORM_VECTORS".into(), vert_uniform.into());
    m.insert("MAX_FRAGMENT_UNIFORM_VECTORS".into(), frag_uniform.into());
    m.insert("MAX_COMBINED_TEXTURE_IMAGE_UNITS".into(), tex_units.into());
    m.insert("MAX_TEXTURE_IMAGE_UNITS".into(), tex_units.into());
    m.insert("MAX_VERTEX_TEXTURE_IMAGE_UNITS".into(), tex_units.into());
    m.insert("MAX_RENDERBUFFER_SIZE".into(), tex.into());
    m.insert("MAX_CUBE_MAP_TEXTURE_SIZE".into(), tex.into());
    m.insert("MAX_3D_TEXTURE_SIZE".into(), 2048.into());
    m.insert("MAX_ARRAY_TEXTURE_LAYERS".into(), 2048.into());
    m
}

fn webgpu_for(renderer: &str) -> serde_json::Map<String, Value> {
    let mut m = serde_json::Map::new();
    let vendor = if renderer.contains("NVIDIA") {
        "nvidia"
    } else if renderer.contains("AMD") {
        "amd"
    } else {
        "intel"
    };
    m.insert("vendor".into(), vendor.into());
    m.insert(
        "architecture".into(),
        if vendor == "intel" { "gen-12lp".into() } else { "rdna-2".into() },
    );
    m.insert("device".into(), "".into());
    m.insert(
        "description".into(),
        if vendor == "nvidia" { "NVIDIA GeForce RTX 3060".into() } else if vendor == "amd" { "AMD Radeon RX 6600".into() } else { "Intel(R) Iris(R) Xe Graphics".into() },
    );
    m
}

impl Fingerprint {
    pub fn generate(locale_hint: Option<&str>, seed: u64) -> Fingerprint {
        let loc = match locale_hint.and_then(|l| LOCALES.iter().find(|e| e.0.eq_ignore_ascii_case(l))) {
            Some(entry) => *entry,
            None => LOCALES[pick(seed, 1, LOCALES.len())],
        };
        let gpu = GPUS[pick(seed, 2, GPUS.len())];
        let screen = SCREENS[pick(seed, 3, SCREENS.len())];
        let ai: u32 = [1u32, 2][pick(seed, 14, 2)];
        let ao: u32 = [1u32, 2][pick(seed, 15, 2)];
        let vi: u32 = [0u32, 1][pick(seed, 16, 2)];
        let mut fonts: Vec<String> = WIN_FONTS.iter().map(|f| f.to_string()).collect();
        // Drop a random third so no two profiles expose an identical font set.
        fonts.retain(|_| pick(mix(seed), 11, 3) != 0);
        Fingerprint {
            platform: if pick(seed, 7, 5) == 0 { "MacIntel".into() } else { "Win32".into() },
            canvas: match pick(seed, 8, 10) { 0..=1 => "real".into(), 2 => "block".into(), _ => "noise".into() },
            audio: match pick(seed, 9, 6) { 0 => "real".into(), 1 => "masked".into(), _ => "noise".into() },
            ua_version: String::new(),
            vendor: if pick(seed, 12, 20) == 0 { "".into() } else { "Google Inc.".into() },
            oscpu: String::new(),
            locale: loc.0.to_string(),
            auto_lang: pick(seed, 13, 3) != 0,
            timezone: loc.1.to_string(),
            latitude: loc.2,
            longitude: loc.3,
            screen_w: screen.0,
            screen_h: screen.1,
            dpr: screen.2,
            hardware_concurrency: [4u32, 6, 8, 12][pick(seed, 4, 4)],
            device_memory: [8u32, 16][pick(seed, 5, 2)],
            gpu_vendor: gpu.0.to_string(),
            gpu_renderer: gpu.1.to_string(),
            webgl_params: gl_params_for(gpu.1),
            webgpu: webgpu_for(gpu.1),
            client_rects: if pick(seed, 10, 4) == 0 { "real".into() } else { "noise".into() },
            webgl_metadata: {
                let mut m = serde_json::Map::new();
                m.insert("antialias".into(), true.into());
                m.insert("alpha".into(), true.into());
                m.insert("depth".into(), true.into());
                m.insert("stencil".into(), false.into());
                m.insert("powerPreference".into(), "default".into());
                m
            },
            check_cookies: false,
            google_services: pick(seed, 17, 6) != 0,
            debug_mode: false,
            fonts,
            font_mode: "masked".into(),
            media_devices: serde_json::json!({
                "audioinput": ai,
                "audiooutput": ao,
                "videoinput": vi,
            }),
            dns: String::new(),
            launch_arguments: Vec::new(),
            canvas_seed: mix(seed ^ 0xCA11A5),
            audio_seed: mix(seed ^ 0xA0D10),
            webrtc: ["public", "public", "public", "off", "real"][pick(seed, 6, 5)].to_string(),
            webrtc_ip: String::new(),
            storage: Storage::default(),
            permissions: Permissions::default(),
        }
    }
}

pub fn root() -> PathBuf {
    std::env::var("OWN_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(std::env::var("APPDATA").unwrap_or_else(|_| ".".into())).join("OwnBrowser")
        })
}

pub fn dir_for(id: &str) -> PathBuf {
    root().join("profiles").join(id)
}

pub fn new_profile(name: &str, proxy: &str, locale: Option<&str>, start_url: &str) -> Result<Profile> {
    let settings = crate::settings::load();
    let mut limit = settings.max_profiles;
    if let Some(plan) = crate::users::plan_for(&settings.current_user) {
        if plan.max_profiles > 0 {
            limit = plan.max_profiles;
        }
    }
    if limit > 0 && list()?.len() >= limit as usize {
        anyhow::bail!("profile limit reached ({limit}) for this plan");
    }
    let id = format!(
        "{:08x}{:08x}",
        mix(std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1)),
        name.bytes().fold(0xCBF29CE484222325u64, |a, b| mix(a ^ b as u64))
    );
    let seed = id.bytes().fold(0x51ED270B11u64, |a, b| a.wrapping_mul(1099511628211).wrapping_add(b as u64));
    let profile = Profile {
        id: id.clone(),
        owner: crate::settings::load().current_user,
        notes: String::new(),
        folder: String::new(),
        tags: Vec::new(),
        last_launch: String::new(),
        status: "ready".into(),
        name: name.to_string(),
        created: now(),
        fingerprint: Fingerprint::generate(locale, seed),
        proxy: proxy.to_string(),
        engine_pin: String::new(),
        proxy_mode: d_proxy_mode(),
        proxy_ttl: d_proxy_ttl(),
        proxy_rotated_at: String::new(),
        proxy_day: String::new(),
        proxy_used_today: 0,
        proxy_daily_seconds: 0,
        start_url: start_url.to_string(),
        remote_ws: String::new(),
        os_spec: if platform_is_mac(locale) { "macOS".into() } else { "win11".into() },
        engine: "chrome".into(),
        engine_profile: String::new(),
        headless: false,
        android: false,
        android_serial: String::new(),
        device: "Pixel 7".into(),
        startup_tabs: Vec::new(),
        bookmarks: Vec::new(),
        extensions: Vec::new(),
    };
    // Auto-assign a stored proxy that matches the profile's country.
    let mut proxy = proxy.to_string();
    if proxy.is_empty() {
        if let Some(cc) = crate::proxysource::country_for_locale(&profile.fingerprint.locale) {
            if let Some(best) = crate::proxysource::best_for(cc) {
                proxy = best.url;
            }
        }
    }
    let mut profile = profile;
    profile.proxy = proxy;

    let dir = dir_for(&id);
    fs::create_dir_all(&dir).with_context(|| format!("create {}", dir.display()))?;
    fs::write(dir.join("profile.json"), serde_json::to_vec_pretty(&profile)?)?;
    fs::write(dir.join("launch.json"), serde_json::to_vec_pretty(&Value::Object(Default::default()))?)?;
    Ok(profile)
}

pub fn save(p: &Profile) -> Result<()> {
    let dir = dir_for(&p.id);
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("profile.json"), serde_json::to_vec_pretty(p)?)?;
    Ok(())
}

pub fn list() -> Result<Vec<Profile>> {
    let mut out = Vec::new();
    let dir = root().join("profiles");
    if !dir.exists() {
        return Ok(out);
    }
    for entry in fs::read_dir(dir)? {
        let path = entry?.path().join("profile.json");
        if let Ok(txt) = fs::read_to_string(path) {
            if let Ok(p) = serde_json::from_str::<Profile>(&txt) {
                out.push(p);
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

pub fn folders() -> Result<Vec<String>> {
    let mut f: Vec<String> = list()?.into_iter().map(|p| p.folder).filter(|f| !f.is_empty()).collect();
    f.sort();
    f.dedup();
    Ok(f)
}

pub fn tags() -> Result<Vec<String>> {
    let mut t: Vec<String> = list()?.into_iter().flat_map(|p| p.tags).collect();
    t.sort();
    t.dedup();
    Ok(t)
}

pub fn load(id_or_name: &str) -> Result<Profile> {
    if id_or_name.len() >= 16 && id_or_name.chars().all(|c| c.is_ascii_hexdigit()) {
        let txt = fs::read_to_string(dir_for(id_or_name).join("profile.json"))?;
        return Ok(serde_json::from_str(&txt)?);
    }
    let mut hits: Vec<Profile> = list()?
        .into_iter()
        .filter(|p| p.name.to_lowercase().contains(&id_or_name.to_lowercase()))
        .collect();
    match hits.len() {
        1 => Ok(hits.remove(0)),
        0 => anyhow::bail!("no profile matching {id_or_name:?}"),
        _ => anyhow::bail!("{id_or_name:?} is ambiguous: {:?}", hits.iter().map(|h| &h.name).collect::<Vec<_>>()),
    }
}

/// Repair a profile whose browser data was deleted or corrupted (GoLogin "restore").
pub fn repair(id: &str) -> Result<()> {
    let dir = dir_for(id);
    fs::create_dir_all(&dir)?;
    fs::remove_dir_all(dir.join("userdata")).ok();
    fs::remove_file(dir.join("pid")).ok();
    fs::remove_file(dir.join("port")).ok();
    if let Ok(mut p) = load(id) {
        p.status = "ready".into();
        save(&p)?;
    }
    Ok(())
}

/// Locale/timezone entry for a country code, used by `auto_lang`.
pub fn locale_for_country(cc: &str) -> Option<(String, String, f64, f64)> {
    let index = match cc.to_uppercase().as_str() {
        "DE" => "de-DE", "US" => "en-US", "GB" => "en-GB", "TR" => "tr-TR", "FR" => "fr-FR",
        "NL" => "nl-NL", "ES" => "es-ES", "PL" => "pl-PL", "IT" => "it-IT", "BR" => "pt-BR",
        "ID" => "id-ID", "JP" => "ja-JP", _ => return None,
    };
    LOCALES
        .iter()
        .find(|e| e.0 == index)
        .map(|e| (e.0.to_string(), e.1.to_string(), e.2, e.3))
}

pub fn now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

/// Clone a profile with a fresh id (GoLogin "duplicate").
pub fn duplicate(id: &str) -> Result<Profile> {
    let src = load(id)?;
    let fresh = new_profile(&format!("{} copy", src.name), &src.proxy, Some(&src.fingerprint.locale), &src.start_url)?;
    let keep_id = fresh.id.clone();
    let mut p = src;
    p.id = keep_id;
    p.created = now();
    p.status = "ready".into();
    save(&p)?;
    Ok(p)
}

/// Everything needed to move a profile to another machine, minus browser data.
pub fn export_json(id: &str) -> Result<String> {
    Ok(serde_json::to_string_pretty(&load(id)?)?)
}

pub fn import_json(text: &str) -> Result<Profile> {
    let src: Profile = serde_json::from_str(text)?;
    let fresh = new_profile(&src.name, &src.proxy, Some(&src.fingerprint.locale), &src.start_url)?;
    let keep_id = fresh.id.clone();
    let mut p = src;
    p.id = keep_id;
    p.created = now();
    p.status = "ready".into();
    save(&p)?;
    Ok(p)
}
fn platform_is_mac(_locale: Option<&str>) -> bool { false }

/// Global extension library, shared between profiles.
pub fn library_dir() -> PathBuf {
    root().join("extensions")
}

pub fn library_list() -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(library_dir())
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.path().is_dir())
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

/// Resolve an extension reference to a loadable directory: profile first, library second.
pub fn extension_path(id: &str, name: &str) -> Option<PathBuf> {
    let local = dir_for(id).join("extensions").join(name);
    if local.exists() {
        return Some(local);
    }
    let lib = library_dir().join(name);
    if lib.exists() {
        return Some(lib);
    }
    None
}

pub fn workspace() -> (String, Vec<String>) {
    let path = root().join("workspace.json");
    let v: Value = fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    let name = v.get("name").and_then(|n| n.as_str()).unwrap_or("local workspace").to_string();
    let members = v
        .get("members")
        .and_then(|m| m.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default();
    (name, members)
}

pub fn save_workspace(name: &str, members: &[String]) -> Result<()> {
    fs::create_dir_all(root())?;
    let doc = serde_json::json!({ "name": name, "members": members });
    fs::write(root().join("workspace.json"), serde_json::to_vec_pretty(&doc)?)?;
    Ok(())
}

/// Portable share link (own://<base64 json>), the local stand-in for GoLogin share links.
pub fn share_link(id: &str) -> Result<String> {
    use base64::Engine;
    let json = export_json(id)?;
    Ok(format!("own://{}", base64::engine::general_purpose::STANDARD.encode(json)))
}

pub fn from_share_link(link: &str) -> Result<Profile> {
    use base64::Engine;
    let raw = link.trim().strip_prefix("own://").unwrap_or(link.trim());
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(raw)
        .context("share link is not base64")?;
    import_json(&String::from_utf8(bytes)?)
}

/// Storage maintenance around a session.
pub fn before_launch(p: &Profile) -> Result<()> {
    let default = dir_for(&p.id).join("userdata").join("Default");
    if !p.fingerprint.storage.local_storage {
        fs::remove_dir_all(default.join("Local Storage")).ok();
    }
    if !p.fingerprint.storage.indexed_db {
        fs::remove_dir_all(default.join("IndexedDB")).ok();
    }
    if !p.fingerprint.storage.bookmarks {
        fs::remove_file(default.join("Bookmarks")).ok();
    }
    Ok(())
}

pub fn after_stop(p: &Profile) {
    let default = dir_for(&p.id).join("userdata").join("Default");
    if !p.fingerprint.storage.history {
        fs::remove_file(default.join("History")).ok();
        fs::remove_file(default.join("History-journal")).ok();
    }
    if !p.fingerprint.storage.passwords {
        fs::remove_file(default.join("Login Data")).ok();
    }
}

