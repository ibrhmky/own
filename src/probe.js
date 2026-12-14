(async () => {
  const out = {};
  const n = navigator;
  const hash = s => { let h = 2166136261; for (let i = 0; i < s.length; i++) { h ^= s.charCodeAt(i); h = Math.imul(h, 16777619); } return (h >>> 0).toString(16); };

  out.ua = n.userAgent;
  out.platform = n.platform;
  out.hardwareConcurrency = n.hardwareConcurrency;
  out.deviceMemory = n.deviceMemory;
  out.languages = (n.languages || []).join(',');
  out.language = n.language;
  out.webdriver = n.webdriver;
  out.plugins = Array.from(n.plugins || []).map(p => p.name).join('|');
  out.mimeTypes = (n.mimeTypes || []).length;
  out.screen = [screen.width, screen.height, screen.availWidth, screen.availHeight, screen.colorDepth].join('x');
  out.dpr = window.devicePixelRatio;
  out.outer = [outerWidth, outerHeight].join('x');
  out.tz = Intl.DateTimeFormat().resolvedOptions().timeZone;
  out.offset = new Date().getTimezoneOffset();
  out.secure = window.isSecureContext;
  out.mediaDevices = 'mediaDevices' in navigator;
  out.net = navigator.connection ? [navigator.connection.effectiveType, navigator.connection.rtt, navigator.connection.downlink].join('/') : 'none';
  out.uaData = n.userAgentData ? JSON.stringify(n.userAgentData.brands) + ' ' + n.userAgentData.platform : 'none';
  out.webglPresent = typeof WebGLRenderingContext !== 'undefined';

  try {
    const c = document.createElement('canvas');
    const gl = c.getContext('webgl2') || c.getContext('webgl');
    const dbg = gl && gl.getExtension('WEBGL_debug_renderer_info');
    out.glVendor = dbg ? gl.getParameter(dbg.UNMASKED_VENDOR_WEBGL) : 'no-gl';
    out.glRenderer = dbg ? gl.getParameter(dbg.UNMASKED_RENDERER_WEBGL) : 'no-gl';
  } catch (e) { out.glVendor = 'err ' + e.message; }

  try {
    const c = document.createElement('canvas'); c.width = 220; c.height = 40;
    const x = c.getContext('2d');
    x.textBaseline = 'top'; x.font = '14px Arial';
    x.fillStyle = '#f60'; x.fillRect(100, 1, 62, 20);
    x.fillStyle = '#069'; x.fillText('Cwm fjordbank glyphs vext quiz \u{1F603}', 2, 15);
    x.fillStyle = 'rgba(102,204,0,0.7)'; x.fillText('Cwm fjordbank glyphs vext quiz \u{1F603}', 4, 17);
    out.canvas = hash(c.toDataURL());
  } catch (e) { out.canvas = 'err'; }

  try {
    const base = ['monospace', 'sans-serif', 'serif'];
    const w = s => { const c = document.createElement('canvas').getContext('2d'); c.font = '72px ' + s; return c.measureText('mmmmmmmmmmmm').width; };
    const b = base.map(w);
    out.fonts = ['Arial', 'Calibri', 'Consolas', 'Segoe UI', 'Tahoma', 'Verdana', 'Times New Roman', 'Georgia', 'Comic Sans MS', 'Roboto']
      .filter(f => base.some((bs, i) => w('"' + f + '",' + bs) !== b[i])).join(',');
  } catch (e) { out.fonts = 'err'; }

  const race = (p, ms) => Promise.race([p, new Promise(r => setTimeout(() => r('timeout'), ms))]);

  try {
    const ctx = new OfflineAudioContext(1, 5000, 44100);
    const o = ctx.createOscillator(); o.type = 'triangle'; o.frequency.value = 10000;
    const g = ctx.createGain(); g.gain.value = 0.05;
    o.connect(g); g.connect(ctx.destination); o.start();
    const buf = await race(ctx.startRendering(), 6000);
    if (typeof buf === 'string') out.audio = buf;
    else {
      const d = buf.getChannelData(0);
      let s = 0; for (let i = 0; i < d.length; i += 50) s += Math.abs(d[i]);
      out.audio = hash(String(s));
    }
  } catch (e) { out.audio = 'err'; }

  out.webrtc = await race(new Promise(res => {
    try {
      const pc = new RTCPeerConnection({ iceServers: [] });
      let fallback = 'none';
      const done = v => { try { pc.close(); } catch (e) {} res(v); };
      pc.createDataChannel('x');
      pc.onicecandidate = e => {
        if (!e.candidate) return done(fallback);
        const c = e.candidate.candidate;
        const m = (c.match(/(\d{1,3}\.){3}\d{1,3}/) || [])[0];
        if (m) return done(m);
        const mdns = (c.match(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/i) || [])[0];
        if (mdns && fallback === 'none') fallback = 'mdns:' + mdns;
      };
      pc.createOffer().then(o => pc.setLocalDescription(o)).catch(() => done('err'));
      setTimeout(() => done(fallback), 3500);
    } catch (e) { res('err'); }
  }), 5000);

  out.geo = await race(new Promise(res => {
    if (!navigator.geolocation) return res('none');
    navigator.geolocation.getCurrentPosition(
      p => res([p.coords.latitude.toFixed(3), p.coords.longitude.toFixed(3)].join(',')),
      e => res('err ' + e.code), { timeout: 3500 });
  }), 4500);

  out.perms = (await race(Promise.all(['geolocation', 'notifications'].map(p =>
    navigator.permissions.query({ name: p }).then(r => p + '=' + r.state).catch(() => p + '=err'))), 3000)) + '';

  return out;
})()
