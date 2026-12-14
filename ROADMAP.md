# Roadmap

Two streams: things we lack that are cheap and ours, and the structural gaps
where a hosted product is ahead. Ordered by value per hour first, then by
dependency. Every item names how it is proven, because "done" here means a
test, a CI job or a reproducible check, not a demo.

Effort is agent-hours unless marked **human**.

## Phase 0 — engine resilience (this week)

The engine is a leased dependency. Everything in this phase reduces the blast
radius of GoLogin changing it.

### 0.1 Engine update gate  (done: check, pin, manifest rewrite, warning on start)
- Read the build GoLogin ships (`orbita-browser-<ver>` on their CDN/installer),
  compare with the pinned hash and version.
- When newer: show version, size, hash, and an explicit "download and pin"
  action that re-hashes through `pack` logic instead of trusting the download.
- When the running engine mismatches the manifest: banner with "re-pin" and
  "open issue" instead of the current stderr-only warning.
- Files: `engine_orbita.rs` (version probe, pin store), app banner, `own engine check`.
- Prove: unit test for the comparison, manual run against a forged newer
  manifest, MCP tool `own_engine_status` reporting `update_available`.
- Effort: 4h. Risk: their CDN layout may change — fall back to checking the
  official installer's version resource.

### 0.2 Diagnostics bundle  (done: own diag, Diagnose button, own_diag, redactor)
- One action writes a zip: app/engine versions, manifest verdict, last 200
  activity lines, tail of `chrome_debug.log`, `chrome://crashes` copy, profile
  fingerprint dump, proxy state with credentials redacted.
- `own diag <id>` + UI button + MCP tool; never includes cookies.
- Prove: bundle opened in a test asserting sections exist and no token string.
- Effort: 3h.

### 0.3 Session recording  (done: screencast + fallback, cli/app/api/mcp, caps)
- Reuse the screencast frames in `stream.rs`: write JPEG frames to
  `profiles/<id>/rec/<ts>/` at 1 fps with a `manifest.json`.
- Start/stop via API, MCP (`own_record_start/stop`), and a UI toggle; cap by
  minutes and disk.
- Prove: 10 s recording produces ≥8 files and a manifest; playback check by
  mtime ordering.
- Effort: 4h.

### 0.4 Error surface  (done: one-line status, copyable chain, dismiss)
- Replace raw `anyhow` chains in the UI with a short message plus a copyable
  detail block; keep the chain for the log.
- Prove: forced failure (missing engine) shows the short text and the detail
  contains the chain.
- Effort: 2h.

## Phase 1 — operational quality (2–3 weeks)

### 1.1 Proxy rotation and health  (done: modes, tls preference, budget, sweep)
- Per-profile mode: `off | per-session | sticky(ttl)`; on rotation pick the
  best healthy entry for the profile's country and log the switch.
- Background health sweep with backoff; auto-refresh the pool on a schedule and
  when healthy stock for a country drops below a floor.
- Budget windows: daily/monthly seconds, enforced in `proxy_pool.rs`.
- Prove: tests for rotation choice and budget refusal; 30-minute soak with a
  live pool reporting rotations and a refresh.
- Effort: 10h. Depends on 0.2 for evidence.

### 1.2 Templates and bulk regeneration  (done: tmpl save/list/new/apply, mcp, ui)
- Save a profile as template (fingerprint, not identity); instantiate N with
  per-instance seed drift (UA build, canvas seed, fonts subset, screen).
- CLI `own tmpl new/apply`, MCP, UI; CSV column to pick a template.
- Prove: 20 instances differ in the drifted fields and share the pinned ones.
- Effort: 8h.

### 1.3 Vault with DPAPI  (done: vault.bin, migration, cli + editor)
- Encrypt `vault.txt` per user with `CryptProtectData`; migrate existing plain
  files on first read; never decrypt into logs.
- Prove: file is unreadable as text, round-trip test, migration test.
- Effort: 4h.

### 1.4 Crash capture  (done: report, crashed state, activity)
- Detect renderer/browser exit codes, keep the crashpad dump path, surface
  "crashed" state with the diagnostics action.
- Prove: forced `chrome://crash` marks the profile and links a dump.
- Effort: 3h.

## Phase 2 — parity conveniences (month)

### 2.1 Cloud-lite sync  (done: syncdir set/now, tombstones, periodic)
- Scheduled push/pull to a user-chosen folder (network share, Syncthing, Drive
  mount) with conflict rules: newest wins per profile, deletions tombstoned.
- Prove: two stores, one share, edits on both converge; tombstone test.
- Effort: 10h.

### 2.2 Extensions by store ID  (done: crx unpack, attach, mcp)
- Install by Chrome Web Store ID: resolve metadata, fetch the CRX, unpack into
  the library, map to the profile's extension list.
- Prove: known ID installs and loads at launch; bad ID fails cleanly.
- Effort: 6h.

### 2.3 i18n scaffolding  (done: lang files, tr wired, fallback)
- Extract UI strings to `lang/en.json`, add `tr.json`; keep the existing five
  planned locales as stubs, fall back to English.
- Prove: switching locale changes labels; missing key falls back.
- Effort: 8h (mostly mechanical).

### 2.4 macOS/Linux builds  (done in CI: builds + tests green on ubuntu, macos, windows; GUI and engine still Windows-only by construct)
- **human**: one machine each. Fix `cfg` branches in `sys.rs`, engine discovery
  paths, and the installer story (no SmartScreen there, so shell script).
- Prove: a profile starts and the fingerprint probe matches on both.
- Effort: 12h + hardware.

## Phase 3 — structural gaps

### 3.1 Engine breadth, in three steps
1. **Multi-version support**: keep up to three pinned builds, per-profile engine
   pin, and fall back to the newest good build on launch failure. (8h)
2. **Shim depth** (already present in inject.rs: screen colour/pixel depth, navigator.connection, WebGPU adapter info, enumerateDevices shapes, canvas/audio/rect noise; a codec table remains optional) —
   codec lists, `screen.colorDepth`, `navigator.connection`, WebGPU adapter
   fields, media device names/IDs from the profile. (12h)
3. **Own build**: only if the leased engine breaks twice in a quarter. Cost is
   real: depot_tools, 60–100 GB, hours per build, per-release rebase. Decision
   gate written into `PATCHES.md`. (**human** decision, days of machine time)

### 3.2 Proxy product
- Done: health-sweep outcomes feed a score (TLS first, then latency minus past
  failures), rotation and best_for rank by it, and countries under three healthy
  entries are topped up.
- Later **human**: decide on a metered vendor; `proxy.rs` already speaks
  user:pass upstreams so the swap is contained.
- Effort: 8h now.

### 3.3 Cloud and teams (decision-dependent)
- Done: roles/tokens/PIN locally; every /api call now writes an activity line
  with the resolved role and method/path.
- If a backend is ever funded: profiles + sync + invites are the first slice;
  billing, mobile and hosted browsers come after. **human** decision, not
  scheduled here.

### 3.4 Distribution finish
- Signing: waiting on SignPath approval; wire `SIGNPATH_*` when it lands, sign
  binaries first and build the installer payload from signed files.
- Update check done: own update compares the running version with the latest
  GitHub release and prints the link. Download+swap and rollback stay after signing.
- **human**: certificate or store listing if SignPath is refused.

## Order and dependencies

```
0.1 → 0.2 → (0.3, 0.4)
0.2 → 1.1 → 3.2
1.2, 1.3, 1.4 independent
2.1 → 2.2 → 2.3
3.1.1 after 0.1; 3.1.3 is a decision, not a sprint
3.4 after SignPath
```

## Non-goals for now

- hosted browser streaming at scale, billing, mobile app
- a Chromium fork before the leased engine fails twice
- 20-language localisation; five locales and fallback is enough

## Definition of done for every item

test or CI check landed · documented in README or a `docs/` page · exposed in UI
and MCP where it makes sense · activity entry where it changes state · no new
untested dependency.
