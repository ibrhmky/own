# Reference run: what the licensed engine actually does

Captured from a manager-launched profile (`start-profile` on
`6897be02c31d116bca07eae4`) to be the yardstick for the crack. Everything here
is observed, not inferred.

## argv

```
chrome.exe
  --user-data-dir="C:\Users\…\GoLogin\profiles\6897…"
  --donut-pie=undefined
  --webrtc-ip-handling-policy=default_public_interface_only
  --component-updater=fast-update,initial-delay=0.1
  --disable-features=PrintCompositorLPAC
  --remote-debugging-port=25124
  --font-masking-mode=1
  --restore-last-session
  --host-resolver-rules="MAP * 0.0.0.0 , EXCLUDE api.gologin.com , EXCLUDE api.gologin.co , EXCLUDE de-free-proxy.g-w.info"
  --lang=de-DE
  --disable-encryption
```

No `--disable-blink-features`, no `--no-first-run`, no window geometry: the
manager relies on the prefs, not on those.

## Local preferences the manager writes

Only three keys before launch:

```
gologin.profile_id = 6897be02…
gologin.userId    = 66a693cd…
gologin.userPlanName = "Forever Free"
```

Everything else — navigator, timezone, webGL, fonts, webRTC — arrives from the
fetched profile document. A local `Default/Preferences` edited by hand is
therefore not authoritative, which is why the licence server has to serve the
document.

## Behaviour of the working run

| Probe | Result |
| --- | --- |
| `navigator.platform` | `Win32` (from the document) |
| `Intl…timeZone` | profile timezone |
| `WEBGL_debug_renderer_info` | profile renderer, `webGLMetadata.mode="mask"` |
| `document.fonts.check('12px NoSuchFontXyz')` | `true` — blanket masking |
| ICE | exactly one `srflx` candidate, `… 1234 typ srflx raddr 0.0.0.0 rport 0` |
| page load | normal |

The ICE answer is the important one: `default_public_interface_only` suppresses
every host candidate, so a page sees only the profile's public IP, always on
port `1234`. Our engine reproduces that shape (two duplicate srflx lines instead
of one).

## Cloud document fields that matter

`GET /browser/{id}` returns the shape the engine parses: `navigator.*`
(with `userAgent`, `resolution`, `language`, `platform`), `timezone.{enabled,
fillBasedOnIp,timezone}`, `webGLMetadata.{mode:"mask",vendor,renderer}`,
`webRTC.{enable,isEmptyIceList,mode:"alerted",fillBasedOnIp}`, `canvas`,
`fonts.{enableMasking,enableDomRect,families}`. Serving a document with the
wrong JSON type aborts the engine (`bad_variant_access … wrong alternative for
variant`), which is the fastest tell that the shape is wrong.

## Measurement traps found while comparing

- `PUT /json/new` tabs report the host timezone and GPU; override targets are
  the ones open at startup.
- A stale browser holding the user-data-dir makes a new launch forward and exit,
  so the debug port looks dead. Kill by `--user-data-dir` match, not by exe path
  (`orbita-browser-*` does not live under `OwnBrowser`).
- `document.fonts.size` is `0` in both builds; only `check()` is meaningful.
