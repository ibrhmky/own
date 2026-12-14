use serde_json::json;

use crate::cdp::Cdp;

/// The page-side checks used by the built-in fingerprint test.
const CHECKS: &str = r#"(async () => {
  const h = (s) => { let x = 2166136261; for (let i = 0; i < s.length; i++) { x ^= s.charCodeAt(i); x = Math.imul(x, 16777619); } return (x >>> 0).toString(16); };
  const out = {};
  out.ua = navigator.userAgent;
  out.platform = navigator.platform;
  out.cores = navigator.hardwareConcurrency;
  out.memory = navigator.deviceMemory;
  out.touch = navigator.maxTouchPoints;
  out.langs = (navigator.languages || []).join(',');
  out.tz = Intl.DateTimeFormat().resolvedOptions().timeZone;
  out.screen = [screen.width, screen.height, devicePixelRatio].join('x');
  try {
    const c = document.createElement('canvas'); c.width = 220; c.height = 40;
    const x = c.getContext('2d');
    x.textBaseline = 'top'; x.font = '14px Arial'; x.fillStyle = '#f60'; x.fillRect(100, 1, 62, 20);
    x.fillStyle = '#069'; x.fillText('Cwm fjordbank glyphs vext quiz', 2, 15);
    out.canvas = h(c.toDataURL());
  } catch (e) { out.canvas = 'err'; }
  try {
    const c = document.createElement('canvas');
    const g = c.getContext('webgl2') || c.getContext('webgl');
    const d = g.getExtension('WEBGL_debug_renderer_info');
    out.glVendor = d ? g.getParameter(d.UNMASKED_VENDOR_WEBGL) : g.getParameter(g.VENDOR);
    out.glRenderer = d ? g.getParameter(d.UNMASKED_RENDERER_WEBGL) : g.getParameter(g.RENDERER);
    out.glMaxTex = g.getParameter(g.MAX_TEXTURE_SIZE);
    out.glAttrs = JSON.stringify(g.getContextAttributes());
  } catch (e) { out.glVendor = 'err'; }
  out.fontArial = document.fonts ? document.fonts.check('12px Arial') : null;
  out.fontBogus = document.fonts ? document.fonts.check('12px NoSuchFontXyz') : null;
  try {
    const d = document.createElement('div'); d.style.cssText = 'width:100px;height:20px'; document.body.append(d);
    const r = d.getBoundingClientRect(); d.remove();
    out.rect = [r.x.toFixed(4), r.height.toFixed(4)].join(',');
  } catch (e) { out.rect = 'err'; }
  try {
    const m = await navigator.mediaDevices.enumerateDevices();
    out.media = m.map((d) => d.kind).join(',');
  } catch (e) { out.media = 'err'; }
  out.webrtc = await new Promise((res) => {
    try {
      const pc = new RTCPeerConnection({ iceServers: [{ urls: 'stun:stun.l.google.com:19302' }] });
      let fb = 'none';
      pc.createDataChannel('x');
      pc.onicecandidate = (e) => {
        if (!e.candidate) return res(fb);
        const c = e.candidate.candidate;
        const ip = (c.match(/(\d{1,3}\.){3}\d{1,3}/) || [])[0];
        if (ip) return res(ip);
        const md = (c.match(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/i) || [])[0];
        if (md) fb = 'mdns';
      };
      pc.createOffer().then((o) => pc.setLocalDescription(o)).catch(() => res('err'));
      setTimeout(() => res(fb), 3000);
    } catch (e) { res('err'); }
  });
  try {
    out.geo = await new Promise((res) => navigator.geolocation.getCurrentPosition(
      (p) => res(p.coords.latitude.toFixed(3) + ',' + p.coords.longitude.toFixed(3)),
      (e) => res('err' + e.code), { timeout: 3000 }));
  } catch (e) { out.geo = 'err'; }
  out.gpu = navigator.gpu ? 'present' : 'absent';
  out.webdriver = navigator.webdriver;
  return out;
})()"#;

/// Run the checks inside a running profile and return what the page sees.
pub async fn selftest(port: u16) -> anyhow::Result<serde_json::Value> {
    let ver: serde_json::Value = reqwest::get(format!("http://127.0.0.1:{port}/json/version")).await?.json().await?;
    let ws = ver
        .get("webSocketDebuggerUrl")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow::anyhow!("no browser websocket"))?
        .to_string();
    let mut cdp = Cdp::attach_page(&ws, Default::default()).await?;
    let page = cdp.eval(CHECKS).await?;
    Ok(json!({ "page": page }))
}

/// HTML for `/test/{id}` — the same checks, runnable in the user's own browser.
pub fn test_html(id: &str) -> String {
    format!(
        r#"<!doctype html><meta charset="utf-8"><title>own · test {id}</title>
<style>body{{background:#0b0d10;color:#e6edf3;font:13px ui-monospace,Consolas,monospace;padding:18px}}
h1{{font:600 15px system-ui;color:#46be82}}td{{padding:3px 10px;border-bottom:1px solid #232a33}}
.ok{{color:#46be82}}.warn{{color:#c9803a}}</style>
<h1>fingerprint self-test · {id}</h1>
<p>Open this page inside the profile's own browser (start URL), or call
<code>/api/profiles/{id}/selftest</code>.</p>
<table id="t"></table>
<script>
(async () => {{
  const res = await fetch('/api/profiles/{id}/selftest', {{ method: 'POST' }}).then(r => r.json()).catch(e => ({{ error: String(e) }}));
  const rows = res.page || res;
  const t = document.getElementById('t');
  for (const [k, v] of Object.entries(rows)) {{
    const tr = document.createElement('tr');
    tr.innerHTML = '<td>' + k + '</td><td>' + String(v) + '</td>';
    t.append(tr);
  }}
}})();
</script>"#
    )
}
