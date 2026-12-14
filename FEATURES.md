# GoLogin parity

Verified against a real GoLogin profile schema (45 keys from `api.gologin.com`).
Everything below was exercised on this machine, headless, via CLI or HTTP only.

## Profile schema — all 45 keys

canvas, audioContext, webRTC, navigator, webGL vendor/renderer, webGLParams,
webGLMetadata, webGpu, fonts+masking, clientRects, screen/dpr, timezone+geo,
autoLang, permissions, mediaDevices, dns, storage switches, startUrl+tabs,
bookmarks, launchArguments, os/osSpec, browserType, debugMode, lock, checkCookies,
proxy, googleServices, plugins/mimeTypes, notes.

Proofs: noise `eeb97261` vs real `6fb6e6b`; per-site `real` under global `noise`;
`antialias:false` forced to profile value; `Arial` true / `NoSuchFont` false and
widths `37.18` vs `39.81`; `MAX_TEXTURE_SIZE 16384`; WebRTC = proxy exit IP;
storage wipe leaves no marker; History pruned at stop.

## Mobile

- `own mobile <p> on "Pixel 7"` — local emulation, verified live:
  `Linux armv81`, touch `5`, `412x915`, dpr `2.625`, `pointer: coarse`
- `own android list` — ADB devices; `own android use <p> <serial>` attaches the
  profile to a **real** device over `adb forward localabstract:chrome_devtools_remote`
  (no device farm: bring your own phone, or use emulation)

## App

list/create/delete/run/stop, folders/tags/status/search, fingerprint editor +
randomize, live fingerprint, repair, duplicate/export/import, `own://` share
links, cookie export/import/clear, cookie robot, extension library + catalog
fetch, password vault, proxy pool with geo/latency checks, usage accounting and
per-proxy budget, per-site rules, headless profiles, activity log, workspace +
members, PIN lock, API token, 5 UI languages, update check, `remote_ws` attach.

## Cloud browser (local equivalent)

- `GET /view/{id}` live viewer, `GET /api/profiles/{id}/frame` latest PNG
  (106 KB measured)
- `own serve` never opens a browser; `--open` / `OWN_OPEN=1` opts in

## Tenancy, plans, LAN sync

- `users.json` roles owner/admin/user, per-user tokens, master token = owner
- destructive routes need admin (200 / 403 / 403 verified), last owner protected
- **tenant filter**: a `user` sees only profiles whose `owner` matches —
  verified owner 3 profiles, guest 0
- `own owner <p> <user>` assigns ownership
- **plans**: `own plan define team 10 7200`, `own plan set ayse team`;
  profile creation enforces the plan limit (default plans `free` 3 / `pro` 50)
- **LAN sync**: `own push <url>` / `own pull <url>` move the whole store
  (push merged 7 items → 3 profiles on the peer; pull created 3 locally)

## Still not possible in a local binary

- A hosted Android device farm: `android use` drives a device you own.
- Hosted multi-tenant service: tenancy, roles and LAN sync are local; there is
  no cloud account.
- Payment processing: plans and budgets are enforced, money is not moved.
- Glyph-level font masking: `check()`/`has()`/`size` filtering plus metric
  jitter, not patched rasterization.
- macOS/Linux builds: platform code is cfg-gated in `sys.rs`; Windows is tested.

## Native patch path (REA evidence)

See `PATCHES.md`. Orbita's `chrome.dll` contains `canvasNoise` (`0x14E11980`),
`webglParams` (six sites), `gologin` and `orbita` — none of which exist in stock
Chrome 159. The mechanism is prefs + mojo, not flags: `gologin.*` keys in
`Default/Preferences`, read by patched code, with
`gologin.mojom.GologinConfigInterface` / `PrefChangeObserver` /
`GologinProxyInfoInterface` / `ManagerEvents` and a `gologin_main_parts.cc`
BrowserMainParts hook.

`own` writes the same block: 55 `gologin.*` keys per profile, verified present in
`Default/Preferences` with the native key names (`canvasMode`, `canvasNoise`,
`fonts_masking`, `webgl.metadata.renderer`, `webRtc.mode`, `timezone.id`,
`mediaDevices.enable`, `mobile.enable`, `client_rects_noise_enable`). A patched
build would consume it unchanged.

## Free proxy sourcing

`own fetch [CC] [N]` pulls six public lists (proxyscrape, TheSpeedX, monosans,
clarketm, proxy-list.download, geonode), validates each candidate over plain HTTP
geo (`ip-api`) then HTTPS, records country + latency, and stores survivors in the
pool database. Measured here: 3206 hosts gathered, 20–39 validated, `IQ 298ms`,
`US 391ms`, `NL 400ms`, `DE 504ms`. `own assign <profile> [CC]` and profile
creation auto-pick the lowest-latency healthy proxy for the locale's country.

## Bulk and CSV

`own bulk start|stop|delete|repair [name-filter]`, `own csv export|import <file>`
(17 columns, quoted fields), and multi-select in the window with Start / Stop /
Delete / CSV export.

## Built-in fingerprint test

- `GET /test/{id}` — page for the profile's own browser
- `GET|POST /api/profiles/{id}/selftest` — server-side run
- `own selftest <profile>`

Returns UA, platform, cores, memory, touch, languages, timezone, screen, canvas
hash, GL vendor/renderer/max-texture/attributes, font `check()` results, a
client-rect sample, media devices, WebRTC candidate, geolocation, WebGPU presence.
Live sample: `cores 4`, `memory 16`, `Europe/London`, `1366x768x1`,
`glMaxTex 16384`, `arial true / bogus false`, `webrtc 139.162.176.217`,
`geo 51.507,-0.128`.
## Licensed engine (Orbita via GoLogin)

Orbita cannot run standalone: `license.cc` aborts with
`orbita.config not found or not readable in user data dir (exit code 403)` — and
the manager does not create that file nor pass a token in argv, even though the
binary describes `--gologin-run-token` / `--gologin-profile-token` and a
`SecureAuth::LicenseStart` key exchange.

So the engine is driven, not cracked:

1. `own engine <profile> gologin <gologin-profile-id>` links our profile to theirs
2. `own pushfp <profile>` GETs the cloud profile, maps our fingerprint onto their
   schema (`canvas.mode/noise`, `webGLMetadata.vendor/renderer`,
   `webglParams.glParamValues[]`, `navigator.*`, `timezone.*`, `fonts.*`) and PUTs it back
3. `own run` then calls their local `POST /browser/start-profile` and attaches to
   the returned CDP endpoint; our own emulation is applied on top

Live proof after a push: `tz Asia/Tokyo`, renderer
`ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 …)`, `cores 2`, `memory 32` — all values
that exist only in our profile.

Implementation notes learned the hard way: `start-profile` blocks when the
profile is already running (so an existing port is reused first), the API can
answer with a stale `wsUrl` (so the real port is read from the process command
line), and `PUT` rejects a map-shaped `glParamValues` and a string `languages`
(the schema wants `[{name,value}]` and an array).