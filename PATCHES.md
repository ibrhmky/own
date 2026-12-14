# Orbita native patch surface (REA evidence)

Target: `%USERPROFILE%\.gologin\browser\orbita-browser-158\158.0.8127.36\chrome.dll`
(358.1 MB, Chromium 158), compared against stock
`C:\Program Files (x86)\Google\Chrome\Application\159.0.8154.58\chrome.dll`.

Read-only local byte scan of both images (REA `open_binary` on the ASAR was the
earlier route; for these DLLs the strings/PE layer is what matters).

## What proves it is a native build, not JS

Strings present in Orbita and **absent** from stock Chrome:

| string | offset |
| --- | --- |
| `canvasNoise` | `0x14E11980` |
| `webglParams` | `0x14E11BB8`, `0x14E11D58`, `0x14E11DC0`, `0x14E11E70`, `0x14E11E90`, `0x14E122C0` |
| `gologin` | many |
| `orbita` | many |

Stock Chrome contains none of these, so the fingerprint code is compiled into
`chrome.dll`, not injected at runtime.

## Architecture: prefs + mojo, not command-line flags

Contiguous string block around `0x14E11980`:

```
mediaDevices.uid .... gologin.audioContext.enable .... gologin.audioContext.noiseValue
gologin.canvasMode .... gologin.canvasNoise .... gologin.canvasCntPixels
gologin.plugins.all_enable .... gologin.storage.enable .... gologin.hardwareConcurrency
gologin.deviceMemory .... gologin.name .... gologin.browserValidation ....
```

So the manager writes Chrome **preferences** under `gologin.*`, and the patched
browser reads them. IPC is mojo:

- `gologin.mojom.GologinConfigInterface`
- `gologin.mojom.GologinProxyInfoInterface`
- `gologin.mojom.ManagerEvents`
- `gologin.mojom.PrefChangeObserver`
- `gologin_main_parts.cc` — the BrowserMainParts hook

Launch switches that feed it: `--gologin-run-token`, `--gologin-profile-token`,
`--gologin-architecture`, `--gologin-sync`, `--gologin-proxy`, `--gologin-type`,
`--gologin-platform-handle`.

## Complete key set (116 identifiers)

**Canvas / audio**
`canvasMode`, `canvasNoise`, `canvasCntPixels`, `audioContext.enable`,
`audioContext.noiseValue`

**WebGL / WebGPU**
`webgl.metadata.mode|vendor|renderer`, `webglParams.antialiasing|extensions|glParamValues|supportedFunctions|textureMaxAnisotropyExt|webGl.extensions`,
`webGl.maxRenderbufferSize|maxTextureSize|maxVaryingVectors|maxVertexTextureImageUnits|maxVertexUniformVectors`,
`webgl_noise_enable`, `webgl_noise_value`, `webgpu_mask_enable`,
`webGpu.supportedAdapters.highPerformance`

**Fonts / rects / plugins**
`fonts_masking`, `client_rects_noise_enable`, `get_client_rects_noise`,
`plugins.all_enable`, `plugins.flash_enable`

**Navigator / screen**
`userAgent`, `navigator.platform`, `navigator.max_touch_points`,
`hardwareConcurrency`, `deviceMemory`, `languages`, `locale`, `langHeader`,
`doNotTrack`, `platform_version`, `screenWidth`, `screenHeight`

**Mobile**
`mobile.enable`, `mobile.width`, `mobile.height`, `mobile.device_scale_factor`

**WebRTC / network**
`webRtc.mode`, `webRtc.public_ip`, `webrtc.enable`,
`webrtc.should_fill_empty_ice_list`, `network.enable`, `network.mask`,
`dns`, `proxy.mode|pac_url|username|password`

**Geo / time**
`geoLocation.mode|latitude|longitude|accuracy`, `timezone.id`

**Media / capture**
`mediaDevices.enable`, `mediaDevices.uid`, `mediaDevices.audioInputs|audioOutputs|videoInputs`,
`fake_video_capture.enable|file_name`, `getFakeCaptureFile|Mode`, `setFakeCaptureFile|Mode`

**Profile / session**
`profile_id`, `profile_token`, `name`, `api_domain`, `architecture`, `is_m1`,
`storage.enable`, `startup_urls`, `startupUrl`, `sync_events.enable|ids`,
`battery.is_masking`, `unpinable_extension_names`

**Cosmetic**
`icon.avatar.enabled|full_size|horizontal_position|vertical_position|windows_icons`,
`icon.text`

**Proxy (legacy spellings)**
`gologin_proxy_override`, `gologing_proxy_server_username`,
`gologing_proxy_server_password`

## What a rebuild needs

1. `chrome/browser/gologin_main_parts.cc` — BrowserMainParts hook that reads
   `--gologin-*`, loads the profile token, registers the mojo interfaces and
   observes pref changes.
2. Renderer/blink patches reading the prefs above at each surface:
   `CanvasRenderingContext2D` (noise, pixel count), `AudioContext`,
   `FontCache`/font matching, `WebGLRenderingContext::getParameter`,
   `GPUAdapter` info, `NavigatorBase`, `Screen`, `RTCPeerConnection`,
   `MediaDevices`, `Element::getBoundingClientRect`, `TimeZoneController`.
3. Pref registration (`chrome/common/pref_names.cc`) for every `gologin.*` key.
4. Mojo definitions for the four interfaces.
5. Per-release rebase against Chromium stable; that is the recurring cost.

`own` now writes the same `gologin.*` preference block into each profile
(`Default/Preferences`) so a patched build would honour it unchanged, and reads
the same values in its preload. See `src/prefs.rs`.

## Decision gate: when do we build our own Chromium?

The leased engine (Orbita 158) is patched once and pinned by hash. Building our
own is a days-of-machine-time job (depot_tools, 60-100 GB, hours per build, a
rebase per Chrome release), so it is taken only when the evidence demands it:

1. **The leased build breaks twice in one quarter** in a way the fallback cannot
   cover (protocol change in the key exchange, or patched surfaces lost), or
2. **a surface we need cannot be shimmed**: glyph-level font metrics, canvas
   rasteriser noise inside the compositor, WebGL parameter tables read outside
   JS reach, or
3. a redistribution or licence concern forces an independent binary.

Until then: keep three pinned builds, prefer TLS-capable proxies, and patch the
shim (inject.rs) for depth we can reach from JS/CSS.

If the gate trips, start from the patch list in this document: prefs are already
written by prefs.rs (55 `gologin.*` keys), the hook point is
`gologin_main_parts.cc`, and the mojo seams are `GologinConfigInterface` and
`GologinProxyInfoInterface`.