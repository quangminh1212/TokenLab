# Security Policy

## Supported versions

Only the latest release on `main` receives security fixes.

## Reporting a vulnerability

Please do not open a public issue for a security problem.

Use GitHub private vulnerability reporting: open
<https://github.com/quangminh1212/TokenLab/security/advisories/new>
(Security tab, "Report a vulnerability"). Include:

- what the problem is and which version or commit you tested,
- steps to reproduce (a proof of concept is welcome),
- the impact you see,
- a suggested fix, if you have one.

This is a small volunteer project. Expect an acknowledgement within a few days and a fix or a reasoned reply after that. Reporters are credited in the advisory unless they ask not to be.

## Threat model

TokenLab is a single-user, local-first tool. It reads usage logs that AI coding agents already write to your disk and serves a dashboard and JSON API on your own machine.

**In scope** (we treat these as vulnerabilities):

- A web page you visit in a browser reading from, or changing, the local server (cross-site requests, DNS rebinding).
- The server leaking a stored secret (the GitHub token) through its API, the MCP server or a backup.
- Path traversal or arbitrary file read/write through the HTTP API.
- Crashes or unbounded resource use triggered by a malformed agent log file or a malformed request.

**Out of scope** (by design):

- Another process or user that already runs as you on the same machine. It can read your agent logs and `config.json` directly.
- Anyone who is able to bind the server to a non-loopback address themselves. See below.
- The accuracy of cost estimates. They are estimates, not billing.

### Network exposure

- The server binds to `127.0.0.1` by default (`--host`, `TOKENLAB_HOST` or the `host` config key can change this).
- While bound to a loopback address (`127.0.0.1`, `localhost`, `::1`), every request must carry a `Host` of `127.0.0.1`, `localhost` or `[::1]` on the server's own port. Anything else gets `403 FORBIDDEN_HOST`. This blocks DNS rebinding.
- For every `/api/*` request and every non-`GET`/`HEAD` request, a present `Origin` header must be `http://` plus an allowed loopback host and our port, and a present `Sec-Fetch-Site` header must be `same-origin` or `none`. Otherwise the answer is `403 FORBIDDEN_ORIGIN`. This blocks cross-site requests from other web pages. Non-browser clients such as `curl` and `tokenlab mcp` send neither header and are not affected.
- There is no authentication and no CORS support. If you bind to a non-loopback address (for example `--host 0.0.0.0`), the Host and Origin checks are switched off and anyone who can reach the port can read your usage data and change settings and backup state. Do not do that on a network you do not trust.

### Secrets and data at rest

- The only secret TokenLab handles is an optional GitHub token (classic PAT with `gist` scope) for Gist backup.
- Preferred: supply it through `XLAB_GITHUB_TOKEN` or `GITHUB_TOKEN`. It is then never written to disk by TokenLab.
- It is saved to `config.json` in the TokenLab data directory in plaintext only when you ask (`--save-token`, or "Remember token locally" in Settings). Protect that file with your OS account permissions and disk encryption; TokenLab does not encrypt it.
- `GET /api/config` and the MCP `get_config` tool never return the token (they report `hasGithubToken`) and the token is never part of a backup.
- TokenLab stores token counts, costs, timestamps, model names and, for some agents, workspace or log file paths. It does not store prompts or model replies. Backups contain compact rollups; treat a Gist as private data even when it is unlisted, because anyone with the URL can read it.

### MCP server

`tokenlab mcp` talks to the local server on `127.0.0.1` only. Tools that change state are marked WRITE. `update_config` refuses `host`, `port`, `backup.*` and `rateLimit`. `create_issue` is the only tool that contacts the internet and only with `confirm:true`; `draft_issue` scrubs paths, emails, tokens and machine names first. Details: [MCP.md](MCP.md).

## Hardening tips

- Keep the default loopback binding.
- Prefer environment variables over saving the token.
- Review a Gist backup's contents before making it public.
- Keep Rust and Node dependencies current (`cargo update`, `npm ci` with the committed lockfile).

## Security fixes and licensing

Security fixes are released under the project's MIT license. Please keep details private until a fix is released.
