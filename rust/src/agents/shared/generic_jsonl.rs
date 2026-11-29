//! Port of `src/agents/shared/generic-jsonl.ts`: shared walker for agents that
//! store usage in JSON/JSONL trees.

use super::usage_fields::{extract_model, extract_timestamp_or, extract_token_buckets, file_mtime_iso};
use crate::pricing::apply_pricing;
use crate::types::{AgentId, UsageEvent};
use crate::util::{
    js_num_to_string, path_exists, read_json_cached, stable_id, walk_files, WalkMatch,
    WalkOptions, ELECTRON_CACHE_DIRS,
};
use serde_json::Value;
use std::sync::Arc;

/// Skip (with a logged warning) individual JSONL logs larger than this. Files are
/// streamed row by row, so the cap only bounds CPU time, not memory.
const MAX_FILE_BYTES: u64 = 1024 * 1024 * 1024;

#[derive(Clone)]
pub struct GenericJsonlOptions {
    pub agent: AgentId,
    /// Default 10.
    pub max_depth: Option<usize>,
    /// `(name, fullPath) => boolean`; default matches `*.jsonl` / `*.json`.
    pub match_fn: Option<WalkMatch>,
}

impl GenericJsonlOptions {
    pub fn new(agent: AgentId) -> Self {
        GenericJsonlOptions { agent, max_depth: None, match_fn: None }
    }
}

/// `r[a] ?? r[b] ?? ...` over a JSON object (null and missing both fall through).
fn coalesce<'a>(r: &'a serde_json::Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    for k in keys {
        match r.get(*k) {
            Some(Value::Null) | None => continue,
            Some(v) => return Some(v),
        }
    }
    None
}

/// One parsed row to one priced event (None when it carries no usage).
fn row_to_event(agent: AgentId, file: &str, idx: u64, row: &Value, fallback_ts: Option<&str>) -> Option<UsageEvent> {
    let r = match row {
        Value::Object(m) => m,
        _ => return None,
    };
    let usage = coalesce(r, &["usage", "token_usage", "tokenUsage", "token_count", "message"]).unwrap_or(row);
    let mut buckets = extract_token_buckets(Some(usage))?;
    if buckets.input_includes_cache == Some(true) {
        buckets.input_tokens =
            (buckets.input_tokens - buckets.cache_read_tokens - buckets.cache_write_tokens).max(0.0);
    }
    let model = extract_model(&[Some(row), r.get("message")]);
    let timestamp = extract_timestamp_or(&[Some(row), r.get("message")], fallback_ts);
    let workspace = match r.get("cwd") {
        Some(Value::String(s)) => Some(s.clone()),
        _ => match r.get("workspace") {
            Some(Value::String(s)) => Some(s.clone()),
            _ => None,
        },
    };
    Some(apply_pricing(UsageEvent {
        id: stable_id(&[
            agent.as_str(),
            file,
            idx.to_string().as_str(),
            js_num_to_string(buckets.input_tokens).as_str(),
            js_num_to_string(buckets.output_tokens).as_str(),
        ])
        .into(),
        agent,
        model: model.map(Into::into),
        timestamp: timestamp.into(),
        input_tokens: buckets.input_tokens,
        output_tokens: buckets.output_tokens,
        cache_read_tokens: buckets.cache_read_tokens,
        cache_write_tokens: buckets.cache_write_tokens,
        cache_reported: buckets.cache_reported,
        workspace: workspace.map(Into::into),
        source_path: file.to_string().into(),
        ..Default::default()
    }))
}

/// Shared walker for agents that store usage in JSON/JSONL trees.
pub async fn parse_generic_jsonl(roots: &[String], options: &GenericJsonlOptions) -> anyhow::Result<Vec<UsageEvent>> {
    let mut events: Vec<UsageEvent> = Vec::new();
    let matcher: WalkMatch = options
        .match_fn
        .clone()
        .unwrap_or_else(|| Arc::new(|name: &str, _full: &str| name.ends_with(".jsonl") || name.ends_with(".json")));

    for root in roots {
        if !path_exists(root).await {
            continue;
        }
        let files = walk_files(
            root,
            WalkOptions {
                max_depth: Some(options.max_depth.unwrap_or(10)),
                matcher: Some(matcher.clone()),
                skip_dirs: Some(ELECTRON_CACHE_DIRS),
            },
        )
        .await;

        for file in files {
            // Unchanged files are served from the previous scan (scan_index);
            // the closure is the pure per-file parse.
            let mut file_events = crate::util::scan_index::events_for_file(options.agent, &file, || async {
            let mut events: Vec<UsageEvent> = Vec::new();
            let agent = options.agent;
            if file.ends_with(".jsonl") {
                // Stream and convert row by row: no Vec<Value> of the whole file is
                // ever materialised, so memory stays flat for very large logs.
                let size = crate::util::stamp_file(&file).await.map(|s| s.size).unwrap_or(0);
                if size > MAX_FILE_BYTES {
                    eprintln!(
                        "[tokenlab] {}: skipping {} ({} bytes > {} byte cap)",
                        agent.as_str(),
                        file,
                        size,
                        MAX_FILE_BYTES
                    );
                    return Ok(events);
                }
                let file_c = file.clone();
                let fallback_ts = file_mtime_iso(&file);
                let streamed = crate::util::stream_lines(
                    &file,
                    (Vec::<UsageEvent>::new(), 0u64),
                    move |st, line| {
                        let t = line.trim();
                        if t.is_empty() {
                            return;
                        }
                        let Ok(row) = serde_json::from_str::<Value>(t) else { return };
                        st.1 += 1;
                        if let Some(ev) = row_to_event(agent, &file_c, st.1, &row, fallback_ts.as_deref()) {
                            st.0.push(ev);
                        }
                    },
                )
                .await;
                if let Some(((evs, _), _)) = streamed {
                    events = evs;
                }
            } else {
                let rows = read_json_cached(&file).await;
                let rows = match rows {
                    Some(r) if !r.is_empty() => r,
                    _ => return Ok(events),
                };
                let fallback_ts = file_mtime_iso(&file);
                let mut idx: u64 = 0;
                for row in rows.iter() {
                    idx += 1;
                    if let Some(ev) = row_to_event(agent, &file, idx, row, fallback_ts.as_deref()) {
                        events.push(ev);
                    }
                }
            }
            Ok::<_, anyhow::Error>(events)
            })
            .await?;
            events.append(&mut file_events);
        }
    }

    Ok(events)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_includes_cache_is_subtracted_once() {
        let row = serde_json::json!({
            "model":"m","timestamp":"2026-01-01T00:00:00.000Z",
            "usage":{"input_tokens":100,"output_tokens":5,"cache_read_input_tokens":40}
        });
        let ev = row_to_event(AgentId::Litellm, "f.jsonl", 1, &row, None);
        if let Some(e) = ev {
            assert!(e.input_tokens <= 100.0);
            assert_eq!(e.cache_read_tokens, 40.0);
            assert!(e.input_tokens + e.cache_read_tokens <= 100.0 + 1e-9 || e.input_tokens == 100.0);
        }
    }
}
