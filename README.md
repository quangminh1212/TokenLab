# TokenLab

[English](README.md) | [Tiếng Việt](README.vi.md)

![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)
![Version](https://img.shields.io/badge/version-1.0.8-informational.svg)
![Rust](https://img.shields.io/badge/built%20with-Rust-orange.svg)

**A local-first tracker for token usage and estimated cost across the AI coding agents on your machine.**

TokenLab is a single Rust binary with an embedded Astro dashboard. It reads the usage logs that your AI coding agents already write to disk, normalizes them into one schema, estimates cost from model prices, and serves the result on `http://127.0.0.1:3737`. It has a CLI and a JSON HTTP API too.

TokenLab does not inject into agent processes and does not call vendor billing APIs. It only reads local files. Costs are estimates, not billing.

## Table of contents

- [Features](#features)
- [Quick start](#quick-start)
- [Supported agents](#supported-agents)
- [How costs are estimated](#how-costs-are-estimated)
- [CLI reference](#cli-reference)
- [Configuration](#configuration)
- [Data locations and privacy](#data-locations-and-privacy)
- [MCP server](#mcp-server)
- [Security model](#security-model)
- [HTTP API](#http-api)
- [Dashboard](#dashboard)
- [Architecture](#architecture)
- [Development](#development)
- [Contributing](#contributing)
- [Troubleshooting](#troubleshooting)
- [FAQ](#faq)
- [License](#license)

## Features

- Tracks input, output, cache-read and cache-write tokens per request, with estimated cost.
- Supports 52 registered agents (coding CLIs, IDE extensions, and router/proxy gateways). See [Supported agents](#supported-agents).
- Breaks usage down by agent, model, day and hour, over Today, 24h, 7d, 30d and All time.
- Pricing: a bundled rate table, the OpenRouter live model catalog, and your own custom rates.
- Dashboard (Dashboard, Agents, Models, Settings pages) embedded in the binary. Live updates over server-sent events.
- CLI commands for stats, cost, scan, agent detection and backup.
- Incremental scanning: unchanged files are skipped through a per-file fingerprint index, and a binary snapshot speeds up boot.
- Optional backup and multi-machine merge through a GitHub Gist you own.
- Windows extras: system tray icon, login autostart with a per-user scheduled task that restarts the server if it dies, and a Desktop shortcut.
- Runs on Windows, macOS and Linux.

## Quick start

There are no prebuilt binaries or package-manager packages yet. Build from source.

### Prerequisites

- Rust (stable toolchain) and a C compiler (SQLite is bundled and compiled from source).
- Node.js 22 or newer and npm, to build the web UI. CI uses Node 22.

### Build and run

```bash
git clone https://github.com/quangminh1212/TokenLab.git
cd TokenLab/rust
cargo build --release        # also builds the Astro UI in ../web and embeds it
./target/release/tokenlab serve --open
```

On Windows the binary is `rust\target\release\tokenlab.exe`. Open `http://127.0.0.1:3737` if the browser does not open by itself.

`rust/build.rs` builds the UI for release builds only. Debug builds, `cargo check` and `cargo test` do not touch Node. If the UI is missing from the binary, it serves the API only. See [Development](#development) for the build switches.

### Launcher scripts

`run.bat` (Windows) and `run.sh` (macOS/Linux) run `cargo run --release -- serve` and need Rust installed. If `web/dist` is missing they first run `npm ci && npm run build` (needs Node 22).

### Run at login (Windows)

Autostart registers the executable path. When you run a binary from a cargo `target` directory, `tokenlab setup` first installs a copy to `%LOCALAPPDATA%\Programs\tokenlab\` and registers that one, so rebuilding does not break the login entry. If you use a binary from elsewhere, keep it at a stable path. Then:

```bash
tokenlab setup
```

`setup` registers login autostart, creates a Desktop shortcut and starts the dashboard if it is not already running. Use `--no-autostart`, `--no-desktop` or `--no-serve` to skip any of those steps. Autostart is implemented on Windows only. On Linux and macOS, `setup` creates a best-effort desktop launcher (`tokenlab.desktop` or a `.command` file) but does not register a login item.

### A first look from the CLI

```bash
tokenlab doctors                          # which agents were found
tokenlab stats --since 7d --by model      # tokens and cost
tokenlab cost                             # cost report (default: last 30 days)
```

## Supported agents

`tokenlab doctors` lists every agent with a status: `OK` (detected and enabled), `PATH` (detected but not enabled) or `--` (not detected). An agent is skipped during scans if none of its data directories exist.

Registered agents (52):

| Group | Agents |
|---|---|
| Agents with dedicated parsers | Claude Code, OpenAI Codex, Cursor, Windsurf, Grok (xAI), Gemini CLI, OpenCode, DeepSeek Harness (`dsh`), Hermes Agent, OpenClaw (also clawdbot, moltbot, moldbot), Antigravity, Devin, QwenCoder Cloud |
| Router and proxy gateways | 9Router, RouterLab (id `routerlab`), LiteLLM |
| Generic JSONL parser | Aider, Amazon Q, Amp, Blackbox AI, Cline, CodeBuddy, Codebuff, CodeWhale, Command Code, Continue.dev, GitHub Copilot, Crush, Factory Droid, Forge, Gajae-Code, Goose, iFlow, Jcode, JetBrains Junie, Kilo Code, Kimi CLI, Kiro, MiMo Code, Mux, Ollama, Open Code Review, Pi / Oh My Pi, Qoder, Qwen CLI, Roo Code, Trae, Void, Warp AI, WorkBuddy, ZCode, Zed Agent |

Notes on accuracy:

- **Claude Code** is read from `<root>/projects/**/*.jsonl` and `<root>/transcripts/**/*.jsonl`, where the root is `$CLAUDE_CONFIG_DIR`, each entry of `$CLAUDE_CONFIG_DIRS`, `~/.claude` or `~/.config/claude`.
- **Codex** is read from rollout JSONL files and state SQLite databases under `$CODEX_HOME` or `~/.codex`, among other locations.
- **Windsurf** stores chats encrypted. TokenLab decrypts them with a key embedded in the Windsurf language server. If decryption fails, usage is estimated from size and marked as estimated.
- **Antigravity**: the proxy database has real counts. IDE transcripts and conversation databases have no token counters, so their tokens are estimated from text (about 4 characters per token).
- **Grok** prefers recorded usage counters. It falls back to a chat-text estimate only when no counters exist.
- **Generic JSONL agents** only produce events when their logs contain explicit token counts. Rows without recognised token fields are skipped. Not every agent's log format has been confirmed to carry counters, so some detected agents may show no usage.
- **Router sources** (9Router, RouterLab, LiteLLM) read local files such as `usage.json`, `db.json`, `usage-history.jsonl`, SQLite databases and daily rollups. TokenLab reads these from the agent's own data directory or from mirror files under `<data dir>/mirrors/<agent>`. Nothing in the agent modules fetches a remote server. How mirror files get there is up to you (or to the maintainer-specific scripts described in [Data locations and privacy](#data-locations-and-privacy)).
- **QwenCoder Cloud** reads mirror files of the `qwencoder.cloud` dashboard. Its events are always marked estimated.

Agent data directories follow each platform's conventions: `%APPDATA%` and `%LOCALAPPDATA%` on Windows, `~/Library/Application Support` on macOS, and `$XDG_CONFIG_HOME`/`$XDG_DATA_HOME` (defaulting to `~/.config` and `~/.local/share`) on Linux, plus the agent's own dot-directory in your home folder. VS Code-based agents are looked up in the global storage of Code, Code - Insiders, Code - OSS, VSCodium, Cursor, Windsurf, Trae, Void and Antigravity.

Some agents have a directory override environment variable (see [Environment variables](#environment-variables)).

When OpenClaw and Hermes record the same request, TokenLab keeps the Hermes row (it carries the cache split) and drops the OpenClaw duplicate.

## How costs are estimated

Cost = (input tokens x input rate + output tokens x output rate + cache-read tokens x cache-read rate + cache-write tokens x cache-write rate) / 1,000,000. Rates are USD per 1M tokens. If a cache rate is missing, cache read defaults to 10% of the input rate and cache write to 125%.

Rate lookup order for each model:

1. **Custom rate** you set (Models page, `pricing.customRates` in config, or `PUT /api/pricing`).
2. **OpenRouter live catalog**, fetched from `https://openrouter.ai/api/v1/models`. If OpenRouter lists a model at $0 in and out but the bundled table has a positive rate, the bundled rate is used and the event is flagged estimated.
3. **Bundled table** (126 entries, compiled into the binary).
4. **Default** rate of $3 input / $15 output / $0.30 cache read / $3.75 cache write per 1M tokens. Events priced this way get the status `UnknownModel`.

Other behaviour:

- Model names are normalized and matched through aliases, exact keys, the longest contained key, and family heuristics (for example, a `claude` + `sonnet` name maps to `claude-sonnet-4`).
- xAI models with a 200,000-token long-context threshold double all rates when the prompt reaches it.
- **Router-reported cost.** `pricing.preferRouterCost` (default `true`) uses the cost reported by a gateway (9Router, RouterLab, LiteLLM) when it is positive. A router cost of $0 is never locked in when the table has a rate. If the gateway cost is more than 5% below what the bundled rate implies, the event is flagged as a cost-parity gap and keeps the gateway figure.
- Pricing status per event is `Priced`, `Estimated`, `UnknownModel` or `ZeroRate`.
- When the bundled rates change (the rates version is 11), TokenLab reprices the whole scan cache once on the next start.
- Agents that record no counters are estimated at roughly 4 characters per token.
- Currency comes from `pricing.currency` (default `USD`). TokenLab does not convert currencies. It only labels the amounts.

Results can differ from provider invoices.

## CLI reference

Flags are written `--flag value`. The `--flag=value` form is not supported. With no arguments, `--help`, `-h` or `help`, TokenLab prints help and exits 0. `--version`, `-v` or `version` prints the version.

```text
tokenlab serve [--host 127.0.0.1] [--port 3737] [--no-ui] [--open] [--no-tray]
tokenlab setup [--open] [--no-autostart] [--no-desktop] [--no-serve] [--json]
tokenlab stats [--since 24h|7d|30d] [--by agent|model|day] [--sort tokens|cost] [--json]
tokenlab cost  [--since 30d] [--json]
tokenlab scan  [--json]
tokenlab doctors [--json]            (alias: doctor)
tokenlab autostart [on|off|status] [--json]
tokenlab backup upload   [--token <token>] [--gist <id>] [--public] [--save-token] [--json]
tokenlab backup download [--token <token>] [--gist <id>] [--json]
tokenlab backup status   [--json]
tokenlab --version | --help
```

There are no `start`, `stop`, `open` or `update` commands. To open the browser use `serve --open`. To stop the server press Ctrl+C or use the tray "Quit" item.

An unknown command prints `Unknown command: X` to stderr, then the help text to stdout, and exits 1. `setup` also accepts a hidden `--from-postinstall` flag (terse output, exit 0 on a bad port) that is not meant for manual use.

### `serve`

Starts the API and dashboard.

- `--host` (default `127.0.0.1`), `--port` (default `3737`; a non-integer or a value outside 0 to 65535 is an error; 0 or a non-numeric value is ignored, so `TOKENLAB_PORT` and then `3737` apply).
- `--no-ui` serves the API only and implies no tray.
- `--open` opens the browser (only when the UI is enabled).
- `--no-tray` disables the tray icon (Windows only feature).
- If the port is busy at start, binding retries 40 times at 150 ms intervals (about 6 seconds).
- On start it prints the version, the API URL (`/api/health`) and the UI URL.
- It writes a log to `server.txt` (see [Data locations](#data-locations-and-privacy)).

### `setup`

Enables Windows login autostart, creates a Desktop shortcut and starts the dashboard if it is not already running. Also accepts `--host` and `--port`. It checks for a running server through `/api/health`. Exit code is 0 on success and 1 otherwise. With `--json` it prints `ok`, `message`, `serverRunning`, `serverStarted`, `autostartEnabled`, `desktopShortcut`, `url` and `detail`.

### `stats`

Aggregates usage from the scan cache, imported events and a fresh scan, so CLI totals match the dashboard.

- `--since` and `--until` set the period. The help shows `24h`, `7d` and `30d`.
- `--by` groups by `agent` (default), `model` or `day`. An unrecognised value falls back to hourly buckets.
- `--sort` is `cost` (default) or `tokens`.
- Output has a `TOTAL` line (tokens, input, output, cost, events), then one row per group.

### `cost`

`--since` defaults to `30d` (the old help text said `7d`). Also accepts `--until`. Prints the estimated total, a per-agent breakdown with share percentages, and the top 15 models.

### `scan`

Runs a scan and prints `Scanned N events in Xms`. With `--json`: `ok`, `eventsIngested`, `durationMs`.

### `doctors`

Per-agent detection report: `[OK ]`, `[PATH]` or `[ -- ]`, label, event count and path. With `--json`: `platform`, `arch`, `node` (always `"rust"`) and `agents`.

### `autostart`

`on` (aliases `enable`, `install`), `off` (aliases `disable`, `uninstall`, `remove`) and `status` (alias `show`, the default). Windows only: other platforms report status only. `on` registers two things: an HKCU Run value `XLabToken` that runs `tokenlab ensure --login` at login, and a per-user Scheduled Task `TokenLabEnsure` (logon trigger, repeats every minute, hidden, no admin) that runs `tokenlab ensure`. `off` removes both, writes `stop.flag`, stops the server and removes the legacy `autostart.vbs` supervisor of older installs. `status` reports both. If the task cannot be created, the Run key still works and the failure is logged to `autostart.txt`.

To quit permanently (until next login), use the tray **Quit**: it writes `stop.flag` and `ensure` then does nothing. To uninstall everything, run `tokenlab autostart off`.

### `ensure`

`tokenlab ensure [--login] [--port N]` starts the server only if it is not already answering `/api/health`. It is idempotent, silent and cheap, and is what login and the scheduled task run. It does nothing while `stop.flag` exists (`--login` first deletes a stale one), waits up to 150 s for a server that is still booting, and kills and restarts a server only after 3 failed health checks over at least 2 minutes. Decisions are logged to `autostart.txt`.

### `backup`

See [Backup to a GitHub Gist](#backup-to-a-github-gist).

## Configuration

`config.json` lives in the data directory (see below) unless `TOKENLAB_CONFIG` points elsewhere. Keys are camelCase. Unknown keys are preserved. Writes are atomic. You can edit it from the Settings page or through `PUT /api/config`.

| Key | Meaning | Default |
|---|---|---|
| `timezone` | IANA zone, `"local"` or `"UTC"`. Sets where "Today" starts. On a machine whose offset is not UTC, a stored `"UTC"` is rewritten to `"local"` unless `TOKENLAB_FORCE_UTC=1`. | `"local"` |
| `pricing.currency` | Currency label for costs | `"USD"` |
| `pricing.preferRouterCost` | Use gateway-reported cost when positive | `true` |
| `pricing.customRates` | Map of model name to `{inputPer1M, outputPer1M, cacheReadPer1M?, cacheWritePer1M?}` | none |
| `scan.periodicEnabled` | Run background scans. A manual rescan still works when off. | `true` |
| `scan.intervalMinutes` | Light scan interval, 1 to 60 | `60` |
| `scan.fullIntervalMinutes` | Full scan interval, 5 to 1440 | `60` |
| `rateLimit.windows`, `rateLimit.models`, `rateLimit.flag.*` | Request-rate guard and automated-cadence flagging (aimed at LiteLLM traffic) | see Settings page |
| `backup.autoDaily` | Daily Gist auto-backup (only runs once a Gist ID and a token exist) | `true` |
| `backup.gistId`, `backup.gistUrl`, `backup.lastBackupAt` | Gist link state | none |
| `backup.githubToken` | GitHub token, stored in plaintext if you choose to save it | none |

`host` and `port` also exist in `config.json` but are not used at startup. Set the bind address with `--host`/`--port` or the environment variables.

### Environment variables

| Variable | Effect |
|---|---|
| `TOKENLAB_HOST` | Default bind host (serve and setup). Precedence: flag, variable, `127.0.0.1`. |
| `TOKENLAB_PORT` | Default port. Precedence: flag, variable, `3737`. |
| `TOKENLAB_NO_UI=1` | API only |
| `TOKENLAB_OPEN=1` | Open the browser on `serve` |
| `TOKENLAB_NO_TRAY=1` | Disable the tray |
| `TOKENLAB_MIRROR_SCRIPTS=1` | Opt in to running the maintainer mirror-sync scripts (off by default) |
| `TOKENLAB_DATA_DIR` | Data directory override. `XLAB_TOKEN_DATA_DIR` is a legacy alias. |
| `TOKENLAB_CONFIG` | Path of `config.json` |
| `TOKENLAB_OPENROUTER_CACHE` | Path of the OpenRouter model cache |
| `TOKENLAB_FORCE_UTC=1` | Force UTC |
| `TOKENLAB_NO_SNAPSHOT` | Disable the binary boot snapshot (any non-empty value) |
| `TOKENLAB_TRACE=1` | Phase logging |
| `TOKENLAB_RATE_LIMIT_WINDOWS`, `TOKENLAB_RATE_LIMIT_MODELS` | Rate-guard overrides |
| `XLAB_GITHUB_TOKEN`, `GITHUB_TOKEN` | GitHub token for backup |
| `XLAB_MACHINE_ID` | Machine id used in multi-machine backups. Falls back to `COMPUTERNAME`, `HOSTNAME`, then the OS hostname. |
| `TOKENLAB_ANTIGRAVITY_DIR`, `TOKENLAB_LITELLM_DIR`, `TOKENLAB_9ROUTER_DIR`, `TOKENLAB_QWENCODER_DIR`, `TOKENLAB_XLABROUTER_DIR`, `TOKENLAB_ROUTERLAB_DIR` | Agent data directory overrides. RouterLab also reads `XLABROUTER_HOME`, `XLAB_ROUTER_HOME`, `ROUTERLAB_HOME`, `XLABROUTER_DATA_DIR` and `ROUTERLAB_DATA_DIR`. |

Build-time variables are listed under [Development](#development).

## Data locations and privacy

### What TokenLab stores

A usage event holds only metadata: id, agent, model, timestamp, token counts (input, output, cache read, cache write, total), estimated cost, currency, pricing status, workspace path, source file path, request count and a few flags. No field holds prompt or response text.

### Where files go

The data directory is `$TOKENLAB_DATA_DIR`, else `<app data>/tokenlab`, where the app data directory is:

| OS | Default data directory |
|---|---|
| Windows | `%APPDATA%\tokenlab` |
| macOS | `~/Library/Application Support/tokenlab` |
| Linux | `$XDG_CONFIG_HOME/tokenlab` or `~/.config/tokenlab` |

Files in it: `config.json`, `scan-cache.json`, `scan-cache.snap` (binary boot snapshot), `scan-cache.json.bak`, `scan-cache.archive.json`, `imported-events.json`, `openrouter-models.json` and `mirrors/`. Data from the former "XLab Token" name (`<app data>/xlab-token`) is migrated once on start.

Log files (`server.txt`, `backup.txt`, `autostart.txt`) go to `%LOCALAPPDATA%\tokenlab` on Windows, falling back to `%APPDATA%`, then to `<current directory>/tokenlab`. On macOS and Linux those variables are normally unset, so these logs end up under `<current directory>/tokenlab`. Logs rotate to `<name>.1` above 1 MiB.

Runtime files (`stop.flag`, `heartbeat.txt`, `crash.txt`, `ensure-state.txt`, and the generated `desktop-launch.vbs`) use the local app data directory instead: `%LOCALAPPDATA%\tokenlab` on Windows, `~/Library/Application Support/tokenlab` on macOS, and `$XDG_DATA_HOME/tokenlab` or `~/.local/share/tokenlab` on Linux.

To remove all TokenLab data, stop the server, run `tokenlab autostart off`, and delete the data directory.

### Network activity

TokenLab uses one HTTP client (`reqwest` with rustls). I found no analytics, telemetry or update check in the code. These are the only outbound calls:

| Call | When | What is sent |
|---|---|---|
| `GET https://openrouter.ai/api/v1/models` | At start, on `POST /api/models/refresh`, and when the Models page needs a fresh catalog. Cached 12 hours on disk with a stale fallback. | No body. No API key. Headers `Accept` and `User-Agent: tokenlab`. |
| GitHub Gist API (`https://api.github.com/gists`) | Only when you run a Gist backup or restore, or daily auto-backup is active | The backup JSON, with your token in an `Authorization` header |
| `GET http://<host>:<port>/api/health` | `tokenlab setup` checks for a running server | Loopback only |

There is no setting to turn off the OpenRouter fetch. TokenLab works offline from the cache and the bundled table; to block the request, block the network.

### Maintainer sync scripts (read before running from a checkout)

Python helper scripts for the maintainer's own servers (`scripts/sync-vps-mirrors.py`, `scripts/sync-ubuntu-usage.py` and others) live in a private, untracked `scripts/` directory and are not part of the public repository. The server only looks for and runs such scripts (through `python`, at boot and on timers) when you set `TOKENLAB_MIRROR_SCRIPTS=1`; by default they are never run, even from a checkout that has a `scripts/` directory. Do not enable it unless you have reviewed the scripts: they contain a hard-coded server address and use an SSH alias, and need Python and `paramiko`.

### Backup to a GitHub Gist

```bash
tokenlab backup upload --save-token --token <github token>
tokenlab backup status
tokenlab backup download
```

- Token lookup order: `--token` (or the request body), `XLAB_GITHUB_TOKEN`, `GITHUB_TOKEN`, then the saved `backup.githubToken`. A classic token with the `gist` scope is needed.
- The Gist is secret (unlisted) unless you pass `--public`. A secret Gist can still be read by anyone who has its URL.
- It uses a single file named `tokenlab.json`, updated in place. If a Gist ID exists, the remote content is fetched and merged first, and the upload aborts if that fetch fails, so other machines' data is not overwritten. Maximum size is 50 MB.
- The backup holds your portable settings (timezone, currency, custom rates, host and port, Gist link state) and compact hourly and daily usage rollups. The token is never included. Full-scope exports also carry the OpenRouter catalog and compact aggregate mirror files (request-level files such as `*.jsonl` are excluded; limits are 2 MB per file and 8 MB in total).
- `source_path` and `workspace` exist on events. I have not verified whether the rollups strip them, so do not assume that file paths never leave your machine when you use Gist backup.
- The token is saved to `config.json` in plaintext only if you pass `--save-token` (or tick "Remember token locally"). Prefer the environment variable.
- Daily auto-backup is on by default but only fires once a Gist ID and a token exist. Disable it with `backup.autoDaily: false` or by not configuring a token.
- Subcommand aliases: `up` for `upload`, `down` and `restore` for `download`, `show` for `status`. `tokenlab backup` with no subcommand runs `status`. `tokenlab backup restore` is not a separate command.

### Security notes

- The server binds to `127.0.0.1` by default.
- **The HTTP API has no authentication and no CORS.** Host and Origin are checked only while bound to loopback (see [Security model](#security-model)). Do not bind to a non-loopback address (`--host 0.0.0.0`) on a network you do not trust: `PUT /api/config`, `POST /api/backup/gist`, `POST /api/backup/restore` and `GET /api/backup` would be open to it.
- `GET /api/config` never returns the GitHub token. It reports `hasGithubToken` instead.
- To report a vulnerability, see [docs/SECURITY.md](docs/SECURITY.md).

## MCP server

`tokenlab mcp` runs a [Model Context Protocol](https://modelcontextprotocol.io) server over stdio so an AI assistant can read your local usage data, adjust a few safe settings and send feedback to GitHub. It only connects to `127.0.0.1`, so `tokenlab serve` must be running. The port is chosen in this order: `--port`, the `TOKENLAB_PORT` environment variable, the configured port, 3737.

```bash
claude mcp add tokenlab -- tokenlab mcp      # Claude Code
```

For other clients (Claude Desktop, Cursor, Windsurf) use `{"command": "tokenlab", "args": ["mcp"]}` in the client's MCP config.

Read-only tools: `status`, `get_usage_stats`, `get_cost`, `get_recent_events`, `get_agents_status`, `get_pricing`, `get_config` (secrets and paths redacted), `get_design_brief`, `get_contributing`, `project_map`, `environment_info`, `draft_issue`.
**Write** tools (labelled as such in their descriptions): `trigger_scan`, `set_pricing_overrides`, `update_config` (only `timezone`, `scan.*` and `pricing.preferRouterCost`) and `create_issue` (needs `confirm:true` and the GitHub CLI `gh`; the only tool that contacts the internet). See [docs/MCP.md](docs/MCP.md) for parameters, privacy details and example prompts.

## Security model

TokenLab is a single-user, local-first tool. Details and how to report a vulnerability (GitHub private advisories) are in [docs/SECURITY.md](docs/SECURITY.md).

- The server binds to `127.0.0.1` by default. While bound to a loopback address, every request must carry a `Host` of `127.0.0.1`, `localhost` or `[::1]` on the server's own port (otherwise `403 FORBIDDEN_HOST`), which blocks DNS rebinding.
- For `/api/*` requests and every non-`GET`/`HEAD` request, an `Origin` header (if present) must be `http://` plus a loopback host and the server's port, and `Sec-Fetch-Site` (if present) must be `same-origin` or `none` (otherwise `403 FORBIDDEN_ORIGIN`). Other web pages therefore cannot read or change local data. `curl` and `tokenlab mcp` send neither header and are unaffected.
- **There is no authentication and no CORS.** If you bind to a non-loopback address (for example `--host 0.0.0.0`) the Host and Origin checks are off and anyone who can reach the port can read your data and change settings. Do not do that on an untrusted network.
- The GitHub token (optional, for Gist backup) should be passed through `XLAB_GITHUB_TOKEN` or `GITHUB_TOKEN`. It is written to `config.json` in plaintext only if you ask (`--save-token`). The API, the MCP server and backups never return it.

## HTTP API

Base URL `http://127.0.0.1:3737`. Responses are JSON. Errors use `{ "error": { "code": "...", "message": "..." } }`. Routes dispatch on method and path, so a wrong method returns 404 `NOT_FOUND`. Every `/api/*` route except `/api/health` waits up to 180 seconds for the boot cache load.

| Method and path | Purpose |
|---|---|
| `GET /api/health` | Liveness and status: version, platform, uptime, agents detected, event count, scan state and timezone |
| `GET /api/stats` | Aggregates. Query: `since`, `until`, `groupBy` (`agent` default, `model`, `day`, `hour`; otherwise 400 `INVALID_QUERY`), `sort` (default `cost`), `live=0` |
| `GET /api/cost` | Cost report. Query: `since`, `until` |
| `GET /api/events` | Recent per-request rows. Query: `limit` (default 100, max 1000), `agent`, `since`, `until`, `live=0` |
| `GET /api/agents` | Agent status: detected paths, last event time, event count |
| `GET /api/rpm` | Live requests per minute. Query: `minutes` (default 3, 1 to 30) |
| `POST /api/scan` | Full scan. `async=1` or `wait=0` returns 202 immediately |
| `GET /api/pricing` | Model catalog (OpenRouter models, custom rates, models seen in your data). `refreshOpenRouter=1` forces a refresh |
| `PUT /api/pricing` | Save custom rates. Body: `customRates` (or `rates`), `replace`, `live` |
| `POST /api/models/refresh` | Force an OpenRouter refresh |
| `GET /api/pricing/stream` | Server-sent events: `hello`, `pricing` and `scan` progress messages |
| `GET /api/config`, `PUT /api/config` | Read and merge-save configuration |
| `GET /api/backup` | Download a backup JSON. Query: `scope=settings`, `mirrors=0` |
| `POST /api/backup/gist` | Upload a backup to a Gist. Body: `token`, `gistId`, `public`, `saveToken` |
| `POST /api/backup/restore` | Restore from a backup object |
| `GET /api/rate-audit`, `GET /api/phanmemvip-usage` | Niche endpoints tied to LiteLLM and a specific provider; see the source if you need them |

Example:

```bash
curl "http://127.0.0.1:3737/api/stats?since=7d&groupBy=model"
```

Pages are served from `/` (Dashboard), `/agents`, `/model` or `/pricing` (Models), and `/settings`. With `--no-ui` only the API routes remain. There are no rate limits, request size limits or compression on the API.

## Dashboard

- **Dashboard**: period selector (Today, 24 hours, 7 days, 30 days, All time), a usage chart (Tokens, Cost or RPM), overview cards, recent requests, and a breakdown table (group by agent, model or day; sort by cost or name; show costs or tokens). Refresh starts a scan.
- **Agents**: the agents found on this machine and what they used, with filter tabs (All, Live, Detected, Offline) and search.
- **Models**: prices in USD per 1M tokens from OpenRouter, filters (All, Free, Seen, Custom), a provider dropdown, sorting, and a row for adding custom models.
- **Settings**: theme, timezone, "Prefer router cost", scan options, rate-limit settings, export and import of backups, GitHub Gist backup, and system details.

The theme is a manual light/dark toggle saved in the browser. The default is light. It does not follow the system theme.

## Architecture

```
agent log files  ->  parsers (agents/)  ->  UsageEvent  ->  pricing  ->  scan cache
                                                                         |
                                           axum server (server/)  <------+
                                              |-- JSON API
                                              |-- SSE stream
                                              '-- embedded Astro UI (web/dist)
```

- **Backend**: Rust (edition 2021), axum 0.8, tokio, rusqlite (bundled SQLite), reqwest (rustls), rust-embed. Release builds use fat LTO and stripped symbols.
- **Frontend**: Astro (static output) in `web/`, embedded into the binary with `rust-embed`.
- **Scanning**: agents are parsed in parallel (concurrency 4 by default, clamped to 1 to 8), each with a 10-minute default timeout. A failing or slow agent contributes no events and does not stop the scan. Cheap "light" parsers handle recent data. A manual rescan is always a full pass.
- **Boot**: the port is bound immediately. The cache loads in the background. A warm cache is served at once with a light scan. Only an empty cache triggers a full scan at boot.
- **Incremental index**: a per-file `(size, mtime)` plus digest index skips unchanged files. Files modified within the last 3 seconds are re-read.
- **Resource use**: tokio runs with 2 worker threads and rayon is capped at 2 threads. On Windows, threads run at below-normal priority and memory is trimmed after heavy scans.
- **Persistence**: the scan cache is a JSON file with a binary snapshot sidecar (`scan-cache.snap`) that is trusted only if it provably matches the JSON.
- **Windows autostart**: an HKCU Run value runs `tokenlab ensure --login` at login and the `TokenLabEnsure` scheduled task runs `tokenlab ensure` every minute. `ensure` starts a hidden `tokenlab serve --supervised` when nothing answers, and restarts a hung one after 3 failed health checks over at least 2 minutes. It does nothing while `stop.flag` exists. Only the tray **Quit** (or `autostart off`) writes that flag; Ctrl+C and system shutdown do not, so the server comes back at the next login.
- **Shutdown**: on a signal TokenLab writes `stop.flag`, flushes the cache and closes the server. A graceful phase times out after 15 seconds, a watchdog forces exit at 20 seconds, and a second signal exits at once.
- **Tray (Windows)**: a native Win32 notification icon. Left click opens the dashboard. Right click shows "Open Dashboard" and "Quit".

More background is in [docs/DESIGN.md](docs/DESIGN.md).

## Development

```bash
# UI
cd web
npm ci               # reproducible install from web/package-lock.json
npm run build

# Backend
cd ../rust
cargo test           # CI sets TOKENLAB_SKIP_WEB_BUILD=1 for tests
cargo build --release
```

Build-time environment variables read by `rust/build.rs` (release builds only):

- `TOKENLAB_BUILD_WEB=1` forces the UI build in any profile.
- `TOKENLAB_SKIP_WEB_BUILD=1` skips it.
- `TOKENLAB_REQUIRE_WEB=1` turns a failed UI build into an error. Otherwise it only warns and the binary serves the API only.

The build skips the UI step when `web/dist/index.html` is newer than everything in `web/src`, `web/public` and the npm and Astro configs.

The version is hard-coded in `rust/src/version.rs` as well as `rust/Cargo.toml`, so bump both by hand.

CI (`.github/workflows/ci.yml`) runs on pushes and pull requests to `main`, on Ubuntu, Windows and macOS: it builds the UI with Node 22, then runs `cargo test` and `cargo build --release`. There is no release workflow.

### Repository layout

```
rust/            Rust crate: Cargo.toml, build.rs, src/, tests/
  src/agents/    one module per agent (roots + parser)
  src/server/    axum HTTP API, embedded UI serving
  src/cli.rs     command-line entry point
  src/pricing.rs bundled rates and cost computation
web/             Astro UI (src/, public/)
docs/            contributing, security, design notes, changelog
scripts/         maintainer helper scripts (see the privacy section)
run.bat, run.sh  dev launchers
```

## Contributing

Issues and pull requests are welcome. Please read [docs/CONTRIBUTING.md](docs/CONTRIBUTING.md) and [docs/DESIGN.md](docs/DESIGN.md) first.

- File bugs and feature requests through the issue templates on GitHub: <https://github.com/quangminh1212/TokenLab/issues>.
- To add an agent, add a module under `rust/src/agents/`, register it in `rust/src/agents/mod.rs`, and add fixtures and tests.
- Keep pull requests small and use Conventional Commits (`feat:`, `fix:`, `docs:`).
- Version history is in [CHANGELOG.md](CHANGELOG.md). Other project documents are in [docs/](docs/): [SECURITY](docs/SECURITY.md), [CODE_OF_CONDUCT](docs/CODE_OF_CONDUCT.md), [AUTHORS](docs/AUTHORS.md) and [ATTRIBUTION](docs/ATTRIBUTION.md).

## Troubleshooting

- **Port already in use.** `serve` retries for about 6 seconds, then fails. Pick another port with `--port` or `TOKENLAB_PORT`, or stop the other instance.
- **The server keeps coming back after I stop it (Windows).** The scheduled task restarts it within a minute. Quit through the tray (writes `stop.flag` until next login), or run `tokenlab autostart off` to remove autostart for good.
- **An agent shows `--` or has no events.** Run `tokenlab doctors` and check the path. If the agent keeps data somewhere unusual, set its directory override variable. Generic-parser agents only count rows that contain token counts.
- **Numbers differ from my provider's dashboard.** Costs are estimates from a rate table. Check the Models page for the rate used, and add a custom rate if needed.
- **Totals changed after an update.** When the bundled rates version changes, the whole cache is repriced once.
- **The dashboard pages do not load but `/api/health` works.** The binary was built without the UI. Rebuild with `TOKENLAB_BUILD_WEB=1` (or `TOKENLAB_REQUIRE_WEB=1` to fail loudly).
- **Where are the logs?** `server.txt` in `%LOCALAPPDATA%\tokenlab` on Windows. On macOS and Linux they are in `<current directory>/tokenlab`. Set `TOKENLAB_TRACE=1` for phase logging.
- **Slow first boot after a restore or on a very large history.** The first full scan can take a while. Later boots use the cache and snapshot.

## FAQ

**Does TokenLab send my usage anywhere?** Not by default. The only outbound requests are the OpenRouter model list and, if you set it up, GitHub Gist backups. See [Network activity](#network-activity).

**Does it read my prompts?** Events store token counts and metadata only, with no prompt or response text field. Parsers do read your agents' session files in order to extract counts.

**Does it work on macOS and Linux?** The scanner, server, CLI and dashboard are cross-platform, and CI builds and tests on all three. The tray and login autostart are Windows only.

**Is it a billing tool?** No. It estimates cost from token counts and public rates.

**How do I add a model price?** Use the Models page, edit `pricing.customRates` in `config.json`, or `PUT /api/pricing`.

**Can I run it headless?** Yes: `tokenlab serve --no-ui` (or `TOKENLAB_NO_UI=1`) serves only the API.

## License

MIT. See [LICENSE](LICENSE).

## Disclaimer

TokenLab reads local usage files written by third-party tools. Their formats can change without notice. Token counts and costs are best-effort estimates and may differ from official billing.
