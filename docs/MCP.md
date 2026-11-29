# TokenLab MCP server

`tokenlab mcp` runs a [Model Context Protocol](https://modelcontextprotocol.io) server over stdio. It lets an AI assistant read your local usage data, adjust a few safe settings, learn how the project is built, and send feedback upstream as a GitHub issue.

Protocol versions 2025-06-18, 2025-03-26 and 2024-11-05 are supported. One JSON-RPC message per line, no batching.

## Run it

```
tokenlab serve            # the MCP server talks to this local server
tokenlab mcp [--port N]
```

The port is chosen in this order: `--port`, the `TOKENLAB_PORT` environment variable, the configured port, 3737. The server only ever connects to `127.0.0.1`.

## Add it to your AI client

All clients use the same command: `tokenlab mcp`.

### Claude Code

```
claude mcp add tokenlab -- tokenlab mcp
```

### Claude Desktop

Edit `claude_desktop_config.json`:

```json
{
  "mcpServers": {
    "tokenlab": { "command": "tokenlab", "args": ["mcp"] }
  }
}
```

### Cursor (`~/.cursor/mcp.json`) and Windsurf (`~/.codeium/windsurf/mcp_config.json`)

```json
{
  "mcpServers": {
    "tokenlab": { "command": "tokenlab", "args": ["mcp", "--port", "3737"] }
  }
}
```

If `tokenlab` is not on your PATH, use the full path to the binary as `command`.

## Tools

Tools marked **WRITE** change state and say so in their description. Everything else is read-only.

| Tool | What it does |
|---|---|
| `status` | Health of the local server plus version |
| `get_usage_stats` | Token totals. `period` today/24h/7d/30d/all or `since`/`until`; `group_by` agent/model/day/hour; `sort` cost/tokens |
| `get_cost` | Same filters, estimated cost |
| `get_recent_events` | Latest events (`limit` 1..200, optional `agent`, `since`, `until`) |
| `get_agents_status` | Which agents were detected |
| `trigger_scan` (WRITE) | Rescan logs. Async by default; `wait:true` blocks up to 120 s |
| `get_pricing` | Pricing table and overrides |
| `set_pricing_overrides` (WRITE) | `custom_rates` of `{input, output, cacheRead?, cacheWrite?}` per model (USD per 1M tokens). `mode` merge (default) or replace (deletes existing overrides) |
| `get_config` | Config with secrets and paths redacted |
| `update_config` (WRITE) | Only `timezone`, `scan.intervalMinutes`, `scan.fullIntervalMinutes`, `scan.periodicEnabled`, `pricing.preferRouterCost`. Returns a before/after diff |
| `get_design_brief` | UI design brief (`docs/DESIGN.md`) |
| `get_contributing` | Contribution guide |
| `project_map` | Repo layout, build and test steps, how to add an agent parser |
| `environment_info` | Version, OS, arch, reachability. No paths, hostnames or usernames |
| `draft_issue` | Build a scrubbed issue draft locally |
| `create_issue` (WRITE) | Submit the draft with the `gh` CLI. Needs `confirm:true` |

Resources `tokenlab://design`, `tokenlab://contributing`, `tokenlab://project-map` and the prompt `tune_tokenlab` (argument `goal`) are also provided.

## Privacy

- Data tools only call `127.0.0.1`. No other host can be reached.
- `get_config` never returns the backup token, Gist id or URL, or the config file path. `update_config` refuses `host`, `port`, `backup.*` and `rateLimit`.
- The only tool that contacts the internet is `create_issue`, and only with `confirm:true`.
- `draft_issue` removes home paths, UNC paths, emails, API tokens, `Bearer`/`Authorization` values, `token=`/`password=`/`secret=`/`api_key=` style values, long hex/base64 strings, your OS username and machine name, and non-loopback IP addresses before anything is shown or sent. Always read the draft before confirming.
- Responses are capped at 200 KB; stdout carries only protocol messages, logs go to stderr.

## Sending feedback and ideas

1. Ask your assistant to make or test a change, then to call `draft_issue` with a `kind` of `bug`, `feature`, `ui`, `parser` or `pricing`.
2. Review the markdown it returns. It is labeled automatically and includes a prefilled `https://github.com/quangminh1212/TokenLab/issues/new?...` URL that you can open yourself.
3. To submit from the assistant, it calls `create_issue` with `confirm:true` and the exact `draft_markdown`. That runs `gh issue create` on your machine, so you must have the [GitHub CLI](https://cli.github.com) installed and signed in. Without `gh` you get the URL to open manually.

You can also open an issue by hand using the templates on GitHub (bug, feature, UI feedback, parser request, pricing report).

## Example prompts

- "How much did I spend this week, by model? Which agent costs the most?"
- "Set Fast Scan to every 5 minutes and switch the timezone to Asia/Ho_Chi_Minh."
- "Add a custom rate for `my-model`: $1.5 input and $6 output per 1M tokens."
- "Read the TokenLab design brief and make the dashboard table denser, then draft an issue describing the change."
- "Tuần này mình dùng bao nhiêu token và tốn bao nhiêu tiền? Chia theo từng agent."
- "Đổi múi giờ sang Asia/Ho_Chi_Minh và quét lại dữ liệu."
- "Viết issue góp ý giao diện giúp mình, ẩn hết đường dẫn cá nhân."

## Troubleshooting

- **"TokenLab server is not running on 127.0.0.1:PORT"**: start `tokenlab serve`, or pass the right `--port`.
- **"still starting (not ready)"**: the server is indexing history after boot. Retry in a few seconds.
- **Client shows no tools**: check that `tokenlab` is on the PATH the client uses; test with `tokenlab mcp` and send `{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}`.
- **Output truncated**: narrow the query (shorter period, smaller `limit`).
- **`create_issue` says "draft mismatch"**: call `draft_issue` again with identical `kind`, `title`, `body` and `include_environment`, and pass its markdown unchanged.
