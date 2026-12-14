# Third-party notice

`own` is a manager around a Chromium fork. The split:

## Our code (MIT)

Everything in `src/`, the profile/fingerprint schema, the local licence server,
the launcher, the app UI, the MCP server, the packaging. See `LICENSE`.

## The engine (not ours)

`engine/orbita-browser-<ver>/` is an unmodified **Orbita** build — Chromium 158
plus patches by Gologin LLC, distributed with their desktop client.

- Chromium is BSD-3-Clause, © The Chromium Authors.
- The Orbita patches and the compiled build belong to Gologin LLC.
- Gologin's terms grant a limited, non-transferable right of *use* and claim IP
  ownership; they do not explicitly grant redistribution. Shipping the build
  alongside this manager is therefore the grey part of the package. If that ever
  becomes a problem, remove `engine/` and install GoLogin once — `own` picks the
  binary up from `%USERPROFILE%\.gologin\browser` without any other change.

## How the engine is driven

The engine is unmodified on disk. It is started with a licence server on
loopback that answers its key exchange (`ORBITA.md`), pref-driven
configuration, and a pinned hash manifest (`engine/engine.sha256`) so a swapped
build is visible. No GoLogin account, app or service is needed at runtime.
