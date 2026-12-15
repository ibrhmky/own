# own — anti-detect browser profiles, rebuilt

GoLogin's fingerprint engine, reverse-engineered from the shipped app and
reimplemented as a **native Rust desktop app**: one `.exe`, own window (egui),
no Electron, no webview, no GoLogin account.

```
own/target/release/own-app.exe
```

## Roadmap

`ROADMAP.md` lists the next work by value: engine resiliency first, then proxy
rotation, templates, vault, sync, and the structural engine and cloud gaps.

## Install

Downloads: <https://github.com/ibrhmky/own/releases/latest>. Two shapes, both unsigned (see below):

- `own-<ver>-setup.exe` — one file, per-user, no admin
- `own-<ver>-win64.zip` — portable; run `run.cmd`, which unblocks the binaries
  and starts the app

Both unpacks to `%LOCALAPPDATA%\OwnBrowser\app`, grant the engine's sandbox ACL,
add the `own.local` hosts line when writable, and create a Start Menu entry.
`uninstall.exe` reverses it and keeps profiles. Needs Windows 10/11 x64 and
~2 GB free.

### Diagnostics

`own diag <profile>`, the Diagnose button or `own_diag` over MCP write a
redacted zip: versions, engine verdict, activity tail, crash-dump list, browser
log, fingerprint. No cookies, tokens or proxy passwords.

### UI pass (2026 Fluent-style)

Neutral layering instead of blue-black: base #141518, panel #1a1b1f, cards #202126 with a
#373a42 hairline, Segoe UI, one emerald accent used sparingly (primary Run, active
nav pill), tinted danger fills for Stop/Delete, inputs as recessed fields, the editor
content inside a bordered card, fingerprint chips as outlined pills, profile cards with an
accent border when selected.

Usability pass: full-width editor card, a **More…** overflow menu for secondary
profile actions, confirm dialogs before single/bulk delete, import/export path dialogs,
custom square checkboxes, quick Run/Stop buttons and folder chips in the sidebar,
contextual bulk toolbar in the sidebar, Settings grouped into cards with dirty-state
Save/Discard plus Sync folder/minutes, and a global bottom status bar.

Earlier pass, against GoLogin's layout: brand mark, pill navigation with an accent active state, tinted status
pills (running / crashed / ready), a fingerprint chip row under the profile id, an
accent primary Run, red Stop, red-tinted Delete, and rounded profile cards with a status
dot.

### Update check and audit

`own update` compares the running version with the latest GitHub release.
Every `/api` call writes an `api` activity line with the resolved role and
method/path. Proxy entries carry check/fail counts; rotation and `best_for` rank
by a score that prefers TLS-capable, low-latency, proven proxies.

### Languages

UI strings live in `assets/lang/<code>.json` (en, tr, de, es, ru) with an optional override file under `%APPDATA%\OwnBrowser\lang`. Missing keys fall back to English, then to the key itself. `own lang` lists the tables, `own lang set <code>` switches; navigation and the profile toolbar are wired so far, the rest of the screens is the next pass.

### Extensions by store id

`own ext install <id> [profile]` (or `own_ext_install` over MCP) resolves the CRX from the Web Store update service, strips the Cr24 wrapper, unpacks it into the library under its id and, when a profile is given, attaches it for `--load-extension`. Names come from the manifest with `__MSG_` lookup.

### Cloud-lite sync

`own syncdir set <folder> [minutes]` mirrors profile configs (and vaults) into a folder you already sync; `own syncdir now` runs a pass; the app and server do it on the interval. Newest file wins per profile, and profiles deleted locally leave a tombstone so a pull cannot resurrect them.

### Crash capture

An unexpected exit writes `crash-<ts>.json` (exit code, port, crashpad entries, log tail), marks the profile `crashed` in red and logs the event. The crash mark survives a stop and clears on the next run; Diagnose points at the same data.

### Vault

The per-profile secret note (`own vault <id>`) is encrypted with Windows DPAPI — unreadable in a backup, a sync folder or a copy of the store. Existing `vault.txt` files migrate to `vault.bin` on first read.

### Templates

`own tmpl save <profile> <name>` turns a fingerprint into a recipe; `own tmpl new <name> <count> [--locale xx]` stamps out that many profiles with drifted canvas/audio seeds, screens, cores, memory and font subsets while locale, timezone, platform and GPU stay pinned. Also `own_template_save` / `own_template_new` over MCP and a Template row in the editor.

### Proxy rotation

Per profile: `off` (use the stored proxy), `session` (new proxy each start) or `sticky` with a lifetime. Rotation picks the fastest healthy entry for the profile's country and prefers proxies that actually carry TLS, since most free ones refuse CONNECT. A daily seconds budget refuses the start when spent. A background sweep re-checks the pool every 10 minutes and tops up countries below three healthy entries.`own proxy mode|budget|rotate`, `own_proxy_set|own_proxy_rotate` over MCP, or the Network tab.

### Recording

`own run` with `OWN_RECORD=1`, the Record button, `POST /api/profiles/<id>/rec/start` or `own_record_start` over MCP write change-driven frames (~1 fps, 30 min and 300 MB caps) into `profiles/<id>/rec/<ts>/` with a manifest. Stop with the same surfaces or by stopping the profile.

### Unsigned builds

Windows shows "Windows protected your PC" once per download; choose *More info
→ Run anyway*. `run.cmd` clears the Mark-of-the-Web for the portable shape so
the warning does not return. Hashes are published in `SHA256SUMS.txt` next to
each build:

```
certutil -hashfile own-<ver>-setup.exe SHA256
```

A certificate is not needed to ship, only to avoid the click. Routes, with who does what, are in `SIGNING.md`. Free options for
OSS are Certum's open-source certificate and SignPath; paid is Azure Trusted
Signing at about $10/month. A self-signed cert does not help SmartScreen unless
the user installs it.
## Build

```
cargo build --release          # five binaries: app, cli, mcp, setup, uninstall
powershell -File pack.ps1      # dist/own-<ver>-setup.exe + portable zip
```

The engine is not in git (`engine/` is ignored). Copy a build into
`engine/orbita-browser-<ver>/` before packaging, or run with a GoLogin install
present. `pack.ps1` writes `engine/engine.sha256`, which the launcher verifies.

## Test

CI builds and tests on **windows-latest, ubuntu-latest and macos-latest**. Linux/macOS compile and pass the suite; the GUI has only been run on Windows, and the bundled Orbita engine is a Windows binary, so on other systems profiles fall back to local Chrome.

`cargo test --release` — engine resolution, manifest tampering, CSV export
shape, locale mapping. CI runs it on `windows-latest`.

## Branding

`assets/own.png` is the master mark; `logo.ps1` regenerates it and the
multi-size `assets/own.ico`. `stamp.ps1` writes the icon and product/version
strings onto all five binaries with `rcedit` (pack fetches it into `C:\Tools`
when absent), so the files carry our mark, name and version in Explorer and in
the Properties dialog.
## Licensing

Our sources are MIT (`LICENSE`). The shipped engine is an unmodified Chromium
fork built by Gologin LLC — read `NOTICE.md` before redistributing.

## What was reverse-engineered

Source: `app.asar` of the installed GoLogin 4.48.30 (Electron). The app is a thin
shell; the interesting part is the launch contract and the surfaces it changes.
Bundle analysis is in `../glrs/rea-evidence.json` (REA evidence bundle).

Findings that mattered:

1. **Launch args** (`nk` allow-list in `dist/main.cjs`) name the fingerprint
   surfaces directly: `--font-masking-mode`, `--webrtc-ip-handling-policy`,
   `--webgl-antialiasing-mode`, `--disable-webgl2`, `--lang`, `--window-size`.
   These exist because Orbita is a patched Chromium. Stock Chrome needs the
   same effects applied over CDP instead.
2. **`uid.json`** — per-profile file holding `{uid, port, orbitaProfileParamsToken}`.
   The token is only a pointer (`type=get+profile+params+for+orbita`, `profileId`,
   `uid`, 180s TTL); the parameters themselves are served from
   `api.gologin.com/browser/features/{id}/profile-params-for-orbita-token`.
   The profile is re-identified at every start from the cloud, not from local state.
3. **`securedOrbitaVersion`** gates startup: a profile whose stored UA major is
   below it dies with `defectiveProfileError`. `PATCH /browser/update_ua_to_new_browser_v`
   rewrites UA + client hints to a current build.
4. What a profile *actually* changes, measured against stock Chrome on the same
   machine, same page:

| surface | stock Chrome 159 | GoLogin profile |
| --- | --- | --- |
| hardwareConcurrency | 24 (real) | 8 (spoofed) |
| deviceMemory | 32 | 8 |
| screen / dpr | 1707×1067 @1.5 | 1536×864 @1.25 |
| timezone / languages | Europe/Istanbul, en-US | Europe/Berlin, de-DE |
| WebGL renderer | Intel Graphics (0x7D67) | Intel Iris Xe (0x9A49) |
| audio hash | 17843afc | f825dd3c (seeded noise) |
| canvas hash | 4521e312 | 4521e312 (left real in this profile) |
| WebRTC | nothing exposed | proxy exit IP exposed |
| client hints | Chrome 159 / Not/A)Brand 8 | Chrome 158 / Not.A/Brand 24 |

So the engine is: coherent locale/timezone/geo/GPU/screen preset + hardware
spoof + seeded canvas/audio noise + WebRTC policy + UA/client-hint rewrite.

## What `own` does instead

| GoLogin mechanism | `own` equivalent |
| --- | --- |
| native fingerprint patches | `Page.addScriptToEvaluateOnNewDocument` preload, installed before the first navigation |
| UA, hints, tz, screen, geo overrides | `Emulation.setUserAgentOverride` (+`userAgentMetadata`), `setTimezoneOverride`, `setDeviceMetricsOverride`, `setGeolocationOverride` |
| per-profile storage | isolated `--user-data-dir` under the profile |
| proxy with credentials | local forward proxy that injects `Proxy-Authorization` (Chrome ignores inline creds) |
| WebRTC policy | candidate/SDP rewrite to the proxy exit IP, or `--force-webrtc-ip-handling-policy=disable_non_proxied_udp` |
| profile↔exit-IP binding | the preset carries tz/geo/lang; the exit IP is resolved through the proxy at start |
| cloud profile store | local `profile.json` per profile |

Canvas and audio seeds come from the profile id, so hashes are stable across
restarts and unique per profile. Canvas mode is `noise`, `off` or `block`;
audio is `noise` or `off`.

## The app

Window with the profile list on the left and the editor on the right:
name, notes, start URL, proxy, platform, locale/timezone (pulls geo), screen,
pixel ratio, CPU cores, memory, GPU, canvas/audio/WebRTC modes, pinned Chrome
version. Run/Stop/Show fingerprint/Delete per profile, live fingerprint dump
under the buttons.

Keys: `F2` new profile, `F5` run, `F6` stop, `F7` fingerprint, `F12` screenshot
to `%TEMP%\ownshot.bmp` when `OWN_SHOT` is set.

Store: `%APPDATA%\OwnBrowser\profiles\<id>\{profile.json, userdata\, pid, port}`.
`OWN_CHROME` overrides the browser binary (defaults to installed Chrome, then Edge).

The CLI still exists (`own.exe`) with the same engine: `new`, `list`, `run`,
`stop`, `fp`, `rm`, plus `serve` if you ever want the HTTP UI back.

## Build

```
build.bat build --release      # GNU toolchain: the MSVC install here has no Windows SDK import libs
```

## Known gaps vs GoLogin

- **Fonts** are the host's real list; Orbita can mask them.
- **Geolocation** is answered by the preload from the profile coordinates
  (Chrome's own provider stalls on this host), not by the native service.
- **Regular Chrome**, not a patched build: `chrome.runtime` object shape and
  plugin/mimeType object identity are approximations.
- No cloud sync, teams, sharing, cloud/Android browsers.
- Windows-shaped presets ahead of macOS; only Windows is exercised.
- The local proxy is HTTP CONNECT only, so a SOCKS5 upstream is used directly by
  the browser but cannot be wrapped for credential injection.

## Proxy sources

Six global lists, plus when a country is asked for: a per-country dump
(`proxifly …/countries/<CC>/data.txt`) and `spys.me`, a long-running RU list whose
lines carry the country code. `roosterkid/openproxylist` is a last resort. socks5
entries are kept and validated like http ones; every candidate is proven through
a plain-HTTP geo call before it enters the pool.

- On this desktop winit sometimes creates the window 158×26 at -21333; the app
  detects that and re-shows/resizes itself on start.

## Two upstream problems, and what the sources say

Both were real bugs in `own`, both have upstream reports. What I changed after
reading them:

### 1. Window comes up 158×26 at (-21333, -21333)

- winit creates the window *visible* and only then applies the requested size —
  `src/platform_impl/windows/window.rs`, `win.set_visible(attributes.visible)`
  at line ~1263 runs before `request_inner_size` (~1273) and
  `set_outer_position` (~1284).
- That ordering is the reported cause of bogus startup geometry:
  [winit#2094](https://github.com/rust-windowing/winit/issues/2094)
  ("Erroneous `WindowEvent::Resized` sent on app startup", 35 comments). The
  workaround in that thread is to not let the show happen before sizing —
  aloucks: *"The `Resized` events have the correct values if I move
  `win.set_visible(attributes.visible)` below `win.set_inner_size(dimensions)`"*.
- 158×26 is the **minimized** size class on Windows, not a real window size:
  [winit#2974](https://github.com/rust-windowing/winit/issues/2974)
  ("Minimizing the window sends a resize event with 160x28 on Windows"), which
  points at `WM_SIZE`/`SIZE_MINIMIZED` and the Raymond Chen article on why
  minimized windows measure 160×31.

Change: the window is created with `with_visible(false)` + fixed position/size,
then shown (`Visible(true)`, `Minimized(false)`) on frames 2–5. Three
back-to-back relaunches now all come up 1195×837 at (120, 90). The raw
`ShowWindow`/`SetWindowPos` heal stays only as a fallback (`OWN_NO_REPAIR=1`
disables it; verified the pure-winit path works without it).

### 2. "Chrome's launcher exits after handoff" — liveness

This is Windows ProcessSingleton behaviour, not a Chrome bug: the second
process forwards its command line to the instance that owns the profile and
exits (`chrome/browser/process_singleton_win.cc`).

Puppeteer special-cases exactly this, and says so in code
(`packages/puppeteer-core/src/node/BrowserLauncher.ts`, ~line 345):

```
// On Windows we will not get logs due to the singleton process handover. See
// https://source.chromium.org/chromium/chromium/src/+/main:chrome/browser/process_singleton_win.cc
(process.platform === 'win32' && existsSync(join(launchArgs.userDataDir, 'lockfile')))
```

Their liveness signal is the DevTools endpoint and the WebSocket, never the pid;
Puppeteer tracks disconnect on socket close and added ping/pong keepalive for
half-open sockets ([puppeteer#12219](https://github.com/puppeteer/puppeteer/issues/12219),
fixed by [puppeteer#15406](https://github.com/puppeteer/puppeteer/pull/15406)).
Playwright behaves the same way: connection state is CDP-driven, and pid-based
checks are known to lie on Windows ([playwright#39455](https://github.com/microsoft/playwright/issues/39455)).

Change: `Session::alive()` now asks the debug port first and only falls back to
the child handle while a forwarded launcher is still exiting; `launch()` kills a
live profile owner first and reads `DevToolsActivePort`, so a forwarded exe is
never mistaken for the browser.

### Answer: yes, it is a bug — and here is the open-report trail

Confirmed by the searches above, not by opinion:

| report | what it establishes |
| --- | --- |
| [winit#2094](https://github.com/rust-windowing/winit/issues/2094) (open since 2021, 35 comments) | spurious `Resized` at startup; the size is applied after the window is shown |
| [winit#1994](https://github.com/rust-windowing/winit/pull/1994) / [#1933](https://github.com/rust-windowing/winit/pull/1933) | why it is ordered that way: `set_visible` before `set_inner_size` so `WM_NCCALCSIZE` fires for undecorated windows |
| [winit#2974](https://github.com/rust-windowing/winit/issues/2974) | a minimized window measures 160×28 — the class our 158×26 rect belongs to |
| [egui#8459](https://github.com/emilk/egui/issues/8459) | eframe's `post_rendering` calls `window.set_visible(true)` after frame 1 regardless of `with_visible(false)` |
| [winit#3895](https://github.com/rust-windowing/winit/pull/3895) | the planned real fix: an initialization closure so create/configure happen before the event loop hands over |
| [egui#8243](https://github.com/emilk/egui/issues/8243) | same family: window "opens restored" when size is combined with maximized |

So the symptom is a race, not a constant, and it has two independent triggers:

1. **Show before size** — windows is shown with `CW_USEDEFAULT` size/position, so the OS picks a default rect until winit's `request_inner_size`/`set_outer_position` land.
2. **Inherited show state** — when the launching process supplies `SW_SHOWMINIMIZED` in `STARTUPINFO`, the window is created minimized, and a minimized window measures exactly that ~160×28 rect at a parked position (here −21333). Launching from `cmd /c start` (or Explorer, a shortcut) never reproduces it — 3/3 clean; launching from PowerShell `Start-Process` did, 1 in 4.

What the app does now: create hidden → let eframe size it before its automatic show → if it still comes up iconic/degenerate, un-minimize and `SetWindowPos` to the intended rect. Verified 4/4 good runs with the fallback on; the hidden-create alone is 3/4, which is why the fallback stays.

## Parity

`FEATURES.md` maps every GoLogin profile field and app action to what is
implemented here, with the weak spots called out. Short version: the whole
fingerprint surface of a GoLogin profile is covered (canvas/audio/webRTC modes,
navigator, GL params, WebGPU, fonts, client rects, media devices, permissions,
DNS, storage, tabs, bookmarks, launch args, auto language, repair, cookie
exchange, folders/tags/status, local API). Account-bound parts — login,
workspaces, teams, sharing, Cloud Browser, Cloud Android, AI Assistant, updater
— are not, because they are services rather than local code.

The watchdog above is why: a minimized window stops `update()`, so the in-loop
guards never ran. It now un-minimizes and sizes the window from a detached
thread; 5/5 launches come up at the full rect, none minimized.

### Launching in the background

The app does not take focus by default (`with_active(false)`) and can start
minimized:

```
Start-Process own-app.exe -WindowStyle Minimized      # or own/launch-bg.cmd
```

`OWN_MINIMIZED=1` keeps the start minimized (the watchdog leaves it iconic and
only fixes the restore rect), `OWN_ACTIVATE=1` opts back into focusing the
window. Verified: three launches left the foreground window untouched, the
window stayed iconic, and restoring it came back at 1195x837 @ (120,90).

### Parity status

Every GoLogin profile field is implemented, plus the local app features
(folders/tags/status, repair, duplicate/export/import, cookie exchange, vault,
proxy pool with real checks, persona helper, local API, cloud attach via
`remote_ws`). See `FEATURES.md`. Only account-bound services stay external:
login/workspaces/teams, a sharing server, Cloud Android, auto-updater.

## What is in the box

**Fingerprint** — canvas real/noise/block, audio real/noise/masked, WebRTC
public/real/off/custom, navigator (UA, platform, cores, memory, vendor, oscpu),
GL vendor/renderer + parameter table, WebGL context attributes, WebGPU adapter,
font list with `check()` gate and metric jitter, clientRects jitter, screen/dpr,
timezone/geo, autoLang from exit IP, permissions matrix, media devices, DoH DNS,
storage switches with real wipe/prune, bookmarks, startup tabs, extensions,
launch args, osSpec hints, debugMode, checkCookies, googleServices.

**App** — profiles with folders/tags/status/search, fingerprint editor and
randomize, live fingerprint, repair, duplicate/export/import, `own://` share
links, cookie export/import/clear, cookie robot, extension library and catalog
fetch, password vault, proxy pool with geo/latency checks and usage accounting,
per-site rules, headless profiles, activity log, workspace with members, profile
quota, PIN lock, API token, 5 UI languages, sync bundle, update check, and
`remote_ws` to attach to a remote CDP endpoint instead of launching locally.

**Interfaces** — native window (`own-app.exe`), CLI (`own.exe`), and a local
HTTP API (`own serve`) guarded by a bearer token.

## Verified this round

| check | result |
| --- | --- |
| API auth | `/api/state` → 401 bare, 200 with token |
| settings/sites/catalog/activity endpoints | 200 with expected bodies |
| catalog fetch | uBlock zip unpacked, `manifest.json` present |
| per-site rule | `real` on one host returns `6fb6e6b` while global `noise` returns `eeb97261` |
| headless | `--headless=new` on the cmdline, CDP answers 200 |
| robot | exported 1 cookie, imported into the running profile, logged |
| proxy usage | `used_seconds=10` after one run |
| quota | import stopped at limit 12 |
| sync | export 11 items; import created profiles |
| activity | start/stop/robot rows with durations |

Background launch is unchanged: `launch-bg.cmd` starts minimized, no focus grab
(`with_active(false)`), `OWN_ACTIVATE=1` opts back in.
## Tenancy, plans, devices

```
own user add ayse admin            # per-user token
own plan define team 10 7200       # 10 profiles, 2h proxy traffic
own plan set ayse team             # assign
own owner <profile> ayse           # ownership (tenant filter)
own android list                   # adb devices
own android use <profile> <serial> # attach to a real phone
own push http://peer:8800          # LAN store transfer
own pull http://peer:8800
```

`own serve` never opens a browser. `--open` / `OWN_OPEN=1` is the only way it
will, and it is not the default.

Verified on this machine: guest role sees 0 profiles while owner sees 3; guest
delete → 403; plan `team (10 profiles, 7200s)` assigned and shown; push merged 7
items into a peer (3 profiles), pull created 3; mobile profile reports
`Linux armv81`, touch 5, 412x915, dpr 2.625; frame endpoint returned a 560 KB PNG.
## Orbita ships with own

The patched build lives in ngine\orbita-browser-<ver>\ (1.5 GB, 874 files) and
travels with our exe; xe() resolves in this order: OWN_ORBITA, ngine\ next
to the exe, ..\..\engine\ (dev tree), %LOCALAPPDATA%\OwnBrowser\engine, then an
installed %USERPROFILE%\.gologin\browser. Verified with the GoLogin folder
renamed away: the profile still starts from our copy.

## Orbita, unlicensed — no account, no GoLogin app

`orbita.config` only has to *exist*. The run token is a JWT whose signature is
never verified (`jwt_validator.cc`: "not implemented, always true"), so a forged
token with a future `exp` passes. The rest is a X25519 `crypto_box` handshake
that `own` answers from a loopback licence server; the documented protocol and
the switches the manager passes are in `ORBITA.md`.

```
own engine <profile> orbita     # no id needed: the binary is found locally
own run    <profile>
```

Verified on the launched page: `cores 4`, `memory 16`, tz `Asia/Tokyo`,
renderer `ANGLE (AMD, AMD Radeon RX 6600 …)`, WebRTC `srflx 31.223.89.129:1234`
with no host candidates, font masking on.

What the adapter had to get right:

- the licence host needs a **dot and a TLD** — `127.0.0.1` and `localhost` fail
  the domain regex, so `own.local` (hosts file), `127.0.0.1.nip.io` or
  `127.0.0.1.sslip.io` are probed in that order, `OWN_LIC_DOMAIN` overrides
- `orbita.config` is deleted by the browser on start, so it is rewritten each launch
- `gologin.network.enable` must be true or the engine never starts its network service, and with no proxy the launch needs `--no-proxy-server` (it otherwise installs an empty proxy); both looked like broken DNS
- the fetched profile document is parsed into a typed struct: serving `{}`
  works but leaves host values, and a wrong JSON type aborts with
  `bad_variant_access`, so the cloud schema from `engine_gologin::apply` is served
- overrides land on the targets that exist at startup; a tab opened with
  `PUT /json/new` reports host timezone and GPU, so probe the launched page

`engine gologin` still exists for driving the installed GoLogin app with a cloud
account; `orbita` needs neither.

### MCP server for agents

`own-mcp.exe` speaks MCP over stdio and exposes the manager to any agent:
`own_list_profiles`, `own_create_profile`, `own_delete_profile`,
`own_set_engine`, `own_start_profile` (returns the CDP port),
`own_stop_profile`, `own_probe_profile` and `own_engine_status` — plus
real page control: `own_browse`, `own_eval`, `own_read`, `own_click`,
`own_type`, `own_wait`, `own_screenshot` and `own_tabs`. Register it once:

```jsonc
"own": { "type": "local", "command": ["C:\\Users\\<you>\\AppData\\Local\\OwnBrowser\\app\\own-mcp.exe"] }
```

Sessions live in the server process, so a started browser stays up between
calls and a stop also reaps a forwarding instance.

### Packaging

`pack.ps1` stages the file set, writes `engine.sha256` and `NOTICE.txt`, makes a
portable zip, then wraps a setup binary around that zip into
`dist\own-<ver>-setup.exe` (payload appended, footer `OWNSETUP` + length). The
installer and uninstaller are Rust binaries — no PowerShell, no admin, no
external toolchain. The launcher re-hashes the pinned engine files and warns
when one differs, so a swapped or updated build is visible. Telemetry to
`orbita-telemetry.gologin.com` is mapped to loopback.

### Engine in the app window

`own-app.exe` carries the same engine switch: profile → General → **Engine**
(`Local Chrome` / `Orbita` / `GoLogin`). The Orbita entry shows the resolved
binary and refuses to start with a readable reason when none is installed;
linked GoLogin profiles expose their profile-id field there too. The list shows
an `engine:` badge per profile.

Scripted launches: `own-app <profile-id>` preselects it and `OWN_AUTOSTART=1`
presses Run, so the window can be driven without touching the mouse.







