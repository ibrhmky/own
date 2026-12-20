use serde_json::{json, Value};

use crate::profile::{Fingerprint, Profile};

/// GL parameter name -> enum, for the states we spoof.
const GL_PARAMS: &[(&str, u32)] = &[
    ("MAX_TEXTURE_SIZE", 0x0D33),
    ("MAX_VIEWPORT_DIMS", 0x0D3A),
    ("MAX_VERTEX_UNIFORM_VECTORS", 0x8B4A),
    ("MAX_FRAGMENT_UNIFORM_VECTORS", 0x8B49),
    ("MAX_COMBINED_TEXTURE_IMAGE_UNITS", 0x8B4D),
    ("MAX_TEXTURE_IMAGE_UNITS", 0x8872),
    ("MAX_VERTEX_TEXTURE_IMAGE_UNITS", 0x8B4C),
    ("MAX_RENDERBUFFER_SIZE", 0x84E8),
    ("MAX_CUBE_MAP_TEXTURE_SIZE", 0x851C),
    ("MAX_3D_TEXTURE_SIZE", 0x8073),
    ("MAX_ARRAY_TEXTURE_LAYERS", 0x88FF),
];

/// Minimal, stealthy preload used with Orbita: the engine patches canvas,
/// audio, fonts, WebRTC and navigator natively, so only WebGL identity (and
/// requested GL limits) needs help. Function.prototype.toString is patched so
/// the two wrappers still look native to bot checks.
pub fn gl_script(fp: &Fingerprint) -> String {
    let mut gl_map = serde_json::Map::new();
    for (name, enum_id) in GL_PARAMS {
        if let Some(v) = fp.webgl_params.get(*name) {
            gl_map.insert(enum_id.to_string(), v.clone());
        }
    }
    let params = serde_json::to_string(&Value::Object(gl_map)).unwrap_or_else(|_| "{}".into());
    let vendor = serde_json::to_string(&fp.gpu_vendor).unwrap_or_else(|_| "\"\"".into());
    let renderer = serde_json::to_string(&fp.gpu_renderer).unwrap_or_else(|_| "\"\"".into());
    format!(
        r#"(() => {{
  const P = {params};
  const GP = Object.create(null);
  GP[37445] = {vendor};
  GP[37446] = {renderer};
  const mark = new WeakMap();
  const origToString = Function.prototype.toString;
  const ts = function toString() {{
    if (mark.has(this)) return mark.get(this);
    return origToString.call(this);
  }};
  mark.set(ts, 'function toString() {{ [native code] }}');
  Function.prototype.toString = ts;
  const patch = (C) => {{
    if (!C) return;
    const gp = C.prototype.getParameter;
    function getParameter(p) {{
      if (p in GP) return GP[p];
      if (Object.prototype.hasOwnProperty.call(P, p)) {{
        const v = P[p];
        return Array.isArray(v) ? new Int32Array(v) : v;
      }}
      return gp.call(this, p);
    }}
    mark.set(getParameter, 'function getParameter() {{ [native code] }}');
    C.prototype.getParameter = getParameter;
  }};
  patch(window.WebGLRenderingContext);
  patch(window.WebGL2RenderingContext);
}})();
"#
    )
}

/// Write the per-profile MAIN-world content-script extension used by Orbita.
/// It keeps the WebGL identity patch alive across navigations and new tabs
/// without holding a devtools connection (which Cloudflare Turnstile detects).
pub fn write_gl_extension(p: &Profile) -> std::io::Result<std::path::PathBuf> {
    let dir = crate::profile::dir_for(&p.id).join("own-preload");
    std::fs::create_dir_all(&dir)?;
    let manifest = json!({
        "manifest_version": 3,
        "name": "own preload",
        "version": "1.0.0",
        "content_scripts": [{
            "matches": ["<all_urls>"],
            "js": ["preload.js"],
            "run_at": "document_start",
            "world": "MAIN",
            "all_frames": true,
            "match_about_blank": true
        }]
    });
    std::fs::write(dir.join("manifest.json"), serde_json::to_vec_pretty(&manifest).unwrap_or_default())?;
    std::fs::write(dir.join("preload.js"), gl_script(&p.fingerprint))?;
    Ok(dir)
}

/// Preload script installed with Page.addScriptToEvaluateOnNewDocument.
/// Everything here runs before any page script, in every document.
pub fn script(fp: &Fingerprint, platform: &str, public_ip: Option<&str>) -> String {
    let mut gl_map = serde_json::Map::new();
    for (name, enum_id) in GL_PARAMS {
        if let Some(v) = fp.webgl_params.get(*name) {
            gl_map.insert(enum_id.to_string(), v.clone());
        }
    }

    let cfg = json!({
        "platform": platform,
        "vendor": fp.vendor,
        "oscpu": fp.oscpu,
        "hardwareConcurrency": fp.hardware_concurrency,
        "deviceMemory": fp.device_memory,
        "languages": language_list(&fp.locale),
        "screenW": fp.screen_w,
        "screenH": fp.screen_h,
        "availH": fp.screen_h - 40,
        "dpr": fp.dpr,
        "gpuVendor": fp.gpu_vendor,
        "gpuRenderer": fp.gpu_renderer,
        "glParams": gl_map,
        "glMeta": fp.webgl_metadata,
        "webgpu": fp.webgpu,
        "canvasSeed": fp.canvas_seed,
        "canvasMode": fp.canvas,
        "audioSeed": fp.audio_seed,
        "audioMode": fp.audio,
        "webrtcIp": if fp.webrtc == "custom" { fp.webrtc_ip.clone() } else if fp.webrtc == "public" { public_ip.unwrap_or("").to_string() } else { String::new() },
        "webrtc": fp.webrtc,
        "lat": fp.latitude,
        "lon": fp.longitude,
        "fontMode": fp.font_mode,
        "fonts": if fp.fonts.is_empty() { crate::profile::default_windows_fonts() } else { fp.fonts.clone() },
        "clientRects": fp.client_rects,
        "media": fp.media_devices,
        "perm": json!({
            "geolocation": fp.permissions.geolocation,
            "notifications": fp.permissions.notifications,
            "clipboard": fp.permissions.clipboard,
            "media": fp.permissions.media,
            "midi": fp.permissions.midi,
        }),
        "seed": fp.canvas_seed,
        "sites": crate::sites::load().0,
    });

    format!(
        r#"(() => {{
  if (window.__ownInstalled) return;
  window.__ownInstalled = true;
  const FP = {cfg};
  const SITE = FP.sites[(location.hostname || '').toLowerCase()] || null;
  const CM = (SITE && SITE.canvas) ? SITE.canvas : FP.canvasMode;
  const CR = (SITE && SITE.client_rects) ? SITE.client_rects : FP.clientRects;
  const WR = (SITE && SITE.webrtc) ? SITE.webrtc : FP.webrtc;
  const FM = (SITE && SITE.fonts_real) ? 'real' : FP.fontMode;
  const def = (o, p, v) => Object.defineProperty(o, p, {{ get: () => v, configurable: true }});
  const rand = (i) => {{ let h = (FP.seed ^ Math.imul(i, 2654435761)) >>> 0; h = Math.imul(h ^ (h >>> 15), 2246822519) >>> 0; return ((h ^ (h >>> 13)) >>> 0) / 4294967295; }};

  def(Navigator.prototype, 'platform', FP.platform);
  def(Navigator.prototype, 'vendor', FP.vendor);
  if (FP.oscpu) def(Navigator.prototype, 'oscpu', FP.oscpu);
  def(Navigator.prototype, 'hardwareConcurrency', FP.hardwareConcurrency);
  def(Navigator.prototype, 'deviceMemory', FP.deviceMemory);
  def(Navigator.prototype, 'language', FP.languages[0]);
  def(Navigator.prototype, 'languages', Object.freeze(FP.languages.slice()));
  def(Navigator.prototype, 'webdriver', false);
  def(Navigator.prototype, 'maxTouchPoints', /armv81|Linux/.test(FP.platform) ? 5 : 0);

  // plugins + mimeTypes: same shape stock Chrome exposes
  const mkPlugin = (name, file, mimes) => {{
    const p = {{ name, filename: file, description: 'Portable Document Format', length: mimes.length }};
    mimes.forEach((m, i) => {{ p[i] = m; }});
    return p;
  }};
  const pdf = [
    ['PDF Viewer', 'internal-pdf-viewer'],
    ['Chrome PDF Viewer', 'internal-pdf-viewer'],
    ['Chromium PDF Viewer', 'internal-pdf-viewer'],
    ['Microsoft Edge PDF Viewer', 'internal-pdf-viewer'],
    ['WebKit built-in PDF', 'internal-pdf-viewer'],
  ];
  const mimes = [
    {{ type: 'application/pdf', suffixes: 'pdf', description: 'Portable Document Format' }},
    {{ type: 'text/pdf', suffixes: 'pdf', description: 'Portable Document Format' }},
  ];
  const plugins = pdf.map(([n, f], i) => mkPlugin(n, f, i === 0 ? mimes : []));
  plugins.item = (i) => plugins[i] || null;
  plugins.namedItem = (n) => plugins.find((p) => p.name === n) || null;
  plugins.refresh = () => undefined;
  Object.defineProperty(plugins, Symbol.toStringTag, {{ value: 'PluginArray' }});
  def(Navigator.prototype, 'plugins', plugins);
  mimes.item = (i) => mimes[i] || null;
  mimes.namedItem = (t) => mimes.find((m) => m.type === t) || null;
  Object.defineProperty(mimes, Symbol.toStringTag, {{ value: 'MimeTypeArray' }});
  def(Navigator.prototype, 'mimeTypes', mimes);

  // screen geometry
  for (const [p, v] of Object.entries({{ width: FP.screenW, height: FP.screenH, availWidth: FP.screenW, availHeight: FP.availH, colorDepth: 24, pixelDepth: 24 }})) def(Screen.prototype, p, v);
  def(window, 'devicePixelRatio', FP.dpr);
  def(window, 'outerWidth', FP.screenW);
  def(window, 'outerHeight', FP.screenH);

  // connection shape
  const conn = {{ effectiveType: '4g', rtt: 100 + Math.round(rand(1) * 60), downlink: 8 + rand(2) * 4, saveData: false, onchange: null, addEventListener: () => {{}}, removeEventListener: () => {{}} }};
  def(Navigator.prototype, 'connection', conn);

  // text metrics move a little so absent fonts do not measure like the fallback
  if (FM !== 'real') {{
    const mt = CanvasRenderingContext2D.prototype.measureText;
    CanvasRenderingContext2D.prototype.measureText = function (text) {{
      const r = mt.call(this, text);
      const key = String(this.font || '') + '|' + String(text);
      let h = 2166136261;
      for (let i = 0; i < key.length; i++) {{ h = Math.imul(h ^ key.charCodeAt(i), 16777619); }}
      const k = 1 + (((h >>> 0) % 200) - 100) / 20000;
      const w = r.width * k;
      try {{ Object.defineProperty(r, 'width', {{ get: () => w, configurable: true }}); }} catch (e) {{}}
      return r;
    }};
  }}

  // fonts: restrict what the set claims to expose
  if (FM !== 'real' && window.FontFaceSet) {{
    const allowed = new Set(FP.fonts.map((f) => f.toLowerCase()));
    const family = (spec) => String(spec || '').replace(/^[\d.]+(px|em|rem)?\s+/, '').replace(/["']/g, '').split(',')[0].trim().toLowerCase();
    const check = function (font, text) {{ return allowed.has(family(font)); }};
    if (FontFaceSet.prototype.check) FontFaceSet.prototype.check = check;
    if (document.fonts && document.fonts !== FontFaceSet.prototype) {{
      try {{ Object.defineProperty(document.fonts, 'check', {{ value: check, configurable: true }}); }} catch (e) {{}}
    }}
  }}

  // fonts: expose only the profile's families through FontFaceSet
  if (FP.fontMode !== 'real' && window.FontFaceSet) {{
    const proto = FontFaceSet.prototype;
    const origIter = proto[Symbol.iterator];
    const allowed = new Set((FP.fonts || []).map((f) => String(f).toLowerCase()));
    const faceName = (f) => String((f && f.family) || '').replace(/["']/g, '').split(',')[0].trim().toLowerCase();
    const each = function* (self) {{
      for (const f of origIter.call(self)) if (allowed.has(faceName(f))) yield f;
    }};
    try {{
      Object.defineProperty(proto, 'size', {{
        get() {{ let n = 0; for (const _ of each(this)) n++; return n; }},
        configurable: true
      }});
      proto.forEach = function (cb, thisArg) {{ for (const f of each(this)) cb.call(thisArg, f, f, this); }};
      proto.has = function (f) {{ return allowed.has(faceName(f)); }};
      proto.values = function () {{ return each(this); }};
      proto.keys = function () {{ return each(this); }};
      proto.entries = function* () {{ for (const f of each(this)) yield [f, f]; }};
      proto[Symbol.iterator] = function () {{ return each(this); }};
    }} catch (e) {{}}
  }}

  // client rects: sub-pixel jitter so element boxes are per-profile
  if (CR !== 'real') {{
    const jitter = (v, i) => v + (rand(i) - 0.5) * 0.012;
    const gbcr = Element.prototype.getBoundingClientRect;
    Element.prototype.getBoundingClientRect = function () {{
      const r = gbcr.call(this);
      return new DOMRect(jitter(r.x, 11), jitter(r.y, 12), r.width, jitter(r.height, 13));
    }};
  }}

  // WebGL identity + parameter table
  const glPatch = (C) => {{
    if (!C) return;
    const gp = C.prototype.getParameter;
    C.prototype.getParameter = function (p) {{
      if (p === 37445) return FP.gpuVendor;
      if (p === 37446) return FP.gpuRenderer;
      const v = FP.glParams[p];
      if (v !== undefined) return Array.isArray(v) ? new Int32Array(v) : v;
      return gp.call(this, p);
    }};
  }};
  glPatch(window.WebGLRenderingContext);
  glPatch(window.WebGL2RenderingContext);
  const ge = HTMLCanvasElement.prototype.getContext;
  HTMLCanvasElement.prototype.getContext = function (t, ...a) {{
    if (/webgl/.test(t) && FP.glMeta) {{
      const want = {{
        alpha: FP.glMeta.alpha !== false,
        depth: FP.glMeta.depth !== false,
        stencil: FP.glMeta.stencil !== false,
        antialias: FP.glMeta.antialias !== false,
        premultipliedAlpha: true,
        preserveDrawingBuffer: FP.glMeta.preserveDrawingBuffer === true,
        powerPreference: FP.glMeta.powerPreference || 'default',
        failIfMajorPerformanceCaveat: false
      }};
      a = [Object.assign({{}}, a[0] || {{}}, want)];
    }}
    const c = ge.call(this, t, ...a);
    if (c && /webgl/.test(t) && c.getParameter && !c.__ownGl) {{
      c.__ownGl = 1;
      const gp = c.getParameter.bind(c);
      c.getParameter = (p) => {{
        if (p === 37445) return FP.gpuVendor;
        if (p === 37446) return FP.gpuRenderer;
        const v = FP.glParams[p];
        if (v !== undefined) return Array.isArray(v) ? new Int32Array(v) : v;
        return gp(p);
      }};
    }}
    return c;
  }};

  // WebGPU adapter
  if (navigator.gpu && navigator.gpu.requestAdapter) {{
    const ra = navigator.gpu.requestAdapter.bind(navigator.gpu);
    navigator.gpu.requestAdapter = async (opts) => {{
      const a = await ra(opts);
      if (!a) return a;
      const info = {{ vendor: FP.webgpu.vendor || '', architecture: FP.webgpu.architecture || '', device: FP.webgpu.device || '', description: FP.webgpu.description || '' }};
      try {{ Object.defineProperty(a, 'info', {{ get: () => info, configurable: true }}); }} catch (e) {{}}
      return a;
    }};
  }}

  // deterministic canvas noise
  const nz = (x, y) => {{
    let h = (FP.canvasSeed ^ Math.imul(x, 374761393) ^ Math.imul(y, 668265263)) >>> 0;
    h = Math.imul(h ^ (h >>> 13), 1274126177) >>> 0;
    return ((h ^ (h >>> 16)) & 3) - 1;
  }};
  const noisy = CM === 'noise' || CM === 'masked';
  if (noisy) {{
    const gid = CanvasRenderingContext2D.prototype.getImageData;
    CanvasRenderingContext2D.prototype.getImageData = function (x, y, w, h, ...r) {{
      const img = gid.call(this, x, y, w, h, ...r);
      const d = img.data;
      for (let i = 0; i < d.length; i += 4) {{
        if (d[i + 3] === 0) continue;
        const px = (i / 4) % w, py = ((i / 4) / w) | 0;
        const n = nz(px, py);
        d[i] = Math.max(0, Math.min(255, d[i] + n));
        d[i + 1] = Math.max(0, Math.min(255, d[i + 1] + n));
        d[i + 2] = Math.max(0, Math.min(255, d[i + 2] + n));
      }}
      return img;
    }};
  }}
  const tdu = HTMLCanvasElement.prototype.toDataURL;
  if (CM === 'block') {{
    HTMLCanvasElement.prototype.toDataURL = function () {{
      const c = document.createElement('canvas');
      c.width = 300; c.height = 150;
      const x = c.getContext('2d');
      x.fillStyle = '#fff'; x.fillRect(0, 0, 300, 150);
      return tdu.call(c);
    }};
  }} else if (noisy) HTMLCanvasElement.prototype.toDataURL = function (...a) {{
    try {{
      const c = document.createElement('canvas');
      c.width = this.width; c.height = this.height;
      const x = c.getContext('2d');
      x.drawImage(this, 0, 0);
      x.putImageData(x.getImageData(0, 0, c.width, c.height), 0, 0);
      return tdu.apply(c, a);
    }} catch (e) {{ return tdu.apply(this, a); }}
  }};

  // deterministic audio noise
  if (window.OfflineAudioContext && FP.audioMode !== 'real') {{
    const sr = OfflineAudioContext.prototype.startRendering;
    OfflineAudioContext.prototype.startRendering = function () {{
      return sr.call(this).then((buf) => {{
        let h = FP.audioSeed >>> 0;
        const gain = FP.audioMode === 'masked' ? 1.0008 : 1;
        for (let ch = 0; ch < buf.numberOfChannels; ch++) {{
          const d = buf.getChannelData(ch);
          for (let i = 0; i < d.length; i += 7) {{
            h = (Math.imul(h ^ i, 2654435761) >>> 0);
            d[i] = d[i] * gain + ((h & 1) ? 1 : -1) * 1e-7;
          }}
        }}
        return buf;
      }});
    }};
  }}

  // media devices: stable synthetic ids
  if (navigator.mediaDevices && navigator.mediaDevices.enumerateDevices) {{
    const mk = (kind, n) => Array.from({{ length: n }}, (_, i) => ({{
      deviceId: 'own-' + kind + '-' + Math.round(rand(kind.length * 10 + i) * 1e9).toString(16),
      groupId: 'own-g-' + Math.round(rand(i) * 1e9).toString(16),
      kind, label: 'Default - ' + (kind === 'videoinput' ? 'Camera' : kind === 'audioinput' ? 'Microphone' : 'Speakers')
    }}));
    navigator.mediaDevices.enumerateDevices = async () => [
      ...mk('audioinput', FP.media.audioinput || 0),
      ...mk('audiooutput', FP.media.audiooutput || 0),
      ...mk('videoinput', FP.media.videoinput || 0),
    ];
  }}

  // permission states
  const q = navigator.permissions && navigator.permissions.query;
  if (q) {{
    navigator.permissions.query = function (d) {{
      const name = d && d.name;
      const map = {{ geolocation: FP.perm.geolocation, notifications: FP.perm.notifications, 'clipboard-read': FP.perm.clipboard, 'clipboard-write': FP.perm.clipboard, camera: FP.perm.media, microphone: FP.perm.media, midi: FP.perm.midi }};
      const state = map[name] === undefined ? 'prompt' : map[name] ? 'granted' : 'denied';
      return Promise.resolve({{ state, name, onchange: null, addEventListener: () => {{}} }});
    }};
  }}
  if (window.Notification) {{
    try {{ Object.defineProperty(Notification, 'permission', {{ get: () => FP.perm.notifications ? 'granted' : 'denied', configurable: true }}); }} catch (e) {{}}
  }}

  // geolocation from the profile, never the host
  if (navigator.geolocation) {{
    const pos = {{ coords: {{ latitude: FP.lat, longitude: FP.lon, accuracy: 40, altitude: null, altitudeAccuracy: null, heading: null, speed: null }}, timestamp: Date.now() }};
    navigator.geolocation.getCurrentPosition = (ok) => setTimeout(() => ok(pos), 40);
    navigator.geolocation.watchPosition = (ok) => {{ setTimeout(() => ok(pos), 40); return 1; }};
    navigator.geolocation.clearWatch = () => undefined;
  }}

  // WebRTC
  if (WR === 'off') {{
    window.RTCPeerConnection = function () {{
      const pc = new (window.__RTC || RTCPeerConnection)();
      setTimeout(() => pc.getStats && pc.getStats().then(() => {{}}), 0);
      return pc;
    }};
  }} else {{
    if (window.RTCPeerConnection) {{
      const RTC = window.RTCPeerConnection;
      const Wrapped = function (cfg, ...a) {{
        cfg = cfg || {{}};
        if (!cfg.iceServers || !cfg.iceServers.length) cfg.iceServers = [{{ urls: 'stun:stun.l.google.com:19302' }}];
        return new RTC(cfg, ...a);
      }};
      Wrapped.prototype = RTC.prototype;
      window.__RTC = RTC;
      window.RTCPeerConnection = Wrapped;
    }}
    if (FP.webrtcIp) {{
      const d = Object.getOwnPropertyDescriptor(RTCIceCandidate.prototype, 'candidate');
      if (d && d.get) Object.defineProperty(RTCIceCandidate.prototype, 'candidate', {{
        get() {{ return d.get.call(this).replace(/(\d{{1,3}}\.){{3}}\d{{1,3}}/, FP.webrtcIp); }}, configurable: true
      }});
      const sl = RTCPeerConnection.prototype.setLocalDescription;
      RTCPeerConnection.prototype.setLocalDescription = function (desc) {{
        if (desc && typeof desc.sdp === 'string') {{
          const copy = new RTCSessionDescription({{ type: desc.type, sdp: desc.sdp.replace(/(\d{{1,3}}\.){{3}}\d{{1,3}}/g, FP.webrtcIp) }});
          return sl.call(this, copy);
        }}
        return sl.call(this, desc);
      }};
    }}
  }}
}})();"#
    )
}

fn language_list(locale: &str) -> Vec<String> {
    let base = locale.split('-').next().unwrap_or("en").to_string();
    match locale {
        "en-US" => vec!["en-US".into(), "en".into()],
        "en-GB" => vec!["en-GB".into(), "en".into()],
        _ => vec![locale.to_string(), base, "en-US".into(), "en".into()],
    }
}

/// Metadata for Emulation.setUserAgentOverride so client hints stay coherent.
pub fn ua_metadata(major: &str, platform: &str) -> serde_json::Value {
    let win = platform == "Win32";
    let pv = if win { "15.0.0" } else { "10.15.7" };
    let arch = if win { "x86" } else { "arm" };
    let brands = json!([
        { "brand": "Chromium", "version": major },
        { "brand": "Not.A/Brand", "version": "24" },
        { "brand": "Google Chrome", "version": major }
    ]);
    json!({
        "brands": brands,
        "fullVersionList": brands,
        "fullVersion": format!("{major}.0.0.0"),
        "platform": if win { "Windows" } else { "macOS" },
        "platformVersion": pv,
        "architecture": arch,
        "bitness": "64",
        "model": "",
        "mobile": false,
        "wow64": false
    })
}
