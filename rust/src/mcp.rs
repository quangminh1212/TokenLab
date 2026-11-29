//! TokenLab MCP server (Model Context Protocol over stdio).
//!
//! Self-contained on purpose: it depends only on external crates, so it can be
//! compiled as `crate::mcp` or through a `#[path]` include. The pure core is
//! [`handle_line`] / [`handle_message`]; [`run_stdio`] is a thin stdio loop.
//!
//! Privacy: every data tool talks to `127.0.0.1` only. The single outbound path
//! is `create_issue` with `confirm:true`, which shells out to `gh`.

use futures::future::BoxFuture;
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Map, Value};
use std::time::Duration;
use tokio::io::AsyncWriteExt;

pub const PROTOCOL_LATEST: &str = "2025-06-18";
pub const SUPPORTED: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
pub const MAX_LINE_BYTES: usize = 1024 * 1024;
pub const MAX_OUTPUT_BYTES: usize = 200_000;
pub const REPO: &str = "quangminh1212/TokenLab";
const DEFAULT_PORT: u16 = 3737;

const DESIGN_MD: &str = include_str!("../../docs/DESIGN.md");
const CONTRIBUTING_MD: &str = include_str!("../../docs/CONTRIBUTING.md");

const PROJECT_MAP: &str = "# TokenLab project map\n\
\n\
## Layout\n\
- `rust/src`: backend. `cli.rs` (subcommands), `lib.rs`, `server/` (HTTP API + embedded UI), `config.rs` (config.json), `aggregate.rs` (stats and cost rollups), `agents/` (one parser per AI coding agent), `backup.rs` (Gist backup), `pricing.rs`.\n\
- `web/`: Astro UI (the dashboard).\n\
- `docs/`: DESIGN.md (UI design brief), CONTRIBUTING.md, CHANGELOG.md.\n\
\n\
## Build and test\n\
- Rebuild the UI: `cd web && npm ci && npm run build`.\n\
- The UI is embedded into the binary with rust-embed, so rebuild the binary afterwards: `cd rust && cargo build --release`.\n\
- Tests: `cd rust && cargo test`.\n\
\n\
## Config\n\
- `config.json` lives in an OS-dependent per-user directory (see `config_path()` in `rust/src/config.rs`). Do not paste its real path into issues.\n\
- Safe runtime knobs are exposed through the `update_config` tool; secrets and network settings are not.\n\
\n\
## Add an agent parser\n\
- Add a file under `rust/src/agents/` that turns the agent's local logs into usage events, then register it in the agents registry. Add a fixture-based test in `rust/tests/`.\n\
\n\
## Next steps\n\
- Call `get_design_brief` before touching the UI and `get_contributing` before opening a PR.\n\
- Share your change with `draft_issue` (local preview) and `create_issue` (needs confirm).\n";

const INSTRUCTIONS: &str = "TokenLab MCP server. Read tools (get_*, status, project_map, environment_info, draft_issue) are safe and only talk to the local TokenLab server on 127.0.0.1. Write tools are marked [WRITE] in their description. Nothing leaves this machine except create_issue with confirm=true. If a tool says the server is not running, start it with `tokenlab serve`.";

// ---------------------------------------------------------------------------
// Backend abstraction
// ---------------------------------------------------------------------------

pub trait Backend: Send + Sync {
    /// Loopback HTTP call to the TokenLab server. `path_query` starts with `/api/`.
    fn http<'a>(&'a self, method: &'a str, path_query: &'a str, body: Option<Value>) -> BoxFuture<'a, Result<Value, String>>;
    fn gh_available(&self) -> bool;
    /// Creates the issue and returns its URL.
    fn gh_create_issue<'a>(&'a self, title: &'a str, body: &'a str) -> BoxFuture<'a, Result<String, String>>;
}

#[derive(Debug, Default, Clone)]
pub struct State {
    pub initialized: bool,
    pub version: String,
}

// ---------------------------------------------------------------------------
// JSON-RPC helpers
// ---------------------------------------------------------------------------

fn rpc_ok(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn rpc_err(id: Value, code: i64, msg: impl Into<String>) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": msg.into()}})
}

fn tool_text(text: String, structured: Option<Value>) -> Value {
    if text.len() > MAX_OUTPUT_BYTES {
        let mut cut = MAX_OUTPUT_BYTES;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        let dropped = text.len() - cut;
        let mut t = text[..cut].to_string();
        t.push_str(&format!("\n\u{2026}[truncated {dropped} bytes; narrow the query]"));
        return json!({"content": [{"type": "text", "text": t}]});
    }
    let mut r = json!({"content": [{"type": "text", "text": text}]});
    if let Some(s) = structured {
        r["structuredContent"] = s;
    }
    r
}

fn tool_json(v: Value) -> Value {
    let text = serde_json::to_string_pretty(&v).unwrap_or_else(|_| "null".into());
    // structuredContent must be an object per MCP.
    let structured = if v.is_object() { Some(v) } else { Some(json!({ "result": v })) };
    tool_text(text, structured)
}

fn tool_error(msg: impl Into<String>) -> Value {
    json!({"content": [{"type": "text", "text": msg.into()}], "isError": true})
}

enum Out {
    Json(Value),
    Text(String),
}

// ---------------------------------------------------------------------------
// Minimal schema validator (types, enums, ranges, additionalProperties)
// ---------------------------------------------------------------------------

fn validate(schema: &Value, v: &Value, path: &str) -> Result<(), String> {
    if let Some(e) = schema.get("enum").and_then(Value::as_array) {
        if !e.contains(v) {
            let opts: Vec<String> = e.iter().map(|x| x.as_str().map(str::to_string).unwrap_or_else(|| x.to_string())).collect();
            return Err(format!("{path}: must be one of {}", opts.join(", ")));
        }
    }
    match schema.get("type").and_then(Value::as_str) {
        Some("object") => {
            let Some(o) = v.as_object() else { return Err(format!("{path}: must be an object")) };
            if let Some(req) = schema.get("required").and_then(Value::as_array) {
                for r in req.iter().filter_map(Value::as_str) {
                    if !o.contains_key(r) {
                        return Err(format!("{path}: missing required property '{r}'"));
                    }
                }
            }
            if let Some(n) = schema.get("maxProperties").and_then(Value::as_u64) {
                if o.len() as u64 > n {
                    return Err(format!("{path}: at most {n} properties allowed"));
                }
            }
            let props = schema.get("properties").and_then(Value::as_object);
            let addl = schema.get("additionalProperties");
            for (k, val) in o {
                let sub = format!("{path}.{k}");
                match props.and_then(|p| p.get(k)) {
                    Some(s) => validate(s, val, &sub)?,
                    None => match addl {
                        Some(Value::Bool(false)) => return Err(format!("{path}: unknown property '{k}'")),
                        Some(s @ Value::Object(_)) => validate(s, val, &sub)?,
                        _ => {}
                    },
                }
            }
            Ok(())
        }
        Some("string") => {
            let Some(s) = v.as_str() else { return Err(format!("{path}: must be a string")) };
            let n = s.chars().count() as u64;
            if let Some(m) = schema.get("minLength").and_then(Value::as_u64) {
                if n < m {
                    return Err(format!("{path}: must be at least {m} characters"));
                }
            }
            if let Some(m) = schema.get("maxLength").and_then(Value::as_u64) {
                if n > m {
                    return Err(format!("{path}: must be at most {m} characters"));
                }
            }
            Ok(())
        }
        Some(t @ ("integer" | "number")) => {
            let Some(f) = v.as_f64() else { return Err(format!("{path}: must be a {t}")) };
            if t == "integer" && f.fract() != 0.0 {
                return Err(format!("{path}: must be an integer"));
            }
            if let Some(m) = schema.get("minimum").and_then(Value::as_f64) {
                if f < m {
                    return Err(format!("{path}: must be >= {m}"));
                }
            }
            if let Some(m) = schema.get("maximum").and_then(Value::as_f64) {
                if f > m {
                    return Err(format!("{path}: must be <= {m}"));
                }
            }
            Ok(())
        }
        Some("boolean") => {
            if v.is_boolean() {
                Ok(())
            } else {
                Err(format!("{path}: must be a boolean"))
            }
        }
        _ => Ok(()),
    }
}

// ---------------------------------------------------------------------------
// Tool catalogue
// ---------------------------------------------------------------------------

fn tool(name: &str, desc: &str, schema: Value, ro: bool, destructive: bool, idempotent: bool, open_world: bool) -> Value {
    json!({
        "name": name,
        "description": desc,
        "inputSchema": schema,
        "annotations": {
            "readOnlyHint": ro,
            "destructiveHint": destructive,
            "idempotentHint": idempotent,
            "openWorldHint": open_world
        }
    })
}

fn obj(props: Value, required: &[&str]) -> Value {
    json!({"type": "object", "additionalProperties": false, "properties": props, "required": required})
}

fn stats_props() -> Value {
    json!({
        "period": {"type": "string", "enum": ["today", "24h", "7d", "30d", "all"], "description": "Preset window (default today). Ignored when since is given."},
        "since": {"type": "string", "maxLength": 40, "description": "Explicit start (ISO date/time or preset keyword)."},
        "until": {"type": "string", "maxLength": 40, "description": "Explicit end (ISO date/time)."},
        "group_by": {"type": "string", "enum": ["agent", "model", "day", "hour"], "description": "Grouping (default agent)."},
        "sort": {"type": "string", "enum": ["cost", "tokens"], "description": "Sort key (default cost)."}
    })
}

const KINDS: [&str; 5] = ["bug", "feature", "ui", "parser", "pricing"];

static TOOLS: Lazy<Vec<Value>> = Lazy::new(|| {
    let empty = || obj(json!({}), &[]);
    vec![
        tool("status", "Health of the local TokenLab server plus the MCP/TokenLab version. Local only.", empty(), true, false, true, false),
        tool("get_usage_stats", "Token usage totals and groups from the local TokenLab server (127.0.0.1 only).", obj(stats_props(), &[]), true, false, true, false),
        tool("get_cost", "Estimated cost totals and groups from the local TokenLab server (127.0.0.1 only). Costs are estimates, not billing.", obj(stats_props(), &[]), true, false, true, false),
        tool(
            "get_recent_events",
            "Most recent usage events (newest first). Local only.",
            obj(
                json!({
                    "limit": {"type": "integer", "minimum": 1, "maximum": 200, "description": "Default 20."},
                    "agent": {"type": "string", "maxLength": 64, "description": "Agent id filter."},
                    "since": {"type": "string", "maxLength": 40},
                    "until": {"type": "string", "maxLength": 40}
                }),
                &[],
            ),
            true, false, true, false,
        ),
        tool("get_agents_status", "Which AI coding agents TokenLab detected on this machine. Local only.", empty(), true, false, true, false),
        tool(
            "trigger_scan",
            "[WRITE] Ask the local TokenLab server to rescan agent logs. Default returns immediately (async); wait=true blocks up to 120 s.",
            obj(json!({"wait": {"type": "boolean", "description": "Default false."}}), &[]),
            false, false, true, false,
        ),
        tool("get_pricing", "Current pricing table and custom rate overrides. Local only.", empty(), true, false, true, false),
        tool(
            "set_pricing_overrides",
            "[WRITE] Set custom per-model rates (USD per 1M tokens). mode=merge (default) adds/updates models; mode=replace DELETES all existing overrides first. Reprices all events.",
            obj(
                json!({
                    "custom_rates": {
                        "type": "object",
                        "maxProperties": 200,
                        "additionalProperties": {
                            "type": "object",
                            "additionalProperties": false,
                            "required": ["input", "output"],
                            "properties": {
                                "input": {"type": "number", "minimum": 0, "maximum": 1000000},
                                "output": {"type": "number", "minimum": 0, "maximum": 1000000},
                                "cacheRead": {"type": "number", "minimum": 0, "maximum": 1000000},
                                "cacheWrite": {"type": "number", "minimum": 0, "maximum": 1000000}
                            }
                        },
                        "description": "Map of model id to rates."
                    },
                    "mode": {"type": "string", "enum": ["merge", "replace"], "description": "Default merge."}
                }),
                &["custom_rates"],
            ),
            false, true, true, false,
        ),
        tool("get_config", "TokenLab config with secrets redacted (tokens, gist ids, file paths are hidden).", empty(), true, false, true, false),
        tool(
            "update_config",
            "[WRITE] Change allow-listed settings only: timezone, scan.intervalMinutes, scan.fullIntervalMinutes, scan.periodicEnabled, pricing.preferRouterCost. Anything else (host, port, backup, rateLimit) is refused. Keys may be dotted or nested.",
            obj(json!({"changes": {"type": "object", "maxProperties": 20}}), &["changes"]),
            false, false, true, false,
        ),
        tool("get_design_brief", "The UI design brief (docs/DESIGN.md). Read before changing the dashboard.", empty(), true, false, true, false),
        tool("get_contributing", "Contribution guide (docs/CONTRIBUTING.md).", empty(), true, false, true, false),
        tool("project_map", "Where things live in the repo and how to build, test and extend it.", empty(), true, false, true, false),
        tool("environment_info", "Version, OS, architecture and reachability. Contains no paths, hostnames or usernames.", empty(), true, false, true, false),
        tool(
            "draft_issue",
            "Build a scrubbed GitHub issue draft locally (no network). Paths, emails and tokens are removed. Returns markdown and a prefilled URL.",
            obj(
                json!({
                    "kind": {"type": "string", "enum": KINDS},
                    "title": {"type": "string", "minLength": 1, "maxLength": 120},
                    "body": {"type": "string", "minLength": 1, "maxLength": 8000},
                    "include_environment": {"type": "boolean", "description": "Default true."}
                }),
                &["kind", "title", "body"],
            ),
            true, false, true, false,
        ),
        tool(
            "create_issue",
            "[WRITE] Submit the drafted issue to github.com/quangminh1212/TokenLab via the gh CLI. This is the ONLY tool that contacts the internet. Requires confirm=true and the exact draft_markdown from draft_issue; without confirm nothing is sent.",
            obj(
                json!({
                    "kind": {"type": "string", "enum": KINDS},
                    "title": {"type": "string", "minLength": 1, "maxLength": 120},
                    "body": {"type": "string", "minLength": 1, "maxLength": 8000},
                    "include_environment": {"type": "boolean", "description": "Must match the value used for draft_issue (default true)."},
                    "confirm": {"type": "boolean"},
                    "draft_markdown": {"type": "string", "maxLength": 20000}
                }),
                &["kind", "title", "body"],
            ),
            false, false, false, true,
        ),
    ]
});

pub fn tool_defs() -> Vec<Value> {
    TOOLS.clone()
}

// ---------------------------------------------------------------------------
// Scrubbing and drafting
// ---------------------------------------------------------------------------

fn rx(p: &str) -> Regex {
    Regex::new(p).expect("static regex")
}

static RX_UNC: Lazy<Regex> = Lazy::new(|| rx(r#"\\\\[A-Za-z0-9_.$-]+\\[^\s"'<>|]+"#));
static RX_WIN_HOME: Lazy<Regex> = Lazy::new(|| rx(r#"(?i)[A-Z]:[\\/]+Users[\\/]+[^\\/\s"']+"#));
static RX_LIN_HOME: Lazy<Regex> = Lazy::new(|| rx(r#"/home/[^/\s"']+"#));
static RX_MAC_HOME: Lazy<Regex> = Lazy::new(|| rx(r#"/Users/[^/\s"']+"#));
static RX_EMAIL: Lazy<Regex> = Lazy::new(|| rx(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}"));
static RX_AUTH: Lazy<Regex> = Lazy::new(|| rx(r#"(?i)(authorization\s*[:=]\s*)(?:(?:bearer|basic|token)\s+)?[^\s"',]+"#));
static RX_KV: Lazy<Regex> = Lazy::new(|| {
    rx(r#"(?i)([A-Za-z0-9_\-]*(?:api[_-]?key|token|secret|password|passwd|pwd)["']?\s*[=:]\s*)["']?[^\s"',&;]+"#)
});
static RX_BEARER: Lazy<Regex> = Lazy::new(|| rx(r"(?i)\bbearer\s+[A-Za-z0-9._~+/=\-]+"));
static RX_TOKENS: Lazy<Regex> = Lazy::new(|| {
    rx(r"\bgh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|\bsk-[A-Za-z0-9_\-]{16,}|\bxox[abprs]-[A-Za-z0-9\-]{10,}|\bAKIA[0-9A-Z]{16}\b|\bAIza[0-9A-Za-z_\-]{30,}")
});
static RX_HEX: Lazy<Regex> = Lazy::new(|| rx(r"\b[0-9a-fA-F]{32,}\b"));
static RX_LONG: Lazy<Regex> = Lazy::new(|| rx(r"[A-Za-z0-9+/_\-]{32,}={0,2}"));
static RX_IPV4: Lazy<Regex> = Lazy::new(|| rx(r"\b(?:\d{1,3}\.){3}\d{1,3}\b"));

fn push_cat(cats: &mut Vec<&'static str>, c: &'static str) {
    if !cats.contains(&c) {
        cats.push(c);
    }
}

fn sub(rx: &Regex, s: String, rep: &str, cat: &'static str, cats: &mut Vec<&'static str>) -> String {
    if rx.is_match(&s) {
        push_cat(cats, cat);
        rx.replace_all(&s, rep).into_owned()
    } else {
        s
    }
}

fn env_ident(names: &[&str]) -> Option<String> {
    names
        .iter()
        .filter_map(|n| std::env::var(n).ok())
        .map(|v| v.trim().to_string())
        .find(|v| v.chars().count() >= 3)
}

/// Remove personal data from free text. Returns the cleaned text and the
/// categories that fired (for the draft's `scrubbed` field).
pub fn scrub(input: &str) -> (String, Vec<&'static str>) {
    let mut cats: Vec<&'static str> = Vec::new();
    let mut s = input.to_string();
    s = sub(&RX_UNC, s, "<path>", "unc_path", &mut cats);
    s = sub(&RX_WIN_HOME, s, "~", "home_path", &mut cats);
    s = sub(&RX_LIN_HOME, s, "~", "home_path", &mut cats);
    s = sub(&RX_MAC_HOME, s, "~", "home_path", &mut cats);
    s = sub(&RX_EMAIL, s, "<email>", "email", &mut cats);
    s = sub(&RX_AUTH, s, "${1}<redacted-token>", "token", &mut cats);
    s = sub(&RX_KV, s, "${1}<redacted-token>", "token", &mut cats);
    s = sub(&RX_BEARER, s, "Bearer <redacted-token>", "token", &mut cats);
    s = sub(&RX_TOKENS, s, "<redacted-token>", "token", &mut cats);
    s = sub(&RX_HEX, s, "<redacted-token>", "token", &mut cats);
    if RX_LONG.is_match(&s) {
        let mut hit = false;
        let out = RX_LONG
            .replace_all(&s, |c: &regex::Captures| {
                let m = &c[0];
                let digit = m.chars().any(|x| x.is_ascii_digit());
                let up = m.chars().any(|x| x.is_ascii_uppercase());
                let low = m.chars().any(|x| x.is_ascii_lowercase());
                if digit && up && low {
                    hit = true;
                    "<redacted-token>".to_string()
                } else {
                    m.to_string()
                }
            })
            .into_owned();
        if hit {
            push_cat(&mut cats, "token");
        }
        s = out;
    }
    for (names, rep) in [(&["USERNAME", "USER", "LOGNAME"][..], "<user>"), (&["COMPUTERNAME", "HOSTNAME"][..], "<host>")] {
        if let Some(v) = env_ident(names) {
            if let Ok(r) = Regex::new(&format!(r"(?i)\b{}\b", regex::escape(&v))) {
                s = sub(&r, s, rep, if rep == "<user>" { "username" } else { "hostname" }, &mut cats);
            }
        }
    }
    if RX_IPV4.is_match(&s) {
        let mut hit = false;
        let out = RX_IPV4
            .replace_all(&s, |c: &regex::Captures| {
                let m = &c[0];
                let ok = m.split('.').all(|p| p.parse::<u16>().map_or(false, |n| n <= 255));
                if ok && m != "127.0.0.1" {
                    hit = true;
                    "<ip>".to_string()
                } else {
                    m.to_string()
                }
            })
            .into_owned();
        if hit {
            push_cat(&mut cats, "ip");
        }
        s = out;
    }
    (s, cats)
}

fn pct_encode(s: &str) -> String {
    let mut o = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

fn label_for(kind: &str) -> &'static str {
    match kind {
        "bug" => "bug",
        "feature" => "enhancement",
        "ui" => "ui",
        "parser" => "parser",
        _ => "pricing",
    }
}

#[derive(Debug, Clone)]
pub struct Draft {
    pub markdown: String,
    pub title: String,
    pub labels: Vec<String>,
    pub url: String,
    pub scrubbed: Vec<&'static str>,
    pub truncated: bool,
}

impl Draft {
    fn to_json(&self) -> Value {
        json!({
            "markdown": self.markdown,
            "title": self.title,
            "labels": self.labels,
            "url": self.url,
            "scrubbed": self.scrubbed,
            "truncated": self.truncated
        })
    }
}

pub fn build_draft(kind: &str, title: &str, body: &str, include_env: bool) -> Result<Draft, String> {
    if !KINDS.contains(&kind) {
        return Err(format!("kind must be one of: {}", KINDS.join(", ")));
    }
    if title.trim().is_empty() {
        return Err("title must not be empty".into());
    }
    if body.trim().is_empty() {
        return Err("body must not be empty".into());
    }
    let (t, mut cats) = scrub(title.trim());
    let (b, c2) = scrub(body.trim());
    for c in c2 {
        push_cat(&mut cats, c);
    }
    let env = if include_env {
        format!(
            "- TokenLab: v{}\n- OS: {} ({})\n- MCP protocol: {}\n",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH,
            PROTOCOL_LATEST
        )
    } else {
        "_Not included._\n".to_string()
    };
    let full_title = format!("[{kind}] {t}");
    let markdown = format!("### Summary\n\n{t}\n\n### Details\n\n{b}\n\n### Environment\n\n{env}\n_Drafted via TokenLab MCP_\n");
    let label = label_for(kind);
    let mk = |body: &str| {
        format!(
            "https://github.com/{REPO}/issues/new?title={}&body={}&labels={}",
            pct_encode(&full_title),
            pct_encode(body),
            pct_encode(label)
        )
    };
    let mut url = mk(&markdown);
    let mut truncated = false;
    if url.len() > 7000 {
        truncated = true;
        url = mk("The drafted body is too long for a URL. Paste the markdown returned by draft_issue here.");
    }
    Ok(Draft { markdown, title: full_title, labels: vec![label.to_string()], url, scrubbed: cats, truncated })
}

// ---------------------------------------------------------------------------
// Config allowlist and redaction
// ---------------------------------------------------------------------------

const ALLOWED_KEYS: [&str; 5] = ["timezone", "scan.intervalMinutes", "scan.fullIntervalMinutes", "scan.periodicEnabled", "pricing.preferRouterCost"];

static RX_SECRET_KEY: Lazy<Regex> = Lazy::new(|| rx(r"(?i)token|secret|password|key"));

pub fn redact_config(v: &Value) -> Value {
    fn walk(v: &Value, key: Option<&str>) -> Value {
        if let Some(k) = key {
            if k == "gistId" || k == "gistUrl" {
                let set = v.as_str().map_or(false, |s| !s.is_empty());
                return Value::String(if set { "set" } else { "unset" }.into());
            }
            if RX_SECRET_KEY.is_match(k) && !v.is_boolean() && !v.is_null() {
                return Value::String("<redacted>".into());
            }
        }
        match v {
            Value::Object(m) => Value::Object(
                m.iter()
                    .filter(|(k, _)| k.as_str() != "configPath")
                    .map(|(k, x)| (k.clone(), walk(x, Some(k))))
                    .collect(),
            ),
            Value::Array(a) => Value::Array(a.iter().map(|x| walk(x, None)).collect()),
            _ => v.clone(),
        }
    }
    walk(v, None)
}

fn flatten(prefix: &str, v: &Value, out: &mut Vec<(String, Value)>) {
    match v {
        Value::Object(m) if !m.is_empty() => {
            for (k, x) in m {
                let p = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
                flatten(&p, x, out);
            }
        }
        Value::Object(_) => {}
        _ => out.push((prefix.to_string(), v.clone())),
    }
}

fn check_config_value(key: &str, v: &Value) -> Result<(), String> {
    match key {
        "timezone" => {
            let s = v.as_str().ok_or("timezone must be a string")?;
            let ok = s.eq_ignore_ascii_case("local") || s == "UTC" || s.parse::<chrono_tz::Tz>().is_ok();
            if ok { Ok(()) } else { Err(format!("timezone '{}' is not a valid IANA name, 'local' or 'UTC'", s.chars().take(64).collect::<String>())) }
        }
        "scan.intervalMinutes" | "scan.fullIntervalMinutes" => match v.as_f64() {
            Some(n) if (1.0..=1440.0).contains(&n) => Ok(()),
            _ => Err(format!("{key} must be a number between 1 and 1440")),
        },
        "scan.periodicEnabled" | "pricing.preferRouterCost" => {
            if v.is_boolean() { Ok(()) } else { Err(format!("{key} must be a boolean")) }
        }
        _ => unreachable!(),
    }
}

fn get_path<'a>(v: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(v, |c, k| c.get(k))
}

fn set_path(v: &mut Value, path: &str, val: Value) {
    let parts: Vec<&str> = path.split('.').collect();
    let mut cur = v;
    for (i, p) in parts.iter().enumerate() {
        if !cur.is_object() {
            *cur = json!({});
        }
        let m = cur.as_object_mut().unwrap();
        if i + 1 == parts.len() {
            m.insert((*p).to_string(), val);
            return;
        }
        cur = m.entry((*p).to_string()).or_insert_with(|| json!({}));
    }
}

// ---------------------------------------------------------------------------
// Tool dispatch
// ---------------------------------------------------------------------------

fn opt_str<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a.get(k).and_then(Value::as_str)
}

fn opt_bool(a: &Value, k: &str, d: bool) -> bool {
    a.get(k).and_then(Value::as_bool).unwrap_or(d)
}

fn safe_time(s: &str, field: &str) -> Result<String, String> {
    if s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '.' | '+' | '-' | ' ' | 'T' | 'Z')) {
        Ok(pct_encode(s))
    } else {
        Err(format!("{field} has unsupported characters"))
    }
}

fn stats_query(a: &Value) -> Result<String, String> {
    let mut q: Vec<String> = Vec::new();
    if let Some(s) = opt_str(a, "since") {
        q.push(format!("since={}", safe_time(s, "since")?));
    } else {
        match opt_str(a, "period").unwrap_or("today") {
            "all" => {}
            p => q.push(format!("since={p}")),
        }
    }
    if let Some(u) = opt_str(a, "until") {
        q.push(format!("until={}", safe_time(u, "until")?));
    }
    q.push(format!("groupBy={}", opt_str(a, "group_by").unwrap_or("agent")));
    q.push(format!("sort={}", opt_str(a, "sort").unwrap_or("cost")));
    q.push("live=0".into());
    Ok(q.join("&"))
}

async fn call_tool(name: &str, a: &Value, be: &dyn Backend) -> Result<Out, String> {
    match name {
        "status" => {
            let h = be.http("GET", "/api/health", None).await?;
            Ok(Out::Json(json!({"tokenlab_version": env!("CARGO_PKG_VERSION"), "mcp_protocol": PROTOCOL_LATEST, "server": h})))
        }
        "get_usage_stats" => Ok(Out::Json(be.http("GET", &format!("/api/stats?{}", stats_query(a)?), None).await?)),
        "get_cost" => Ok(Out::Json(be.http("GET", &format!("/api/cost?{}", stats_query(a)?), None).await?)),
        "get_recent_events" => {
            let limit = a.get("limit").and_then(Value::as_u64).unwrap_or(20).clamp(1, 200);
            let mut q = format!("limit={limit}&live=0");
            if let Some(ag) = opt_str(a, "agent") {
                if ag.is_empty() || !ag.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')) {
                    return Err("agent must match [A-Za-z0-9_.-]+".into());
                }
                q.push_str(&format!("&agent={ag}"));
            }
            if let Some(s) = opt_str(a, "since") {
                q.push_str(&format!("&since={}", safe_time(s, "since")?));
            }
            if let Some(s) = opt_str(a, "until") {
                q.push_str(&format!("&until={}", safe_time(s, "until")?));
            }
            Ok(Out::Json(be.http("GET", &format!("/api/events?{q}"), None).await?))
        }
        "get_agents_status" => Ok(Out::Json(be.http("GET", "/api/agents", None).await?)),
        "trigger_scan" => {
            let path = if opt_bool(a, "wait", false) { "/api/scan" } else { "/api/scan?async=1" };
            Ok(Out::Json(be.http("POST", path, None).await?))
        }
        "get_pricing" => Ok(Out::Json(be.http("GET", "/api/pricing", None).await?)),
        "set_pricing_overrides" => {
            let rates = a.get("custom_rates").and_then(Value::as_object).ok_or("custom_rates must be an object")?;
            let mut out = Map::new();
            for (k, v) in rates {
                if k.trim().is_empty() || k.chars().count() > 128 {
                    return Err("model ids must be 1..128 characters".into());
                }
                let mut e = Map::new();
                for (src, dst) in [("input", "inputPer1M"), ("output", "outputPer1M"), ("cacheRead", "cacheReadPer1M"), ("cacheWrite", "cacheWritePer1M")] {
                    if let Some(n) = v.get(src).and_then(Value::as_f64) {
                        if !n.is_finite() || !(0.0..=1e6).contains(&n) {
                            return Err(format!("{k}.{src} must be a finite number between 0 and 1e6"));
                        }
                        e.insert(dst.into(), json!(n));
                    }
                }
                out.insert(k.trim().to_string(), Value::Object(e));
            }
            let replace = opt_str(a, "mode") == Some("replace");
            let body = json!({"customRates": out, "replace": replace});
            Ok(Out::Json(be.http("PUT", "/api/pricing", Some(body)).await?))
        }
        "get_config" => Ok(Out::Json(redact_config(&be.http("GET", "/api/config", None).await?))),
        "update_config" => update_config(a, be).await,
        "get_design_brief" => Ok(Out::Text(DESIGN_MD.to_string())),
        "get_contributing" => Ok(Out::Text(CONTRIBUTING_MD.to_string())),
        "project_map" => Ok(Out::Text(PROJECT_MAP.to_string())),
        "environment_info" => {
            let reachable = be.http("GET", "/api/health", None).await.is_ok();
            Ok(Out::Json(json!({
                "tokenlab_version": env!("CARGO_PKG_VERSION"),
                "os": std::env::consts::OS,
                "arch": std::env::consts::ARCH,
                "mcp_protocol": PROTOCOL_LATEST,
                "server_reachable": reachable,
                "gh_installed": be.gh_available()
            })))
        }
        "draft_issue" => {
            let d = build_draft(opt_str(a, "kind").unwrap_or(""), opt_str(a, "title").unwrap_or(""), opt_str(a, "body").unwrap_or(""), opt_bool(a, "include_environment", true))?;
            Ok(Out::Json(d.to_json()))
        }
        "create_issue" => create_issue(a, be).await,
        _ => Err(format!("unknown tool {name}")),
    }
}

async fn update_config(a: &Value, be: &dyn Backend) -> Result<Out, String> {
    let mut leaves = Vec::new();
    flatten("", a.get("changes").unwrap_or(&Value::Null), &mut leaves);
    if leaves.is_empty() {
        return Err(format!("no changes given. Allowed keys: {}", ALLOWED_KEYS.join(", ")));
    }
    for (k, v) in &leaves {
        if !ALLOWED_KEYS.contains(&k.as_str()) {
            return Err(format!("'{k}' cannot be changed through MCP. Allowed keys: {}", ALLOWED_KEYS.join(", ")));
        }
        check_config_value(k, v)?;
    }
    let cur = be.http("GET", "/api/config", None).await?;
    let mut next = cur.clone();
    let mut diff = Map::new();
    for (k, v) in &leaves {
        let before = get_path(&cur, k).cloned().unwrap_or(Value::Null);
        diff.insert(k.clone(), json!({"before": before, "after": v}));
        set_path(&mut next, k, v.clone());
    }
    // Only the touched sections are sent, each merged onto the current values.
    let mut body = Map::new();
    body.insert("timezone".into(), next.get("timezone").cloned().unwrap_or_else(|| json!("local")));
    for sec in ["scan", "pricing"] {
        if leaves.iter().any(|(k, _)| k.starts_with(&format!("{sec}."))) {
            if let Some(v) = next.get(sec) {
                body.insert(sec.into(), v.clone());
            }
        }
    }
    be.http("PUT", "/api/config", Some(Value::Object(body))).await?;
    Ok(Out::Json(json!({"ok": true, "changed": diff})))
}

async fn create_issue(a: &Value, be: &dyn Backend) -> Result<Out, String> {
    let kind = opt_str(a, "kind").unwrap_or("");
    let include = opt_bool(a, "include_environment", true);
    let d = build_draft(kind, opt_str(a, "title").unwrap_or(""), opt_str(a, "body").unwrap_or(""), include)?;
    if !opt_bool(a, "confirm", false) {
        return Ok(Out::Json(json!({
            "sent": false,
            "url": d.url,
            "message": "Nothing was sent. Show the draft to the user; to submit, call create_issue again with confirm=true and draft_markdown set to the exact markdown from draft_issue."
        })));
    }
    if opt_str(a, "draft_markdown") != Some(d.markdown.as_str()) {
        return Err("draft mismatch, call draft_issue first and pass its exact markdown as draft_markdown".into());
    }
    if !be.gh_available() {
        return Ok(Out::Json(json!({
            "sent": false,
            "url": d.url,
            "message": "The gh CLI is not installed. Open this URL to submit the issue manually."
        })));
    }
    match be.gh_create_issue(&d.title, &d.markdown).await {
        Ok(url) => Ok(Out::Json(json!({"sent": true, "url": url.trim()}))),
        Err(e) => {
            let (e, _) = scrub(&e);
            Err(format!("gh failed: {e}\nSubmit manually: {}", d.url))
        }
    }
}

// ---------------------------------------------------------------------------
// Protocol core
// ---------------------------------------------------------------------------

fn resources() -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    vec![
        ("tokenlab://design", "design", "UI design brief", DESIGN_MD),
        ("tokenlab://contributing", "contributing", "Contribution guide", CONTRIBUTING_MD),
        ("tokenlab://project-map", "project-map", "Repo layout and build steps", PROJECT_MAP),
    ]
}

fn tune_prompt(goal: &str) -> String {
    format!(
        "Goal: {goal}\n\n1. Call project_map and get_design_brief to learn the layout and design rules.\n2. Make the change in the user's local TokenLab checkout, rebuild and run the tests.\n3. When it works, call draft_issue (kind feature, ui, bug, parser or pricing) summarizing the change, show the draft to the user, and only call create_issue with confirm=true if they agree."
    )
}

/// Parse one raw line and handle it. Returns the serialized single-line reply.
pub async fn handle_line(line: &str, be: &dyn Backend, st: &mut State) -> Option<String> {
    if line.len() > MAX_LINE_BYTES {
        return Some(rpc_err(Value::Null, -32600, "Request too large").to_string());
    }
    let msg: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => return Some(rpc_err(Value::Null, -32700, format!("Parse error: {e}")).to_string()),
    };
    handle_message(&msg, be, st).await.map(|v| v.to_string())
}

/// Pure JSON-RPC core. Returns None for notifications.
pub async fn handle_message(msg: &Value, be: &dyn Backend, st: &mut State) -> Option<Value> {
    if msg.is_array() {
        return Some(rpc_err(Value::Null, -32600, "Batch requests are not supported"));
    }
    let Some(o) = msg.as_object() else {
        return Some(rpc_err(Value::Null, -32600, "Invalid Request"));
    };
    let id = o.get("id").cloned();
    if matches!(id, Some(Value::Bool(_) | Value::Array(_) | Value::Object(_))) {
        return Some(rpc_err(Value::Null, -32600, "Invalid Request: id must be a string or number"));
    }
    if o.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Some(rpc_err(id.unwrap_or(Value::Null), -32600, "Invalid Request: jsonrpc must be \"2.0\""));
    }
    let Some(method) = o.get("method").and_then(Value::as_str) else {
        // A response from the client (to a ping etc.) must be ignored, never answered.
        if o.contains_key("result") || o.contains_key("error") {
            return None;
        }
        return id.map(|i| rpc_err(i, -32600, "Invalid Request: method missing"));
    };
    let params = o.get("params").cloned().unwrap_or(Value::Null);
    let Some(id) = id else {
        if method == "notifications/initialized" {
            st.initialized = true;
        }
        return None;
    };

    if !st.initialized && method != "initialize" && method != "ping" {
        return Some(rpc_err(id, -32002, "Server not initialized"));
    }
    let p = |k: &str| params.get(k);

    Some(match method {
        "initialize" => {
            let want = p("protocolVersion").and_then(Value::as_str).unwrap_or("");
            let ver = if SUPPORTED.contains(&want) { want } else { PROTOCOL_LATEST };
            st.initialized = true;
            st.version = ver.to_string();
            rpc_ok(id, json!({
                "protocolVersion": ver,
                "capabilities": {"tools": {"listChanged": false}, "resources": {}, "prompts": {}},
                "serverInfo": {"name": "tokenlab", "version": env!("CARGO_PKG_VERSION")},
                "instructions": INSTRUCTIONS
            }))
        }
        "ping" => rpc_ok(id, json!({})),
        "tools/list" => rpc_ok(id, json!({"tools": tool_defs()})),
        "tools/call" => {
            let Some(name) = p("name").and_then(Value::as_str) else {
                return Some(rpc_err(id, -32602, "Invalid params: name required"));
            };
            let Some(def) = TOOLS.iter().find(|t| t["name"] == name) else {
                return Some(rpc_err(id, -32602, format!("Unknown tool: {name}")));
            };
            let args = match p("arguments") {
                None | Some(Value::Null) => json!({}),
                Some(a) => a.clone(),
            };
            if let Err(e) = validate(&def["inputSchema"], &args, "arguments") {
                return Some(rpc_err(id, -32602, format!("Invalid params: {e}")));
            }
            match call_tool(name, &args, be).await {
                Ok(Out::Json(v)) => rpc_ok(id, tool_json(v)),
                Ok(Out::Text(t)) => rpc_ok(id, tool_text(t, None)),
                Err(e) => rpc_ok(id, tool_error(e)),
            }
        }
        "resources/list" => rpc_ok(id, json!({"resources": resources().iter().map(|(uri, name, desc, _)| json!({"uri": uri, "name": name, "description": desc, "mimeType": "text/markdown"})).collect::<Vec<_>>()})),
        "resources/read" => {
            let uri = p("uri").and_then(Value::as_str).unwrap_or("");
            match resources().into_iter().find(|r| r.0 == uri) {
                Some((u, _, _, text)) => rpc_ok(id, json!({"contents": [{"uri": u, "mimeType": "text/markdown", "text": text}]})),
                None => rpc_err(id, -32602, format!("Unknown resource: {uri}")),
            }
        }
        "prompts/list" => rpc_ok(id, json!({"prompts": [{
            "name": "tune_tokenlab",
            "description": "Customize TokenLab to a goal, then propose the change upstream.",
            "arguments": [{"name": "goal", "description": "What you want to change", "required": true}]
        }]})),
        "prompts/get" => {
            if p("name").and_then(Value::as_str) != Some("tune_tokenlab") {
                return Some(rpc_err(id, -32602, "Unknown prompt"));
            }
            let goal = params.get("arguments").and_then(|a| a.get("goal")).and_then(Value::as_str).unwrap_or("(describe your goal)");
            rpc_ok(id, json!({
                "description": "Tune TokenLab",
                "messages": [{"role": "user", "content": {"type": "text", "text": tune_prompt(goal)}}]
            }))
        }
        _ => rpc_err(id, -32601, format!("Method not found: {method}")),
    })
}

// ---------------------------------------------------------------------------
// Real backend (loopback HTTP + gh)
// ---------------------------------------------------------------------------

pub struct LocalBackend {
    client: reqwest::Client,
    port: u16,
}

impl LocalBackend {
    pub fn new(port: u16) -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(2))
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("http client");
        Self { client, port }
    }
}

fn gh_cmd() -> std::process::Command {
    let mut c = std::process::Command::new("gh");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

impl Backend for LocalBackend {
    fn http<'a>(&'a self, method: &'a str, path_query: &'a str, body: Option<Value>) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            if !path_query.starts_with("/api/") {
                return Err("only /api/ paths are allowed".into());
            }
            let url = format!("http://127.0.0.1:{}{}", self.port, path_query);
            let long = method == "POST" && path_query.starts_with("/api/scan") && !path_query.contains("async=1");
            let timeout = Duration::from_secs(if long { 120 } else { 15 });
            let m = reqwest::Method::from_bytes(method.as_bytes()).map_err(|e| e.to_string())?;
            let mut rb = self.client.request(m, &url).timeout(timeout);
            if let Some(b) = body {
                rb = rb.json(&b);
            }
            let mut resp = rb.send().await.map_err(|e| {
                if e.is_connect() {
                    format!("TokenLab server is not running on 127.0.0.1:{}. Start it with: tokenlab serve", self.port)
                } else if e.is_timeout() {
                    format!("TokenLab server did not answer within {} s; it may still be scanning. Retry shortly.", timeout.as_secs())
                } else {
                    format!("request failed: {e}")
                }
            })?;
            let status = resp.status();
            let mut raw: Vec<u8> = Vec::new();
            while let Some(c) = resp.chunk().await.map_err(|e| format!("read failed: {e}"))? {
                if raw.len() + c.len() > 16 * 1024 * 1024 {
                    return Err("response from TokenLab server exceeded 16 MiB; narrow the query".into());
                }
                raw.extend_from_slice(&c);
            }
            let text = String::from_utf8_lossy(&raw).into_owned();
            if status.as_u16() == 503 {
                return Err("TokenLab server is still starting (not ready). Retry in a few seconds.".into());
            }
            if !status.is_success() {
                let snippet: String = text.chars().take(500).collect();
                return Err(format!("HTTP {}: {}", status.as_u16(), snippet));
            }
            Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
        })
    }

    fn gh_available(&self) -> bool {
        static GH: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *GH.get_or_init(|| {
            gh_cmd()
                .arg("--version")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .map_or(false, |s| s.success())
        })
    }

    fn gh_create_issue<'a>(&'a self, title: &'a str, body: &'a str) -> BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let mut cmd = tokio::process::Command::new("gh");
            #[cfg(windows)]
            cmd.creation_flags(0x0800_0000);
            cmd.args(["issue", "create", "--repo", REPO, "--title", title, "--body-file", "-"])
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .kill_on_drop(true);
            let mut child = cmd.spawn().map_err(|e| format!("cannot start gh: {e}"))?;
            if let Some(mut si) = child.stdin.take() {
                si.write_all(body.as_bytes()).await.map_err(|e| e.to_string())?;
            }
            let out = tokio::time::timeout(Duration::from_secs(30), child.wait_with_output())
                .await
                .map_err(|_| "gh timed out after 30 s".to_string())?
                .map_err(|e| e.to_string())?;
            if !out.status.success() {
                return Err(String::from_utf8_lossy(&out.stderr).trim().chars().take(500).collect());
            }
            let so = String::from_utf8_lossy(&out.stdout);
            Ok(so.lines().rev().find(|l| l.starts_with("http")).unwrap_or(so.trim()).to_string())
        })
    }
}

// ---------------------------------------------------------------------------
// stdio loop
// ---------------------------------------------------------------------------

/// Reads one line, capped at MAX_LINE_BYTES. `None` = EOF; `Some(true)` = the
/// line was oversized and has been discarded.
fn read_line_capped<R: std::io::BufRead>(r: &mut R, buf: &mut Vec<u8>) -> std::io::Result<Option<bool>> {
    use std::io::{BufRead, Read};
    buf.clear();
    let mut oversize = false;
    loop {
        let mut chunk = Vec::new();
        let n = (&mut *r).take(MAX_LINE_BYTES as u64 + 1).read_until(b'\n', &mut chunk)?;
        if n == 0 {
            return Ok(if buf.is_empty() && !oversize { None } else { Some(oversize) });
        }
        let ended = chunk.last() == Some(&b'\n');
        if !oversize {
            buf.extend_from_slice(&chunk);
            if buf.len() > MAX_LINE_BYTES {
                oversize = true;
                buf.clear();
            }
        }
        if ended {
            return Ok(Some(oversize));
        }
    }
}

/// Port order: explicit arg, `TOKENLAB_PORT`, 3737. The caller may fold the
/// configured port in by passing it as `port`.
pub fn resolve_port(port: Option<u16>) -> u16 {
    port.or_else(|| std::env::var("TOKENLAB_PORT").ok().and_then(|s| s.trim().parse::<u16>().ok()).filter(|p| *p != 0))
        .unwrap_or(DEFAULT_PORT)
}

pub async fn run_stdio(port: Option<u16>) -> anyhow::Result<i32> {
    use std::io::Write;
    let port = resolve_port(port);
    let be = LocalBackend::new(port);
    let mut st = State::default();
    // Blocking stdin lives on its own thread (tokio's io-std feature is not enabled).
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Option<Vec<u8>>>(16);
    std::thread::spawn(move || {
        let mut reader = std::io::BufReader::new(std::io::stdin());
        let mut buf = Vec::new();
        loop {
            match read_line_capped(&mut reader, &mut buf) {
                Ok(Some(false)) => {
                    if tx.blocking_send(Some(std::mem::take(&mut buf))).is_err() {
                        return;
                    }
                }
                Ok(Some(true)) => {
                    if tx.blocking_send(Some(Vec::new())).is_err() {
                        return;
                    }
                }
                _ => {
                    let _ = tx.blocking_send(None);
                    return;
                }
            }
        }
    });
    eprintln!("[tokenlab-mcp] ready, backend 127.0.0.1:{port}");
    while let Some(Some(raw)) = rx.recv().await {
        let reply = if raw.is_empty() {
            // Empty marker from the reader means an oversized line was dropped.
            Some(rpc_err(Value::Null, -32600, "Request too large").to_string())
        } else {
            let line = String::from_utf8_lossy(&raw);
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            handle_line(line, &be, &mut st).await
        };
        if let Some(r) = reply {
            let mut o = std::io::stdout().lock();
            o.write_all(r.as_bytes())?;
            o.write_all(b"\n")?;
            o.flush()?;
        }
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrub_basics() {
        let (s, c) = scrub(r"see C:\Users\bob\x.log and bob@example.com token ghp_abcdefghijklmnopqrstuvwxyz0123");
        assert!(!s.contains("bob") && !s.contains("ghp_"));
        assert!(c.contains(&"email") && c.contains(&"home_path"));
        assert_eq!(scrub("127.0.0.1 ok").0, "127.0.0.1 ok");
    }

    #[test]
    fn encode() {
        assert_eq!(pct_encode("a b&c"), "a%20b%26c");
    }
}
