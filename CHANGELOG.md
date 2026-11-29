# Changelog

All notable changes to TokenLab are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Security
- Cross-site and DNS-rebinding guard on every request while bound to loopback: `Host` must be `127.0.0.1`, `localhost` or `[::1]` on the server port (`403 FORBIDDEN_HOST`); `/api/*` and non-GET/HEAD requests with a foreign `Origin` or a cross-site `Sec-Fetch-Site` get `403 FORBIDDEN_ORIGIN`.
- `docs/SECURITY.md` rewritten: threat model, loopback-only binding, token storage, and private reporting through GitHub security advisories (the old `@xlab.dev` addresses are gone from SECURITY and the code of conduct). An issue-template contact link points to the advisory form.
- Maintainer mirror-sync scripts now run only with `TOKENLAB_MIRROR_SCRIPTS=1`; `scripts/`, `mcps/` and `terminals/` are private, untracked paths.
- Internal errors return an opaque id instead of the raw error text.

### Added
- Windows: new `tokenlab ensure [--login] [--port N]` command: idempotent and silent, starts a hidden supervised `serve` only if `/api/health` does not answer, never double-spawns (named mutex), honours `stop.flag`, and restarts a hung server only after 3 failed checks over at least 2 minutes. Decisions go to `autostart.txt`.
- Windows: `autostart on` installs an HKCU Run value (`XLabToken`, now `tokenlab ensure --login`, no wscript) plus a per-user Scheduled Task `TokenLabEnsure` (logon + every minute, hidden, no admin) so the server comes back after a crash, hang or kill. `autostart off` removes both, stops the server and retires the legacy `autostart.vbs` supervisor; `autostart status` reports both. Quit permanently with the tray Quit; uninstall with `tokenlab autostart off`.
- Exit breadcrumbs in `server.txt` (`exit-reason: ...` for console ctrl events, logoff/shutdown and shutdown signals) and an hourly private-bytes / working-set / handle-count line.
- README sections (English and Vietnamese) on the `tokenlab mcp` server and on the security model.
- Windows: `tokenlab setup` installs a stable copy of the exe to `%LOCALAPPDATA%\Programs\tokenlab` when run from a cargo `target` directory; `serve --supervised`; the supervised app runs in a kill-on-close job object.

### Fixed
- Release hygiene: CI installs the web UI with `npm ci` against the tracked `web/package-lock.json`, verifies the UI image assets are tracked, and builds and tests with `--locked`; `.gitignore` no longer hides `web/public` images and agent icons. `run.sh` and `run.bat` build the UI when `web/dist` is missing and propagate failures.
- Full backup downloads use the same compact hour/day usage rollups as Gist instead of serializing the whole raw scan cache.
- Autostart launcher is written as UTF-16 so non-ASCII install paths work; the app runs inside a job object so child processes exit with it.
- Supervisor log rotation and heartbeat semantics reworked (heartbeat starts after the port bind, 600 s missing-heartbeat grace); uninstall no longer writes `stop.flag`.
- Pricing, agent parser and backup/Gist sync corrections (see git history for per-agent detail).

### Changed
- Tray Quit from the default-port server writes `stop.flag`; ad-hoc `serve --port N` instances never touch it, Ctrl+C / SIGTERM / shutdown no longer do, a flag older than the process is ignored, and a hand-started `serve` clears a stale flag.
- Tray hardening: dedicated menu ids, Quit only from a real menu selection, external `WM_CLOSE` ignored, the tray window is recreated (max 3 per hour) if its loop dies, and the false "auto-restart on tray crash" log line is gone.
- The old VBScript supervisor (which could kill a healthy server after resume on a single stale heartbeat) is replaced by `ensure`.
- Documentation: CONTRIBUTING, `rust/README.md` and the docs index now describe the Rust and Astro workspace (Node 22 for the UI build) instead of the old Node CLI; `docs/CHANGELOG.md` points to this single root changelog; stale "TypeScript" and "XLab Token" references removed or marked as historical.
- CI: the version check accepts either `env!("CARGO_PKG_VERSION")` or a literal equal to `rust/Cargo.toml`.
- `rust/Cargo.toml` gains `repository` and `homepage`; the license holder is now "TokenLab contributors".

## [1.0.8] — 2026-11-24

### Fixed
- **Rust build starts instantly**: the HTTP port is bound first and the large scan cache is loaded/merged in the background (API calls wait until ready), and the cache is parsed in parallel. Previously the dashboard was unreachable for 30–100 s on every start.

## [1.0.7] — 2026-10-13

### Fixed
- **LiteLLM cache is now scanned and counted correctly** (the LiteLLM bucket
  reported ~4.50 B cache-read tokens of the ~8.50 B the VPS mirror actually
  served; **47.2 % of all cache was dropped**). Three independent causes, each
  verified against the live mirror and against LiteLLM's own source, are
  documented with file/line citations in `docs/litellm-cache-accounting.md`:
  - **LiteLLM's prompt count includes the cache hit.**
    `litellm/cost_calculator.py` L455-460 states the invariant —
    *"prompt_tokens already INCLUDES cached_tokens"* — and
    `proxy/spend_tracking/spend_tracking_utils.py` L762-765 maps
    `prompt_tokens_details.cached_tokens` onto `cache_read_input_tokens`, which
    the VPS UI exports as the row's `cachedTokens`. TokenLab kept both columns,
    so `totalTokens` counted the hit twice and overstated the prompt by 4.5 B.
    The litellm parser now carves the hit out of the prompt, so
    `inputTokens + cacheReadTokens === promptTokens` exactly.
  - **Overlapping `byModel` views were treated as additive.** The export emits one
    model view twice under different keys with the same `rawModel`, and the day
    cache was compared against only the winning view, so the "remainder" restated
    the other half as an extra `unattributed` row. The old guard against that
    (`remIn > 0 || remOut > 0`) only fired when `byModel` landed exactly on the
    day; it routinely overshoots instead, leaving `remIn` clamped to 0. The
    remainder now carries the real cache remainder.
  - **The high-water guard reverted every fix on the next save.**
    `enforceMonotonicAgentDays` weighed router rollups by
    `inputTokens + outputTokens` only. Carving the hit out of the prompt *moves*
    tokens from one column to the other without changing the day's real usage, so
    a corrected row looked "thinner" than the stale one that still counted the hit
    in both — and the stale row won on request count besides. The weight now
    measures the whole prompt account (`input + cacheRead + output`), and an
    exact-envelope tiebreak prefers the snapshot reporting more cache.
- LiteLLM day rollups no longer invent tokens the source never billed: the parse
  is exactly additive per request, matching LiteLLM's own
  `generic_cost_per_token` decomposition
  (`(prompt − cacheRead − cacheWrite) × input + cacheRead × cacheReadRate + write × writeRate`).
- **Daily rollups no longer have their cache subtracted from their prompt.**
  A LiteLLM day rollup (`usage-daily.json` / `dailySummary` / sqlite daily
  tables) publishes `promptTokens` and `cachedTokens` as two ALREADY-SEPARATE
  buckets, unlike a per-request history row where the cache hit is a subset of
  the prompt. The blanket `input = prompt − cached` split was applied to both, so
  the mirror's 9.03 B rollup prompt tokens were reported as 5.12 B and the
  day-level cache was double-counted. The mirror itself disproves the subset
  reading — 22 of its 73 day blocks carry `cachedTokens > promptTokens` (for
  example 2026-07-29: prompt 228,698,527 / cached 361,695,488). The split is now
  applied only when the row *proves* the inclusive shape: `source` must not be
  the daily-rollup tag and `promptTokens >= cachedTokens` must hold. Ambiguous
  rows are left un-subtracted, because over-counting is acceptable here while
  wrongly discarding 43 % of the input column is not.
- **Every agent that carries cache tokens now reports them to the CACHE $
  column.** `containsCacheField` was only set by three parsers (LiteLLM, Claude
  Code, DSH), so agents that emit cache-read tokens without declaring the cache
  field — Codex (68.1 B), Roo (4.5 B), Devin (2.4 B), Cline (1.3 B), Claude
  (157 M), and others — rendered "— " in the dashboard even though they were
  billed for cache. `extractTokenBuckets` now reports whether the source usage
  object actually carried a cache key (read or write, even a measured zero), and
  each parser propagates that verdict. A row that measured `cache = 0` shows a
  real `$0.00`; a source that never mentioned caching still shows "—".
  Full-scan high-water merges also carry the marker onto retained richer rows,
  so a warm cache cannot restore an older unmarked cache entry.

### Added
- **`cacheBilledTokens` / `cacheFreeTokens`** on every stats bucket, so
  `CACHE $ 0.00` is distinguishable from "cache was never scanned". LiteLLM's
  mirrored models all set `cacheReadPer1M === inputPer1M`, so their cache hits
  carry no discount and bill $0.00 by design — that is now labelled rather than
  looking like a missing scan.
- `docs/litellm-cache-accounting.md` — LiteLLM's exact cache-token and cost
  formula with verbatim source citations, and the mirror's field semantics.
- **Rollup-cache regression tests.** Three new `router-usage` tests pin the
  day-rollup cache split: a rollup whose `cachedTokens > promptTokens` must keep
  its prompt un-abridged, a byModel-with-remainder day must reconcile both
  columns by addition, and a covered rollup row must not have its cache carved
  out. A `usage-fields` test pins that a measured `cache = 0` reports cache while
  an absent cache field stays silent, and `codex` / `opencode` / `hermes` parser
  tests assert the flag is set on cache-bearing rows and left unset on
  content-only estimates.
- **Configurable scan frequency** — Settings → **Scanning** lets you set the
  background scan cadence (1/2/5/10/15/30/60 min), the full all-agent rescan
  interval (1/3/6/12/24 h), and toggle background scanning entirely. Stored as
  `scan.{intervalMinutes,fullIntervalMinutes,periodicEnabled}` in `config.json`
  and applied without a server restart.
- `scanIntervalMinutes` / `scanFullIntervalMinutes` / `scanPeriodicEnabled` /
  `lastScanAt` in `GET /api/health` so the UI shows the resolved cadence.

### Changed
- **Default background scan cadence is now 1 hour for both the light scan and the
  full all-agent pass** (was 5 min light / 6 h full). Scanning walks agent logs on
  disk, so the frequent light pass was the largest recurring CPU/disk cost; both
  values remain configurable in Settings → **Scanning**.
- **Grok session events are now cached per directory.** `parseGrokSession`
  re-derived events from four artifacts on every tick and never scored a hit,
  costing ~3.2s per scan for only 317 events across 109 sessions. Caching the
  derived events — keyed on a stamp of all four artifacts, so an append to any of
  them still invalidates the entry — cuts a warm scan to ~40ms.
- `cachedEventsForFile` accepts an optional caller-supplied `signature`, so a
  parser can cache a product derived from several files instead of one.
- Settings → **Scanning** hint text is now rendered from the server-resolved
  cadence in `GET /api/health`, falling back to `/api/config` rather than to the
  `<select>` DOM. A failed or slow config read used to relabel the saved cadence
  as the default until the next reload.
- Remote mirror sync still runs every minute.
- Settings page decluttered: General and Cost estimation merged into one
  **Preferences** card, the Gist and config-path details moved behind
  disclosures, and row spacing tightened so the page fits one screen. The
  **Rescan** button moved from System to **Scanning**, where it belongs.

## [1.0.6] — 2026-09-13

### Added
- **Live-rate engine** — rewritten rate computation (`live-rate.ts`) with faster
  per-period queries and a period filter index (sorted events + parallel ms
  index for O(log n) range scans).
- **Node engines requirement raised to `>=22.5.0`** — the parser stack reads
  agent state DBs via the built-in `node:sqlite` module (Node 22.5+).
- **Claude Code cache reconciliation** — fresh source rows now replace
  pre-dedupe cache rows (`replaceFreshAgentSourceEvents`), fixing historical
  over-counting from one-id-per-content-block cache versions.
- **openclaw best-of-both parser** — origin snapshot semantics
  (`readGrokUsageSnapshot`, `hadRealUsage` double-count guard, pruned-session
  recovery from `client-state/session-meta.json`) combined with
  `parsePersistedUsage` for legacy `turns[]` usage.json exports;
  `modelFromUsage` now reads `primaryModelId` / `primary_model_id`.
- **Compact full backups** — full exports now use the same compact Gist-style
  rollups (`buildFullBackup` formatVersion 3) instead of raw request rows.
- **Codex cached tokens** — `extractTokenBuckets` reads
  `cached_input_tokens` / `cache_write_input_tokens` fields.
- New test suites: `cache-reconciliation`, `claude-code-parser` (128 tests total).

### Changed
- Dashboard period tab switches are instant via the period index (no re-aggregation).
- Scan-cache load/save and period queries optimized; mid-scan rebuilds are throttled.
- "Recent events" renamed to "Recent requests"; estimated-tilde hidden on model names.
- Router/source-path rollup collapsing runs once at final rebuild instead of per agent.

### Fixed
- openclaw: mono high-water no longer restores residual ghost rows; real usage always
  wins over residual estimates; stable residual ids stop out=0 ghost estimates.
- Claude Code: user/metadata rows can no longer shadow assistant usage rows sharing
  a UUID; nested `cache_creation` reads without double-counting.
- Hermes: snapshot double-count fixed; XLab gateway priced fairly.
- openclaw: null API root no longer crashes the models parser.
- Hour-bucket backup rollup test pinned to a fixed timestamp (was flaky across
  wall-clock minute boundaries).

### Security / Ops
- Gist restore rollups skip already-imported rollup rows from other machines
  (no re-bucketing); machine ids sanitized in export metadata.

## [1.0.5] — 2026-08-16

### Changed
- Period tab switches instant via period index; scan-cache load/save optimization.
- Full agent scan speedups (token estimate, I/O, GC).

## [1.0.3] — 2026-08-06

### Fixed
- Mono high-water Grok residual ghosts; VBS StartServe quoting; anti-kill + GC +
  model double-count fixes.

## [1.0.2] — 2026-08-05

### Added
- openclaw Cloud dashboard usage tracking.

## [1.0.1] — 2026-07-30

### Fixed
- Gateway pricing, snapshot double-count, early stability fixes.

## [1.0.0] — 2026-07-29

### Added
- Initial public release: local-first token usage & cost tracker for AI coding
  agents (Cursor, openclaw, Windsurf, Codex, Claude Code, and more) with localhost
  dashboard, CLI, HTTP API, Gist backup/restore, and pricing engine.
