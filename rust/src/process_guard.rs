//! Port of `src/process-guard.ts`.
//!
//! Keep long-running `serve` alive: catch fatal errors (panics), write crash
//! logs, and emit a heartbeat file the Windows supervisor can use for hang
//! detection.

use crate::util::{local_app_data_dir, pjoin};
use chrono::{SecondsFormat, Utc};
use once_cell::sync::Lazy;
use parking_lot::Mutex;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Variadic JS log function collapsed to one pre-formatted message.
pub type LogFn = Arc<dyn Fn(&str) + Send + Sync>;

/// Name of the helper thread that runs user log callbacks after a panic. The
/// panic hook ignores panics raised on it (a broken stdout would otherwise
/// recurse forever).
const PANIC_LOG_THREAD: &str = "tokenlab-panic-log";

/// Process start reference for `process.uptime()`.
static PROCESS_START: Lazy<Instant> = Lazy::new(Instant::now);

fn data_dir() -> String {
    pjoin(&[local_app_data_dir().as_str(), "tokenlab"])
}

fn crash_log_path() -> String {
    pjoin(&[data_dir().as_str(), "crash.txt"])
}

/// `%LOCALAPPDATA%\tokenlab\heartbeat.txt`
pub fn heartbeat_path() -> String {
    pjoin(&[data_dir().as_str(), "heartbeat.txt"])
}

static INSTALLED: AtomicBool = AtomicBool::new(false);
/// Port line written into the heartbeat (0 = omit). Lets `ensure` ignore a
/// heartbeat that belongs to an instance on another port.
static HEARTBEAT_PORT: AtomicU64 = AtomicU64::new(0);
/// Ad-hoc (custom-port) instances must not clobber the default server's heartbeat.
static HEARTBEAT_DISABLED: AtomicBool = AtomicBool::new(false);
static LAST_HEARTBEAT_WRITE: AtomicU64 = AtomicU64::new(0);
/// Sender half keeping the current heartbeat thread alive (TS `heartbeatTimer`).
static HEARTBEAT_STOP: Lazy<Mutex<Option<Sender<()>>>> = Lazy::new(|| Mutex::new(None));

fn ensure_data_dir() {
    let _ = std::fs::create_dir_all(data_dir());
}

fn iso_now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn append_crash_log(line: &str) {
    ensure_data_dir();
    // Cap a single entry (backtraces) and rotate so a panic loop cannot fill the disk.
    const MAX_ENTRY: usize = 8 * 1024;
    let mut line = line;
    if line.len() > MAX_ENTRY {
        let mut end = MAX_ENTRY;
        while !line.is_char_boundary(end) {
            end -= 1;
        }
        line = &line[..end];
    }
    crate::util::rotate_log_if_big(std::path::Path::new(&crash_log_path()));
    let result = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(crash_log_path())
        .and_then(|mut f| f.write_all(format!("[{}] {}\r\n", iso_now(), line).as_bytes()));
    let _ = result;
}

/// Non-panicking stderr line (a closed pipe must never take the process down).
fn safe_stderr(msg: &str) {
    let _ = writeln!(std::io::stderr(), "{msg}");
}

fn safe_stdout(msg: &str) {
    let _ = writeln!(std::io::stdout(), "{msg}");
}

/// Best-effort text for an arbitrary failure reason (TS `formatReason`).
pub fn format_reason(reason: &(dyn std::fmt::Display + '_)) -> String {
    reason.to_string()
}

fn now_ms_u64() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Record which port this process serves and whether it may own the shared
/// heartbeat file (only the default-port instance should).
pub fn configure_heartbeat(port: u16, owns_heartbeat: bool) {
    HEARTBEAT_PORT.store(port as u64, Ordering::Relaxed);
    HEARTBEAT_DISABLED.store(!owns_heartbeat, Ordering::Relaxed);
}

/// Write `<ms>\n<pid>\n<uptime-seconds>\n[<port>\n]`; `tokenlab ensure` uses it
/// to find the serve process.
pub fn write_heartbeat() {
    Lazy::force(&PROCESS_START);
    if HEARTBEAT_DISABLED.load(Ordering::Relaxed) {
        return;
    }
    ensure_data_dir();
    let now = now_ms_u64();
    // Avoid hammering disk if called very frequently
    let last = LAST_HEARTBEAT_WRITE.load(Ordering::Relaxed);
    if now.saturating_sub(last) < 2_000 && now >= last {
        return;
    }
    LAST_HEARTBEAT_WRITE.store(now, Ordering::Relaxed);
    let uptime = PROCESS_START.elapsed().as_secs();
    let mut body = format!("{}\n{}\n{}\n", now, std::process::id(), uptime);
    let port = HEARTBEAT_PORT.load(Ordering::Relaxed);
    if port > 0 {
        body.push_str(&format!("{port}\n"));
    }
    let _ = std::fs::write(heartbeat_path(), body);
}

/// Last time (epoch ms) the tokio runtime ran our tick task; 0 = not tracked.
static LAST_RUNTIME_TICK: AtomicU64 = AtomicU64::new(0);

/// Max age of the runtime tick before the runtime counts as wedged. Stays well
/// under the supervisor's 120s heartbeat threshold.
const RUNTIME_STALL_MS: u64 = 45_000;

fn runtime_alive(now: u64, last_tick: u64) -> bool {
    last_tick == 0 || now.saturating_sub(last_tick) < RUNTIME_STALL_MS
}

/// Private bytes, working set and handle count of this process (Windows only),
/// for slow-leak forensics in server.txt.
pub fn resource_snapshot() -> Option<String> {
    #[cfg(windows)]
    unsafe {
        #[repr(C)]
        struct Counters {
            cb: u32,
            page_fault_count: u32,
            peak_working_set: usize,
            working_set: usize,
            quota_peak_paged: usize,
            quota_paged: usize,
            quota_peak_nonpaged: usize,
            quota_nonpaged: usize,
            pagefile: usize,
            peak_pagefile: usize,
            private_usage: usize,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentProcess() -> *mut core::ffi::c_void;
            fn GetProcessHandleCount(h: *mut core::ffi::c_void, count: *mut u32) -> i32;
            fn K32GetProcessMemoryInfo(h: *mut core::ffi::c_void, c: *mut Counters, cb: u32) -> i32;
        }
        let h = GetCurrentProcess();
        let mut c: Counters = std::mem::zeroed();
        c.cb = std::mem::size_of::<Counters>() as u32;
        if K32GetProcessMemoryInfo(h, &mut c, c.cb) == 0 {
            return None;
        }
        let mut handles = 0u32;
        let have_handles = GetProcessHandleCount(h, &mut handles) != 0;
        let mb = |b: usize| b as f64 / (1024.0 * 1024.0);
        Some(format!(
            "resources: private={:.1}MB working-set={:.1}MB handles={}",
            mb(c.private_usage),
            mb(c.working_set),
            if have_handles { handles.to_string() } else { "?".into() }
        ))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Resource log cadence, piggybacked on the heartbeat thread (no extra timer).
const RESOURCE_LOG_EVERY: Duration = Duration::from_secs(3600);

/// Start the periodic heartbeat; the returned closure stops it and removes the
/// heartbeat file.
pub fn start_heartbeat(interval_ms: u64) -> Box<dyn Fn() + Send + Sync> {
    write_heartbeat();
    let (tx, rx) = mpsc::channel::<()>();
    {
        // Replacing the sender drops the old one, which ends the old thread.
        let mut slot = HEARTBEAT_STOP.lock();
        *slot = Some(tx);
    }
    let interval = Duration::from_millis(interval_ms.max(1));
    // Runtime liveness: a tokio task bumps a tick; the thread only refreshes the
    // heartbeat while the tick keeps advancing, so a wedged runtime lets the
    // file go stale and the supervisor kills the process.
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        LAST_RUNTIME_TICK.store(now_ms_u64(), Ordering::Relaxed);
        handle.spawn(async {
            let mut iv = tokio::time::interval(Duration::from_secs(20));
            loop {
                iv.tick().await;
                LAST_RUNTIME_TICK.store(now_ms_u64(), Ordering::Relaxed);
            }
        });
    }
    // Daemon-style thread (does not keep the process alive, like `.unref()`).
    let _ = std::thread::Builder::new()
        .name("tokenlab-heartbeat".into())
        .spawn(move || {
            let mut last_resources = Instant::now();
            loop {
            match rx.recv_timeout(interval) {
                Err(RecvTimeoutError::Timeout) => {
                    if last_resources.elapsed() >= RESOURCE_LOG_EVERY {
                        last_resources = Instant::now();
                        if let Some(line) = resource_snapshot() {
                            crate::util::server_log(&line);
                        }
                    }
                    if runtime_alive(now_ms_u64(), LAST_RUNTIME_TICK.load(Ordering::Relaxed)) {
                        write_heartbeat();
                    }
                }
                _ => break,
            }
            }
        });
    Box::new(|| {
        HEARTBEAT_STOP.lock().take();
        // Only remove the file if this process owns it (another instance's
        // heartbeat must survive; the supervisor kills on a missing file).
        if heartbeat_pid(&std::fs::read_to_string(heartbeat_path()).unwrap_or_default())
            == Some(std::process::id())
        {
            let _ = std::fs::remove_file(heartbeat_path());
        }
    })
}

/// PID on the second line of a heartbeat file body.
fn heartbeat_pid(body: &str) -> Option<u32> {
    body.lines().nth(1).and_then(|l| l.trim().parse::<u32>().ok())
}

/// Put this process in a Windows Job Object with KILL_ON_JOB_CLOSE so every
/// descendant (mirror python, taskkill, ...) dies with it, even on
/// `process::exit` or a supervisor kill. BREAKAWAY_OK lets us deliberately
/// detach the browser / supervisor. Best-effort; returns success. No-op elsewhere.
pub fn install_kill_on_close_job() -> bool {
    #[cfg(windows)]
    unsafe {
        // Idempotent: a second job would only nest and leak another handle.
        static JOB_INSTALLED: AtomicBool = AtomicBool::new(false);
        if JOB_INSTALLED.swap(true, Ordering::SeqCst) {
            return true;
        }
        #[repr(C)]
        struct BasicLimit {
            per_process_user_time: i64,
            per_job_user_time: i64,
            limit_flags: u32,
            min_ws: usize,
            max_ws: usize,
            active_process_limit: u32,
            affinity: usize,
            priority_class: u32,
            scheduling_class: u32,
        }
        #[repr(C)]
        struct IoCounters {
            c: [u64; 6],
        }
        #[repr(C)]
        struct ExtendedLimit {
            basic: BasicLimit,
            io: IoCounters,
            process_mem: usize,
            job_mem: usize,
            peak_process: usize,
            peak_job: usize,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn CreateJobObjectW(attrs: *const core::ffi::c_void, name: *const u16) -> isize;
            fn SetInformationJobObject(
                job: isize,
                class: i32,
                info: *const core::ffi::c_void,
                len: u32,
            ) -> i32;
            fn AssignProcessToJobObject(job: isize, process: isize) -> i32;
            fn GetCurrentProcess() -> *mut core::ffi::c_void;
            fn CloseHandle(h: isize) -> i32;
        }
        const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: i32 = 9;
        const LIMIT_BREAKAWAY_OK: u32 = 0x0000_0800;
        const LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job == 0 {
            return false;
        }
        let mut info: ExtendedLimit = std::mem::zeroed();
        info.basic.limit_flags = LIMIT_KILL_ON_JOB_CLOSE | LIMIT_BREAKAWAY_OK;
        let ok = SetInformationJobObject(
            job,
            JOB_OBJECT_EXTENDED_LIMIT_INFORMATION,
            &info as *const ExtendedLimit as *const core::ffi::c_void,
            std::mem::size_of::<ExtendedLimit>() as u32,
        ) != 0
            && AssignProcessToJobObject(job, GetCurrentProcess() as isize) != 0;
        if !ok {
            CloseHandle(job);
            JOB_INSTALLED.store(false, Ordering::SeqCst);
            return false;
        }
        // Handle intentionally leaked: it must stay open for the process lifetime.
        true
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Open an http(s) URL in the default browser, detached from our job object
/// (so quitting TokenLab does not close the browser) and without going through
/// `cmd` (no `&` interpretation).
pub fn open_url_detached(url: &str) {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        for flags in [CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW] {
            let mut c = Command::new("rundll32.exe");
            c.args(["url.dll,FileProtocolHandler", url])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(flags);
            if c.spawn().is_ok() {
                return;
            }
        }
    }
    #[cfg(not(windows))]
    crate::util::open_browser(url);
}

/// Options for [`install_process_guard`].
#[derive(Default, Clone)]
pub struct ProcessGuardOptions {
    pub log: Option<LogFn>,
    pub log_error: Option<LogFn>,
}

fn default_log_error() -> LogFn {
    Arc::new(|m: &str| safe_stderr(&format!("[tokenlab] {m}")))
}

fn default_log() -> LogFn {
    Arc::new(|m: &str| safe_stdout(&format!("[tokenlab] {m}")))
}

static LOG_ERROR_FN: Lazy<Mutex<Option<LogFn>>> = Lazy::new(|| Mutex::new(None));

/// Equivalent of the `unhandledRejection` handler: log only, do not exit.
/// Call it for errors surfaced by detached async tasks.
pub fn report_unhandled_rejection(reason: &str) {
    let f = LOG_ERROR_FN.lock().clone().unwrap_or_else(default_log_error);
    f(&format!("unhandledRejection: {reason}"));
    append_crash_log(&format!("unhandledRejection: {reason}"));
}

fn is_broken_pipe_panic(msg: &str) -> bool {
    // println!/eprintln! panic with "failed printing to stdout/stderr: ..." when
    // the pipe is closed (EPIPE equivalent).
    msg.contains("failed printing to std") || msg.contains("Broken pipe") || msg.contains("os error 232")
}

fn panic_message(info: &std::panic::PanicHookInfo<'_>) -> String {
    let payload = info.payload();
    let text = if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "panic".to_string()
    };
    match info.location() {
        Some(l) => format!("{text} at {}:{}:{}", l.file(), l.line(), l.column()),
        None => text,
    }
}

/// Install once per process:
/// - failures in background tasks -> log only (see [`report_unhandled_rejection`])
/// - panic on the main thread -> log crash, exit(1) so the supervisor restarts
///   a clean process; EPIPE-like panics (closed stdout/stderr) are ignored
/// - panics in worker threads / spawned tasks are logged and contained
pub fn install_process_guard(opts: Option<ProcessGuardOptions>) {
    if INSTALLED.swap(true, Ordering::SeqCst) {
        return;
    }
    Lazy::force(&PROCESS_START);
    let opts = opts.unwrap_or_default();
    let log_error: LogFn = opts.log_error.unwrap_or_else(default_log_error);
    let log: LogFn = opts.log.unwrap_or_else(default_log);
    *LOG_ERROR_FN.lock() = Some(log_error.clone());

    let hook_log_error = log_error.clone();
    let hook_log = log.clone();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let tname = thread.name().unwrap_or("").to_string();
        if tname == PANIC_LOG_THREAD {
            // A user log callback panicked (e.g. closed stdout); never recurse.
            return;
        }
        let msg = format!(
            "{}\n{}",
            panic_message(info),
            std::backtrace::Backtrace::force_capture()
        );
        let broken_pipe = is_broken_pipe_panic(&msg);
        let is_main = tname == "main";

        if broken_pipe {
            // EPIPE during console output is common when supervisor/tray closes
            // the pipe - restarting here caused multi-minute scan lag loops.
            append_crash_log(&format!("uncaughtException ignored EPIPE: {msg}"));
            let le = hook_log_error.clone();
            let _ = std::thread::Builder::new().name(PANIC_LOG_THREAD.into()).spawn(move || {
                le("uncaughtException EPIPE/EOF ignored: broken pipe");
            });
            return;
        }

        if !is_main {
            // A spawned task / worker thread panicked: contained by its runtime,
            // equivalent to an unhandled rejection (log only).
            append_crash_log(&format!("unhandledRejection: thread '{tname}' panicked: {msg}"));
            let le = hook_log_error.clone();
            let _ = std::thread::Builder::new().name(PANIC_LOG_THREAD.into()).spawn(move || {
                le(&format!("unhandledRejection: thread '{tname}' panicked: {msg}"));
            });
            return;
        }

        append_crash_log(&format!("uncaughtException: {msg}"));
        safe_stderr(&format!("[tokenlab] uncaughtException: {msg}"));
        // Corrupted runtime state - exit so the supervisor restarts a clean process.
        write_heartbeat();
        // Run the user log callbacks off-hook (they may touch a closed stdout),
        // give them a short window, then exit(1) without waiting for unwinding.
        let (tx, rx) = mpsc::channel::<()>();
        let le = hook_log_error.clone();
        let lg = hook_log.clone();
        let _ = std::thread::Builder::new().name(PANIC_LOG_THREAD.into()).spawn(move || {
            le(&format!("uncaughtException: {msg}"));
            lg("exiting after uncaughtException for clean restart");
            let _ = tx.send(());
        });
        let _ = rx.recv_timeout(Duration::from_millis(250));
        std::process::exit(1);
    }));

    log("process guard installed (anti-crash + heartbeat)");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heartbeat_path_is_in_tokenlab_dir() {
        let p = heartbeat_path();
        assert!(p.ends_with("heartbeat.txt"));
        assert!(p.contains("tokenlab"));
    }

    #[test]
    fn runtime_liveness_rules() {
        assert!(runtime_alive(1_000_000, 0));
        assert!(runtime_alive(1_000_000, 990_000));
        assert!(!runtime_alive(1_000_000, 900_000));
    }

    #[test]
    fn heartbeat_pid_parses_second_line() {
        assert_eq!(heartbeat_pid("1700000000000
4242
12
"), Some(4242));
        assert_eq!(heartbeat_pid(""), None);
        assert_eq!(heartbeat_pid("123
abc
"), None);
    }

    #[test]
    fn heartbeat_port_line_roundtrip_shape() {
        // pid stays on line 2 even when a port line is appended.
        assert_eq!(heartbeat_pid("1
4242
12
3737
"), Some(4242));
    }

    #[test]
    fn broken_pipe_detection() {
        assert!(is_broken_pipe_panic("failed printing to stdout: Broken pipe (os error 32)"));
        assert!(!is_broken_pipe_panic("index out of bounds"));
    }
}
