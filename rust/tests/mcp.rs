//! Tests for the MCP core. Drives `handle_line` / `handle_message` with a mock
//! backend: no stdio, no network.
//!
//! The module is included by path so these tests compile whether or not
//! `pub mod mcp;` has been added to lib.rs yet.
#![allow(dead_code)]

#[allow(dead_code)]
#[path = "../src/mcp.rs"]
mod mcp;

use mcp::*;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

struct Mock {
    routes: Mutex<Vec<(String, Value)>>,
    calls: Mutex<Vec<(String, String, Option<Value>)>>,
    err: Mutex<Option<String>>,
    gh: bool,
    gh_calls: AtomicUsize,
}

impl Mock {
    fn new() -> Self {
        Mock { routes: Mutex::new(vec![]), calls: Mutex::new(vec![]), err: Mutex::new(None), gh: true, gh_calls: AtomicUsize::new(0) }
    }
    fn route(self, key: &str, v: Value) -> Self {
        self.routes.lock().unwrap().push((key.to_string(), v));
        self
    }
    fn last_call(&self) -> (String, String, Option<Value>) {
        self.calls.lock().unwrap().last().cloned().expect("no backend call")
    }
}

impl Backend for Mock {
    fn http<'a>(&'a self, method: &'a str, pq: &'a str, body: Option<Value>) -> futures::future::BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            self.calls.lock().unwrap().push((method.to_string(), pq.to_string(), body));
            if let Some(e) = self.err.lock().unwrap().clone() {
                return Err(e);
            }
            let key = format!("{} {}", method, pq.split('?').next().unwrap());
            let hit = self.routes.lock().unwrap().iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone());
            Ok(hit.unwrap_or_else(|| json!({"ok": true})))
        })
    }
    fn gh_available(&self) -> bool {
        self.gh
    }
    fn gh_create_issue<'a>(&'a self, _t: &'a str, _b: &'a str) -> futures::future::BoxFuture<'a, Result<String, String>> {
        Box::pin(async move {
            self.gh_calls.fetch_add(1, Ordering::SeqCst);
            Ok("https://github.com/quangminh1212/TokenLab/issues/1".to_string())
        })
    }
}

async fn send(be: &Mock, st: &mut State, v: Value) -> Option<Value> {
    handle_message(&v, be, st).await
}

async fn ready() -> (Mock, State) {
    let be = Mock::new();
    let mut st = State::default();
    let r = send(&be, &mut st, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}})).await;
    assert!(r.is_some());
    (be, st)
}

async fn call(be: &Mock, st: &mut State, name: &str, args: Value) -> Value {
    send(be, st, json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":name,"arguments":args}})).await.unwrap()
}

fn text(r: &Value) -> String {
    r["result"]["content"][0]["text"].as_str().unwrap_or("").to_string()
}

fn is_err(r: &Value) -> bool {
    r["result"]["isError"] == true
}

// ---- protocol ----

#[tokio::test]
async fn initialize_echoes_supported_version() {
    let be = Mock::new();
    let mut st = State::default();
    let r = send(&be, &mut st, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05"}})).await.unwrap();
    assert_eq!(r["result"]["protocolVersion"], "2024-11-05");
    assert_eq!(r["result"]["serverInfo"]["name"], "tokenlab");
    assert!(r["result"]["capabilities"]["tools"].is_object());
    assert!(r["result"]["instructions"].as_str().unwrap().contains("[WRITE]"));
}

#[tokio::test]
async fn initialize_unknown_version_gets_latest() {
    let be = Mock::new();
    let mut st = State::default();
    let r = send(&be, &mut st, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"1999-01-01"}})).await.unwrap();
    assert_eq!(r["result"]["protocolVersion"], PROTOCOL_LATEST);
}

#[tokio::test]
async fn initialized_notification_and_ping() {
    let (be, mut st) = ready().await;
    assert!(send(&be, &mut st, json!({"jsonrpc":"2.0","method":"notifications/initialized"})).await.is_none());
    let r = send(&be, &mut st, json!({"jsonrpc":"2.0","id":2,"method":"ping"})).await.unwrap();
    assert_eq!(r["result"], json!({}));
}

#[tokio::test]
async fn not_initialized_gate() {
    let be = Mock::new();
    let mut st = State::default();
    let r = send(&be, &mut st, json!({"jsonrpc":"2.0","id":1,"method":"tools/list"})).await.unwrap();
    assert_eq!(r["error"]["code"], -32002);
    let r = send(&be, &mut st, json!({"jsonrpc":"2.0","id":2,"method":"ping"})).await.unwrap();
    assert_eq!(r["result"], json!({}));
}

#[tokio::test]
async fn tools_list_shape() {
    let (be, mut st) = ready().await;
    let r = send(&be, &mut st, json!({"jsonrpc":"2.0","id":3,"method":"tools/list"})).await.unwrap();
    let tools = r["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 16);
    let writes = ["trigger_scan", "set_pricing_overrides", "update_config", "create_issue"];
    for t in tools {
        let name = t["name"].as_str().unwrap();
        assert_eq!(t["inputSchema"]["type"], "object", "{name}");
        assert_eq!(t["inputSchema"]["additionalProperties"], false, "{name}");
        assert!(!t["description"].as_str().unwrap().is_empty());
        let a = &t["annotations"];
        assert!(a["readOnlyHint"].is_boolean() && a["destructiveHint"].is_boolean() && a["idempotentHint"].is_boolean());
        assert_eq!(a["openWorldHint"], name == "create_issue", "{name}");
        if writes.contains(&name) {
            assert_eq!(a["readOnlyHint"], false, "{name}");
            assert!(t["description"].as_str().unwrap().starts_with("[WRITE]"), "{name}");
        } else {
            assert_eq!(a["readOnlyHint"], true, "{name}");
            assert!(!t["description"].as_str().unwrap().starts_with("[WRITE]"), "{name}");
        }
    }
    let spo = tools.iter().find(|t| t["name"] == "set_pricing_overrides").unwrap();
    assert_eq!(spo["annotations"]["destructiveHint"], true);
}

#[tokio::test]
async fn malformed_input_errors() {
    let be = Mock::new();
    let mut st = State::default();
    let r: Value = serde_json::from_str(&handle_line("{not json", &be, &mut st).await.unwrap()).unwrap();
    assert_eq!(r["error"]["code"], -32700);
    assert!(r["id"].is_null());
    let r: Value = serde_json::from_str(&handle_line(r#"[{"jsonrpc":"2.0","id":1,"method":"ping"}]"#, &be, &mut st).await.unwrap()).unwrap();
    assert_eq!(r["error"]["code"], -32600);
    let r: Value = serde_json::from_str(&handle_line(r#"{"id":1,"method":"ping"}"#, &be, &mut st).await.unwrap()).unwrap();
    assert_eq!(r["error"]["code"], -32600);
    let r: Value = serde_json::from_str(&handle_line("42", &be, &mut st).await.unwrap()).unwrap();
    assert_eq!(r["error"]["code"], -32600);
}

#[tokio::test]
async fn oversized_line_rejected() {
    let be = Mock::new();
    let mut st = State::default();
    let big = format!("{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"{}\"}}", "x".repeat(MAX_LINE_BYTES + 10));
    let r: Value = serde_json::from_str(&handle_line(&big, &be, &mut st).await.unwrap()).unwrap();
    assert_eq!(r["error"]["code"], -32600);
}

#[tokio::test]
async fn unknown_method_and_notification() {
    let (be, mut st) = ready().await;
    let r = send(&be, &mut st, json!({"jsonrpc":"2.0","id":"abc","method":"nope/nothing"})).await.unwrap();
    assert_eq!(r["error"]["code"], -32601);
    assert_eq!(r["id"], "abc");
    assert!(send(&be, &mut st, json!({"jsonrpc":"2.0","method":"notifications/whatever"})).await.is_none());
}

#[tokio::test]
async fn client_responses_ignored_and_bad_ids_rejected() {
    let (be, mut st) = ready().await;
    assert!(send(&be, &mut st, json!({"jsonrpc":"2.0","id":7,"result":{}})).await.is_none());
    assert!(send(&be, &mut st, json!({"jsonrpc":"2.0","id":7,"error":{"code":-1,"message":"x"}})).await.is_none());
    let r = send(&be, &mut st, json!({"jsonrpc":"2.0","id":{"a":1},"method":"ping"})).await.unwrap();
    assert_eq!(r["error"]["code"], -32600);
    assert!(r["id"].is_null());
}

#[tokio::test]
async fn responses_are_single_line() {
    let (be, mut st) = ready().await;
    for m in ["tools/list", "resources/list", "prompts/list", "ping"] {
        let s = handle_line(&json!({"jsonrpc":"2.0","id":1,"method":m}).to_string(), &be, &mut st).await.unwrap();
        assert!(!s.contains('\n'), "{m}");
    }
    let s = handle_line(&json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"get_design_brief","arguments":{}}}).to_string(), &be, &mut st).await.unwrap();
    assert!(!s.contains('\n'));
}

// ---- tool calls ----

#[tokio::test]
async fn unknown_tool_and_bad_args() {
    let (be, mut st) = ready().await;
    let r = call(&be, &mut st, "nope", json!({})).await;
    assert_eq!(r["error"]["code"], -32602);
    let r = call(&be, &mut st, "draft_issue", json!({"kind":"bug","title":"t"})).await;
    assert_eq!(r["error"]["code"], -32602, "missing body");
    let r = call(&be, &mut st, "get_recent_events", json!({"limit":"ten"})).await;
    assert_eq!(r["error"]["code"], -32602);
    let r = call(&be, &mut st, "status", json!({"extra": 1})).await;
    assert_eq!(r["error"]["code"], -32602, "extra property");
    assert!(be.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn usage_stats_query_per_period() {
    let (be, mut st) = ready().await;
    for (args, want) in [
        (json!({}), "/api/stats?since=today&groupBy=agent&sort=cost&live=0"),
        (json!({"period":"7d","group_by":"model"}), "/api/stats?since=7d&groupBy=model&sort=cost&live=0"),
        (json!({"period":"30d","sort":"tokens"}), "/api/stats?since=30d&groupBy=agent&sort=tokens&live=0"),
        (json!({"period":"24h"}), "/api/stats?since=24h&groupBy=agent&sort=cost&live=0"),
        (json!({"period":"all"}), "/api/stats?groupBy=agent&sort=cost&live=0"),
        (json!({"since":"2026-01-01","until":"2026-02-01"}), "/api/stats?since=2026-01-01&until=2026-02-01&groupBy=agent&sort=cost&live=0"),
    ] {
        let r = call(&be, &mut st, "get_usage_stats", args).await;
        assert!(!is_err(&r));
        assert_eq!(be.last_call().1, want);
        assert_eq!(be.last_call().0, "GET");
    }
    call(&be, &mut st, "get_cost", json!({"period":"7d"})).await;
    assert!(be.last_call().1.starts_with("/api/cost?since=7d"));
}

#[tokio::test]
async fn recent_events_limit() {
    let (be, mut st) = ready().await;
    let r = call(&be, &mut st, "get_recent_events", json!({"limit": 500})).await;
    assert!(r["error"]["code"] == -32602 || is_err(&r));
    call(&be, &mut st, "get_recent_events", json!({"agent":"claude-code","limit":5})).await;
    assert_eq!(be.last_call().1, "/api/events?limit=5&live=0&agent=claude-code");
    let r = call(&be, &mut st, "get_recent_events", json!({"agent":"a&b=c"})).await;
    assert!(is_err(&r));
}

#[tokio::test]
async fn backend_error_is_tool_error() {
    let (be, mut st) = ready().await;
    *be.err.lock().unwrap() = Some("TokenLab server is not running on 127.0.0.1:3737. Start it with: tokenlab serve".into());
    let r = call(&be, &mut st, "get_usage_stats", json!({})).await;
    assert!(is_err(&r));
    assert!(text(&r).contains("tokenlab serve"));
}

#[tokio::test]
async fn large_output_truncated() {
    let big = "z ".repeat(150_000);
    let be = Mock::new().route("GET /api/agents", json!({"blob": big}));
    let mut st = State::default();
    send(&be, &mut st, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}})).await;
    let r = call(&be, &mut st, "get_agents_status", json!({})).await;
    let t = text(&r);
    assert!(t.contains("truncated") && t.contains("narrow the query"));
    assert!(t.len() < MAX_OUTPUT_BYTES + 200);
    assert!(r["result"].get("structuredContent").is_none());
}

#[tokio::test]
async fn trigger_scan_async_default() {
    let (be, mut st) = ready().await;
    call(&be, &mut st, "trigger_scan", json!({})).await;
    assert_eq!(be.last_call().0, "POST");
    assert_eq!(be.last_call().1, "/api/scan?async=1");
    call(&be, &mut st, "trigger_scan", json!({"wait": true})).await;
    assert_eq!(be.last_call().1, "/api/scan");
}

#[tokio::test]
async fn get_config_redacts() {
    let cfg = json!({"timezone":"local","configPath":"C:\\Users\\bob\\cfg.json","backup":{"githubToken":"ghp_secret","gistId":"abc123","gistUrl":"https://gist.github.com/x","hasGithubToken":true,"autoDaily":true}});
    let be = Mock::new().route("GET /api/config", cfg);
    let mut st = State::default();
    send(&be, &mut st, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}})).await;
    let r = call(&be, &mut st, "get_config", json!({})).await;
    let t = text(&r);
    assert!(!t.contains("ghp_secret") && !t.contains("abc123") && !t.contains("gist.github.com") && !t.contains("bob"));
    let b = &r["result"]["structuredContent"]["backup"];
    assert_eq!(b["githubToken"], "<redacted>");
    assert_eq!(b["gistId"], "set");
    assert_eq!(b["hasGithubToken"], true);
}

fn cfg_route() -> Mock {
    Mock::new().route(
        "GET /api/config",
        json!({"timezone":"local","host":"127.0.0.1","port":3737,"scan":{"intervalMinutes":10,"fullIntervalMinutes":60},"pricing":{"preferRouterCost":true,"customRates":{}},"backup":{"githubToken":"t"}}),
    )
}

#[tokio::test]
async fn update_config_allowlist() {
    let be = cfg_route();
    let mut st = State::default();
    send(&be, &mut st, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}})).await;
    for changes in [json!({"backup":{"githubToken":"x"}}), json!({"host":"0.0.0.0"}), json!({"port":1}), json!({"backup.githubToken":"x"}), json!({"rateLimit":{"windows":"1/1s"}}), json!({})] {
        let r = call(&be, &mut st, "update_config", json!({"changes": changes})).await;
        assert!(is_err(&r), "{changes}");
    }
    assert!(text(&call(&be, &mut st, "update_config", json!({"changes":{"host":"x"}})).await).contains("Allowed keys"));
    assert!(be.calls.lock().unwrap().iter().all(|c| c.0 != "PUT"));
}

#[tokio::test]
async fn update_config_merges() {
    let be = cfg_route();
    let mut st = State::default();
    send(&be, &mut st, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}})).await;
    let r = call(&be, &mut st, "update_config", json!({"changes":{"timezone":"Asia/Ho_Chi_Minh","scan.intervalMinutes":5}})).await;
    assert!(!is_err(&r), "{}", text(&r));
    let (m, p, body) = be.last_call();
    assert_eq!((m.as_str(), p.as_str()), ("PUT", "/api/config"));
    let body = body.unwrap();
    assert_eq!(body["timezone"], "Asia/Ho_Chi_Minh");
    assert_eq!(body["scan"]["intervalMinutes"], 5);
    assert_eq!(body["scan"]["fullIntervalMinutes"], 60, "existing field preserved");
    assert!(body.get("backup").is_none() && body.get("host").is_none() && body.get("port").is_none());
    let d = &r["result"]["structuredContent"]["changed"];
    assert_eq!(d["scan.intervalMinutes"]["before"], 10);
    assert_eq!(d["scan.intervalMinutes"]["after"], 5);
    // nested form works too
    let r = call(&be, &mut st, "update_config", json!({"changes":{"pricing":{"preferRouterCost":false}}})).await;
    assert!(!is_err(&r));
    assert_eq!(be.last_call().2.unwrap()["pricing"]["preferRouterCost"], false);
}

#[tokio::test]
async fn update_config_rejects_bad_values() {
    let be = cfg_route();
    let mut st = State::default();
    send(&be, &mut st, json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}})).await;
    for changes in [json!({"scan.intervalMinutes": 0}), json!({"scan.intervalMinutes": 5000}), json!({"scan.fullIntervalMinutes":"x"}), json!({"timezone":"Mars/Base"}), json!({"scan.periodicEnabled":"yes"})] {
        let r = call(&be, &mut st, "update_config", json!({"changes": changes})).await;
        assert!(is_err(&r), "{changes}");
    }
    assert!(be.calls.lock().unwrap().iter().all(|c| c.0 != "PUT"));
}

#[tokio::test]
async fn set_pricing_validation_and_body() {
    let (be, mut st) = ready().await;
    let r = call(&be, &mut st, "set_pricing_overrides", json!({"custom_rates":{"m":{"input":-1,"output":1}}})).await;
    assert!(r["error"]["code"] == -32602 || is_err(&r));
    let r = call(&be, &mut st, "set_pricing_overrides", json!({"custom_rates":{"m":{"input":1e9,"output":1}}})).await;
    assert!(r["error"]["code"] == -32602 || is_err(&r));
    let r = call(&be, &mut st, "set_pricing_overrides", json!({"custom_rates":{ "k".repeat(200): {"input":1,"output":1}}})).await;
    assert!(is_err(&r));
    assert!(be.calls.lock().unwrap().is_empty());
    let r = call(&be, &mut st, "set_pricing_overrides", json!({"custom_rates":{"my-model":{"input":1.5,"output":3,"cacheRead":0.1}}})).await;
    assert!(!is_err(&r));
    let b = be.last_call().2.unwrap();
    assert_eq!(b["customRates"]["my-model"]["inputPer1M"], 1.5);
    assert_eq!(b["customRates"]["my-model"]["cacheReadPer1M"], 0.1);
    assert_eq!(b["replace"], false);
    call(&be, &mut st, "set_pricing_overrides", json!({"custom_rates":{},"mode":"replace"})).await;
    let b = be.last_call().2.unwrap();
    assert_eq!(b["replace"], true);
    assert!(b["customRates"].is_object());
}

#[tokio::test]
async fn static_text_tools() {
    let (be, mut st) = ready().await;
    assert_eq!(text(&call(&be, &mut st, "get_design_brief", json!({})).await), include_str!("../../docs/DESIGN.md"));
    assert_eq!(text(&call(&be, &mut st, "get_contributing", json!({})).await), include_str!("../../docs/CONTRIBUTING.md"));
    let pm = text(&call(&be, &mut st, "project_map", json!({})).await);
    assert!(pm.contains("npm run build") && pm.contains("cargo build --release"));
}

#[tokio::test]
async fn environment_info_is_private() {
    let (be, mut st) = ready().await;
    let r = call(&be, &mut st, "environment_info", json!({})).await;
    let t = text(&r);
    assert!(!t.contains(":\\") && !t.contains("/home/"));
    for n in ["USERNAME", "USER"] {
        if let Ok(u) = std::env::var(n) {
            if u.len() >= 3 {
                assert!(!t.to_lowercase().contains(&u.to_lowercase()), "{n}");
            }
        }
    }
    assert_eq!(r["result"]["structuredContent"]["server_reachable"], true);
}

// ---- scrub ----

#[test]
fn scrub_paths() {
    for p in [r"C:\Users\alice\proj\a.txt", "/home/alice/proj/a.txt", "/Users/alice/proj/a.txt"] {
        let (s, c) = scrub(&format!("error at {p} line 3"));
        assert!(!s.contains("alice"), "{s}");
        assert!(s.contains("~"));
        assert!(c.contains(&"home_path"));
    }
    assert!(!scrub(r"\\fileserver\share\x.log").0.contains("fileserver"));
}

#[test]
fn scrub_emails_tokens() {
    let (s, c) = scrub("mail me at jane.doe+x@corp.example.com");
    assert_eq!(s, "mail me at <email>");
    assert!(c.contains(&"email"));
    let samples = [
        "ghp_abcdefghijklmnopqrstuvwxyz0123456789",
        "github_pat_11ABCDEFG0123456789_abcdefghijklmnop",
        "sk-abcdefghijklmnopqrstuvwx",
        "AKIAABCDEFGHIJKLMNOP",
        "Bearer abc.def.ghi-123",
        "0123456789abcdef0123456789abcdef0123",
        "Authorization: Basic dXNlcjpwYXNz",
    ];
    for t in samples {
        let (s, c) = scrub(&format!("leak: {t} end"));
        assert!(!s.contains(t.split_whitespace().last().unwrap()) || t.starts_with("Authorization"), "{s}");
        assert!(s.contains("<redacted-token>"), "{s}");
        assert!(c.contains(&"token"));
    }
    if let Ok(u) = std::env::var("USERNAME").or_else(|_| std::env::var("USER")) {
        if u.len() >= 3 {
            let (s, _) = scrub(&format!("hello {u} there"));
            assert!(!s.contains(&u) && s.contains("<user>"));
        }
    }
}

#[test]
fn scrub_ip_and_plain() {
    let plain = "Cost looks wrong for claude-sonnet on 127.0.0.1:3737, version 1.0.8";
    let (s, c) = scrub(plain);
    assert_eq!(s, plain);
    assert!(c.is_empty());
    assert_eq!(scrub("host 192.168.1.20 up").0, "host <ip> up");
}

// ---- draft / create issue ----

#[tokio::test]
async fn draft_labels_and_validation() {
    let (be, mut st) = ready().await;
    for (k, l) in [("bug", "bug"), ("feature", "enhancement"), ("ui", "ui"), ("parser", "parser"), ("pricing", "pricing")] {
        let r = call(&be, &mut st, "draft_issue", json!({"kind":k,"title":"Hello","body":"World"})).await;
        let d = &r["result"]["structuredContent"];
        assert_eq!(d["labels"], json!([l]));
        assert_eq!(d["title"], format!("[{k}] Hello"));
        assert!(d["markdown"].as_str().unwrap().contains("### Summary"));
        assert!(d["markdown"].as_str().unwrap().contains("_Drafted via TokenLab MCP_"));
    }
    assert_eq!(call(&be, &mut st, "draft_issue", json!({"kind":"nope","title":"a","body":"b"})).await["error"]["code"], -32602);
    assert_eq!(call(&be, &mut st, "draft_issue", json!({"kind":"bug","title":"","body":"b"})).await["error"]["code"], -32602);
    assert_eq!(call(&be, &mut st, "draft_issue", json!({"kind":"bug","title":"a","body":"x".repeat(8001)})).await["error"]["code"], -32602);
    assert!(is_err(&call(&be, &mut st, "draft_issue", json!({"kind":"bug","title":"   ","body":"b"})).await));
    assert!(be.calls.lock().unwrap().is_empty(), "draft is local only");
}

#[tokio::test]
async fn draft_url_encoding_and_fallback() {
    let (be, mut st) = ready().await;
    let r = call(&be, &mut st, "draft_issue", json!({"kind":"bug","title":"a b&c","body":"line1\nline2"})).await;
    let url = r["result"]["structuredContent"]["url"].as_str().unwrap();
    assert!(url.starts_with("https://github.com/quangminh1212/TokenLab/issues/new?title="));
    assert!(url.contains("%5Bbug%5D%20a%20b%26c"));
    assert!(url.contains("&labels=bug"));
    assert!(!url.contains(' ') && !url.contains('\n'));
    let r = call(&be, &mut st, "draft_issue", json!({"kind":"bug","title":"t","body":"\u{00e9}\n".repeat(3500)})).await;
    let d = &r["result"]["structuredContent"];
    assert_eq!(d["truncated"], true);
    assert!(d["url"].as_str().unwrap().len() < 1000);
    assert!(d["markdown"].as_str().unwrap().len() > 7000);
}

#[tokio::test]
async fn draft_scrubs_secrets() {
    let (be, mut st) = ready().await;
    let body = r"crash in C:\Users\carol\app\x.rs, contact carol@mail.com token ghp_abcdefghijklmnopqrstuvwxyz0123";
    let r = call(&be, &mut st, "draft_issue", json!({"kind":"bug","title":"crash","body":body})).await;
    let d = &r["result"]["structuredContent"];
    let all = d.to_string();
    assert!(!all.contains("carol") && !all.contains("ghp_"));
    let cats = d["scrubbed"].as_array().unwrap();
    for want in ["home_path", "email", "token"] {
        assert!(cats.iter().any(|c| c == want), "{want}");
    }
}

#[tokio::test]
async fn create_issue_flow() {
    let (mut be, mut st) = ready().await;
    let args = json!({"kind":"feature","title":"Dark mode","body":"please"});
    let draft = call(&be, &mut st, "draft_issue", args.clone()).await;
    let md = draft["result"]["structuredContent"]["markdown"].as_str().unwrap().to_string();

    // no confirm: returns url, never calls gh
    let r = call(&be, &mut st, "create_issue", args.clone()).await;
    assert!(!is_err(&r));
    assert_eq!(r["result"]["structuredContent"]["sent"], false);
    assert!(r["result"]["structuredContent"]["url"].as_str().unwrap().contains("github.com/quangminh1212/TokenLab"));
    assert_eq!(be.gh_calls.load(Ordering::SeqCst), 0);

    // confirm with mismatched draft
    let mut a = args.clone();
    a["confirm"] = json!(true);
    a["draft_markdown"] = json!("something else");
    let r = call(&be, &mut st, "create_issue", a.clone()).await;
    assert!(is_err(&r) && text(&r).contains("draft_issue"));
    a.as_object_mut().unwrap().remove("draft_markdown");
    assert!(is_err(&call(&be, &mut st, "create_issue", a.clone()).await));
    assert_eq!(be.gh_calls.load(Ordering::SeqCst), 0);

    // confirm + matching draft + gh
    a["draft_markdown"] = json!(md);
    let r = call(&be, &mut st, "create_issue", a.clone()).await;
    assert!(!is_err(&r), "{}", text(&r));
    assert_eq!(r["result"]["structuredContent"]["sent"], true);
    assert_eq!(r["result"]["structuredContent"]["url"], "https://github.com/quangminh1212/TokenLab/issues/1");
    assert_eq!(be.gh_calls.load(Ordering::SeqCst), 1);

    // gh missing: url + manual hint, no gh call
    be.gh = false;
    let r = call(&be, &mut st, "create_issue", a).await;
    assert!(!is_err(&r));
    assert!(text(&r).contains("manually"));
    assert!(r["result"]["structuredContent"]["url"].as_str().unwrap().starts_with("https://github.com/"));
    assert_eq!(be.gh_calls.load(Ordering::SeqCst), 1);
}

// ---- resources and prompts ----

#[tokio::test]
async fn resources_and_prompts() {
    let (be, mut st) = ready().await;
    let r = send(&be, &mut st, json!({"jsonrpc":"2.0","id":1,"method":"resources/list"})).await.unwrap();
    let list = r["result"]["resources"].as_array().unwrap();
    assert_eq!(list.len(), 3);
    for res in list {
        assert_eq!(res["mimeType"], "text/markdown");
        let uri = res["uri"].as_str().unwrap();
        let rr = send(&be, &mut st, json!({"jsonrpc":"2.0","id":2,"method":"resources/read","params":{"uri":uri}})).await.unwrap();
        assert!(!rr["result"]["contents"][0]["text"].as_str().unwrap().is_empty(), "{uri}");
    }
    let r = send(&be, &mut st, json!({"jsonrpc":"2.0","id":3,"method":"resources/read","params":{"uri":"tokenlab://nope"}})).await.unwrap();
    assert_eq!(r["error"]["code"], -32602);
    let r = send(&be, &mut st, json!({"jsonrpc":"2.0","id":4,"method":"prompts/list"})).await.unwrap();
    assert_eq!(r["result"]["prompts"][0]["name"], "tune_tokenlab");
    let r = send(&be, &mut st, json!({"jsonrpc":"2.0","id":5,"method":"prompts/get","params":{"name":"tune_tokenlab","arguments":{"goal":"bigger fonts"}}})).await.unwrap();
    let t = r["result"]["messages"][0]["content"]["text"].as_str().unwrap();
    assert!(t.contains("bigger fonts") && t.contains("draft_issue"));
}
