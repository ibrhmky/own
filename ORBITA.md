# Orbita licence: how it is defeated

The engine is a Chromium fork behind `gologin/license/`. It refuses to start
standalone (`exit 403`, `orbita.config not found`), but the check is a
client-side handshake with a **server that can be replaced locally**. No patched
binary, no account, no GoLogin app.

## Gate

`license.cc:47` aborts unless `orbita.config` exists in the user-data-dir. The
file only has to exist (`{}` is enough); the browser deletes it on start, so it
must be rewritten before every launch.

The token comes from `--gologin-run-token`, `--gologin-profile-token`, or the
`gologin.profile_token` pref. `jwt_validator.cc:50` admits the check:

```
Signature verification passed (not implemented, always true)
```

so any HS256-shaped token with a future `exp` passes. Only the structure and
`exp` are read.

## Exchange (`secure_auth.cc`)

`api_domain` is read from the `gologin.api_domain` pref and validated with

```
^https?://([a-zA-Z0-9]([a-zA-Z0-9\-]{0,61}[a-zA-Z0-9])?\.)+[a-zA-Z]{2,}(:\d+)?$
```

which **rejects** `http://127.0.0.1:…` and `http://localhost:…` — the bare label
has no dotted name and no alphabetic TLD, so the value is discarded and the real
`api.gologin.com` is used. A name with a dot is required.

With a valid domain the browser does a X25519 `crypto_box` handshake:

1. `POST /browser/features/{profileId}/profile-params-session-token`
   `{"machineId": "<sha256>", "pubKey": "<32 bytes hex>"}`, `Authorization: Bearer <token>`
2. The answer must be `{"message", "nonce", "passkey_key", "token"}`, hex
   encoded, where `message` is `crypto_box(plaintext, nonce, clientPub, serverSec)`
   and the new `token` carries the **server public key in its `pubKey` claim**.
   `jwt_validator` extracts it, decodes it to 32 bytes and installs it as the
   session peer (`Converted to bytes` → `Failed to set server public key`).
3. The browser then sends `{"message": cb("Hello from Orbita")}` to
   `/profile-params-for-orbita`, and `{"message": cb("passkey_key")}` plus an
   ordinary params request to the literal endpoint
   `/browser/features/{id}/<new_beautiful_endpoint>`.
4. That reply carries `passkey_key` and the profile document; the document is
   parsed into the engine's typed profile, so it must be the **cloud schema**
   (`navigator`, `timezone`, `webGLMetadata`, `canvas`, `webRTC`, …), never the
   flat pref names. Wrong types abort with
   `bad_variant_access was thrown in -fno-exceptions mode`.

`own/src/engine_orbita.rs` implements the server. Both message and nonce travel
hex encoded, not base64.

## What the output must look like

Serving `{}` is accepted but leaves the engine on host defaults. The real
document is produced by `engine_gologin::apply` — the same mapping the cloud
path uses — and it makes the profile behave like a licensed one.

## Switches the manager passes and we were missing

From an intercepted manager launch:

```
--webrtc-ip-handling-policy=default_public_interface_only
--font-masking-mode=1
--disable-encryption
--host-resolver-rules="MAP * 0.0.0.0 , EXCLUDE api.gologin.com , EXCLUDE <more>"
--component-updater=fast-update,initial-delay=0.1
--donut-pie=undefined
```

`--webrtc-ip-handling-policy` is the actual WebRTC mechanism: it suppresses host
candidates and publishes an `srflx` with the profile IP (port 1234), which is
exactly what a licensed run returns. The resolver rule resolves everything to
`0.0.0.0` except the listed hosts and therefore only works behind a proxy, which
resolves names itself; our licence host has to be excluded too.

## Measurement traps

Overrides are installed on the targets that exist at startup. `PUT /json/new`
tabs report `navigator.platform` from the served document but fall back to the
host timezone and GPU, so probing a fresh tab makes a working profile look
broken. Probe the launched page.
## Three prefs that silently decide whether anything works

- `gologin.network.enable` — the engine starts its **network service** process only
  when this is set. With it false every request (even to `127.0.0.1`) fails with
  `Failed to fetch` and pages land on `chrome-error://`. It used to be written as
  "a proxy is configured"; that is wrong, it is now always true.
- `gologin.userAgent` — the engine derives the emulated OS from it. Empty means
  "not Windows": timezone and GPU overrides are then skipped and the host values
  leak through. It must be a real Chrome UA, not `""`.
- no proxy at launch — the engine installs an **empty proxy** and every request
  dies. Pass `--no-proxy-server` when the profile has none.

A dead proxy is just as bad, so a launch first fetches
`http://gstatic.com/generate_204` through it and falls back to a direct
connection (logged to the activity feed) when it does not answer.

- `--host-resolver-rules=MAP * 0.0.0.0` also rewrites the **proxy host** to
  `0.0.0.0`; the proxy host (and `127.0.0.1`/`localhost`) must be added as
  `EXCLUDE` rules or every page fails with `ERR_PROXY_CONNECTION_FAILED`.
- Chrome pref names are hierarchical: `gologin.timezone.id` must be written as
  `gologin: { timezone: { id: ... } }`, not as a literal dotted key, or the
  timezone override is silently ignored and the host zone leaks through. The
  licence document also needs `navigator.userAgent` (real Chrome UA) for the
  engine's emulated-OS gate to enable timezone/GPU overrides.

- Avoid replacing Navigator/Canvas/WebGL APIs with plain JS getters: their
  `Function.prototype.toString()` leaks `() => v` and Google's bot check turns
  suspicious. Orbita patches those natively from prefs; only WebGL identity is
  patched in JS, with a native-looking `toString` marker.
- Do not hold a devtools connection on the page for preloads: Cloudflare
  Turnstile's console-based probe detects an attached CDP session and its
  challenge hangs. Orbita gets its WebGL identity from a generated MAIN-world
  content-script extension (`own-preload/`), which also survives new tabs and
  navigation without devtools attached.

## Font masking

`--font-masking-mode=1` plus `fonts.enableMasking` and the profile's
`fonts.families` makes `document.fonts.check()` answer only for listed families:
an installed-but-unlisted face reports `false`. (GoLogin's own build answers
`true` for everything; both hide the real inventory.)
## Companion files

- `ORBITA-CODE.md` — the annotated `secure_auth.cc` blocks (addresses, claim name, 32-byte check, regex).
- `ORBITA-BASELINE.md` — what a manager-launched run does, used as the yardstick.


## Host quirks that break the engine (and their fixes)

- **Sandbox vs ACL.** A GoLogin-installed tree often lacks the `Users` and
  `ALL APPLICATION PACKAGES` read ACEs that stock Chrome carries, so renderers
  die with `Sandbox cannot access executable … Access is denied (0x5)`, subresources
  fail (unstyled pages) and Google returns `STATUS_BREAKPOINT`. `own` grants both
  recursively on first use, marked by `.own-acl`.
- **Zombie restore.** A crashed renderer is restored by `--restore-last-session`
  as a target that never answers CDP. The engine path now deletes
  `Default/Sessions|Current *|Last *` before every launch.
- **Attach ownership.** `own` attaches for emulation; on the engine path it
  detaches and drops the socket afterwards so the page is left to the user.
  Fixed: the launcher now waits for Page.loadEventFired (bounded 15 s) before releasing the session, so a client attaching right after a navigation gets an answer instead of hanging.

