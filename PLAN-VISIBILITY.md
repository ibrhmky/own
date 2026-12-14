# Visibility sprint (4 weeks)

SignPath declined on visibility, not quality, and invited a reapplication once
signals exist. This is the sprint to produce them. Items marked **me** run
without you; **you** need an account only you have.

Signals they actually named: stars, forks, contributors, external articles,
independent discussion (Reddit, SO, YouTube), institutional backing, sustained
activity.

## Week 0 — make the repo worth looking at (days 1–3, me)

- [ ] Demo GIF, 20 s, real: MCP creates a profile, starts it, navigates, probes
      the fingerprint, screenshots, stops. Silent, no cursor faking.
- [ ] Six curated screenshots: list, editor, probe report, proxy pool, MCP run,
      diagnostics.
- [ ] README rewritten for a stranger: what it is in one line, why no account,
      the fingerprint table, "how it differs from GoLogin", 60-second quickstart,
      limits up front.
- [ ] `docs/`: architecture, engine model, threat model, troubleshooting.
- [ ] `SECURITY.md`, `SUPPORT.md`, issue/PR templates, `CODE_OF_CONDUCT` link.
- [ ] Ship v0.3.1 with the engine update gate and diagnostics bundle so the
      commit graph and release notes show current work.

## Week 1 — first push (you post, me draft)

| day | action | where | who |
| --- | --- | --- | --- |
| 1 | "own" listing with screenshots, licence, repo link | AlternativeTo | me prepares, **you** submit |
| 1 | PR into 3 awesome lists (selfhosted-ish, rust, privacy) | GitHub | **you** with my patch text |
| 2 | Show-off post | r/rust | **you**, text from me |
| 3 | Show-off post | r/selfhosted | **you** |
| 4 | Post | r/webscraping | **you** |
| 5 | Show HN, weekday morning CET | Hacker News | **you** |
| 6 | Dev.to write-up: "Driving a licensed Chromium engine without an account" | dev.to | me drafts, **you** publish |
| 7 | Reply to every comment and issue within the day | repo + threads | me drafts, **you** post |

## Week 2 — second wave, widen the surface

- [ ] ProductHunt draft (me) + launch (you)
- [ ] Rust users forum and the "Are we game yet" style threads
- [ ] Two short YouTube-style clips: 40 s each, one for MCP, one for fingerprint
      parity (me)
- [ ] Cross-post the dev.to article to IndieHackers and LinkedIn (you)
- [ ] Reach out to 5 anti-detect/scraping newsletters (me: drafts + addresses)

## Week 3 — depth over noise

- [ ] Publish the engine write-up: `ORBITA.md` as a standalone blog post on the
      licence mechanism and the ACL/font discovery (me)
- [ ] Ship v0.4.0 with proxy rotation and templates (me)
- [ ] Answer questions in the threads with real detail, link the code (you post)
- [ ] Open 2 upstream-ish conversations: Camoufox or Dolphin adapter interest,
      Chromium version pinning (me drafts)

## Week 4 — measure and reapply

- [ ] Tally: stars, forks, contributors, external mentions, issue count
- [ ] Reapply to SignPath with the links, the release history and the article
- [ ] If refused again: Certum OSS at EUR 49, or stay unsigned with `run.cmd`

## Gate for reapplying

Do not reapply below these, they asked for real signals:

- 30+ stars and 5+ forks
- 3+ independent mentions (a thread, an article, a video, a list entry)
- 10+ commits spread over the sprint, one release per week
- at least one outside issue or PR

## What stays mine, continuously

everything in Week 0 and the drafts, plus: answering issues with patches,
keeping CI green, cutting the weekly release, and the demo assets refreshed when
the UI changes.

## What only you can do

account-bound posting (Reddit, HN, dev.to, AlternativeTo, ProductHunt),
submitting awesome-list PRs under your identity, and the yes/no on the EUR 49
certificate if the sprint stalls.
