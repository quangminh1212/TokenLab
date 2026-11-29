//! Port of `src/agents/shared/`. Shared helpers used by the per-agent parsers.
//! (`types.ts` lives in `agents/mod.rs` as `AgentModule` / `AgentPathSpec`.)

pub mod env;
pub mod generic_jsonl;
pub mod router_light;
pub mod router_usage;
pub mod usage_fields;

/// Open a third-party SQLite source strictly read-only with a short busy timeout, so a writer
/// holding the lock (the agent app itself) delays rather than fails the scan. Failures other
/// than "file missing" are logged.
pub fn open_readonly(db_path: &str) -> rusqlite::Result<rusqlite::Connection> {
    let conn = rusqlite::Connection::open_with_flags(
        db_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| {
        if std::path::Path::new(db_path).exists() {
            eprintln!("[tokenlab] sqlite: cannot open {} read-only: {}", db_path, e);
        }
        e
    })?;
    let _ = conn.busy_timeout(std::time::Duration::from_millis(2000));
    Ok(conn)
}
