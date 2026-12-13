//! `tokenlab ensure [--login] [--port N]`: idempotent, cheap "keep the server
//! running" check used by the HKCU Run value (`ensure --login`) and by the
//! per-user Scheduled Task `TokenLabEnsure` (`ensure`, every minute).
//!
//! It is deliberately synchronous and dependency-free: one blocking HTTP GET to
//! `127.0.0.1:<port>/api/health` (std `TcpStream`, ~2s timeout), a few file
//! reads and, only when the server is really gone, one detached spawn of
//! `tokenlab serve --supervised`.
//!
//! Decision logic lives in the pure function [`decide`] (observed state in,
//! [`Decision`] out) so it is unit-tested without touching processes.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Port used when neither `--port` nor `TOKENLAB_PORT` is given (matches the
/// server's own default).
pub const DEFAULT_PORT: u16 = 3737;

/// A freshly started server may need up to ~60s to bind and warm its cache; it
/// is never judged unhealthy (or killed) before this age.
pub const BOOT_GRACE_SECS: u64 = 150;
/// Consecutive failed health checks (that are not boot-grace) before a live
/// process counts as wedged.
pub const WEDGE_FAILURES: u32 = 3;
/// ...and the streak must span at least this long (scheduler runs every 60s, so
/// three failures are ~120s apart; 110s tolerates scheduling jitter).
pub const WEDGE_MIN_SPAN_MS: u64 = 110_000;
/// If the previous ensure run is older than this (sleep/resume, logoff), the
/// stored streak is discarded and the next failure starts a new streak.
pub const STATE_STALE_MS: u64 = 300_000;
const HEALTH_TIMEOUT: Duration = Duration::from_secs(2);

/// Effective default port: `TOKENLAB_PORT`, else 3737 (the server itself does
/// not read the port from config.json, so neither does ensure).
pub fn default_port() -> u16 {
    crate::util::env_nonempty("TOKENLAB_PORT")
        .and_then(|p| p.trim().parse::<u16>().ok())
        .filter(|p| *p != 0)
        .unwrap_or(DEFAULT_PORT)
}

// ---------------------------------------------------------------------------
// pure decision logic

/// Persisted between ensure runs in `ensure-state.txt` (`key=value` lines).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct State {
    /// Consecutive failed health checks of a live, non-booting server.
    pub failures: u32,
    /// Epoch ms of the first failure in the current streak (0 = none).
    pub streak_start_ms: u64,
    /// Epoch ms of the previous ensure run that reached the decision step.
    pub last_run_ms: u64,
    /// PID of the server this tool last spawned (0 = none).
    pub spawn_pid: u32,
}

impl State {
    pub fn parse(body: &str) -> State {
        let mut s = State::default();
        for line in body.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            match k.trim() {
                "failures" => s.failures = v.parse().unwrap_or(0),
                "streak_start_ms" => s.streak_start_ms = v.parse().unwrap_or(0),
                "last_run_ms" => s.last_run_ms = v.parse().unwrap_or(0),
                "spawn_pid" => s.spawn_pid = v.parse().unwrap_or(0),
                _ => {}
            }
        }
        s
    }

    pub fn render(&self) -> String {
        format!(
            "failures={}\nstreak_start_ms={}\nlast_run_ms={}\nspawn_pid={}\n",
            self.failures, self.streak_start_ms, self.last_run_ms, self.spawn_pid
        )
    }
}

/// A live process that looks like our server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServeProc {
    pub pid: u32,
    /// Seconds since the process was created; `None` when unknown.
    pub age_secs: Option<u64>,
}

/// Everything [`decide`] needs, already observed.
#[derive(Debug, Clone, Copy)]
pub struct Observed {
    pub stop_flag: bool,
    pub health_ok: bool,
    pub serve: Option<ServeProc>,
    pub state: State,
    pub now_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Do nothing; the string says why (logged for non-trivial reasons).
    Nothing(&'static str),
    /// No server process: start one.
    Spawn,
    /// A live process failed too many health checks: kill it, then start one.
    KillAndSpawn(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decision {
    pub action: Action,
    /// State to persist after acting.
    pub state: State,
}

/// Pure decision function. Never spawns while the port answers, never touches
/// anything while `stop.flag` exists, never kills a booting process.
pub fn decide(o: &Observed) -> Decision {
    let mut st = o.state;
    if o.stop_flag {
        return Decision { action: Action::Nothing("stop.flag present"), state: st };
    }
    st.last_run_ms = o.now_ms;
    if o.health_ok {
        st.failures = 0;
        st.streak_start_ms = 0;
        return Decision { action: Action::Nothing("healthy"), state: st };
    }
    // After sleep/resume/logoff the stored streak says nothing about now.
    let stale = o.state.last_run_ms == 0
        || o.now_ms.saturating_sub(o.state.last_run_ms) > STATE_STALE_MS;
    let prev_failures = if stale { 0 } else { o.state.failures };
    let Some(p) = o.serve else {
        st.failures = 0;
        st.streak_start_ms = 0;
        return Decision { action: Action::Spawn, state: st };
    };
    if p.age_secs.map_or(false, |a| a < BOOT_GRACE_SECS) {
        st.failures = 0;
        st.streak_start_ms = 0;
        return Decision { action: Action::Nothing("server starting (boot grace)"), state: st };
    }
    let failures = prev_failures + 1;
    let start = if prev_failures == 0 { o.now_ms } else { o.state.streak_start_ms };
    st.failures = failures;
    st.streak_start_ms = start;
    if failures >= WEDGE_FAILURES && o.now_ms.saturating_sub(start) >= WEDGE_MIN_SPAN_MS {
        st.failures = 0;
        st.streak_start_ms = 0;
        return Decision { action: Action::KillAndSpawn(p.pid), state: st };
    }
    Decision { action: Action::Nothing("health check failed, waiting for more evidence"), state: st }
}

// ---------------------------------------------------------------------------
// paths / logging

fn data_dir() -> PathBuf {
    PathBuf::from(crate::util::local_app_data_dir()).join("tokenlab")
}

fn state_path() -> PathBuf {
    data_dir().join("ensure-state.txt")
}

fn log(msg: &str) {
    crate::autostart::log(&format!("ensure: {msg}"));
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// health probe

fn status_is_200(head: &[u8]) -> bool {
    head.len() >= 12 && head.starts_with(b"HTTP/1.") && &head[9..12] == b"200"
}

/// Blocking `GET /api/health` on loopback. True only for an HTTP 200.
pub fn health_ok(port: u16, timeout: Duration) -> bool {
    probe_addrs(port).into_iter().any(|a| health_probe(a, port, timeout))
}

/// Loopback v4/v6 plus the explicitly configured host (TOKENLAB_HOST), if it is
/// a specific IP. Wildcard hosts are reachable via loopback.
fn probe_addrs(port: u16) -> Vec<SocketAddr> {
    let mut v = vec![
        SocketAddr::from(([127, 0, 0, 1], port)),
        SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, port)),
    ];
    if let Ok(h) = std::env::var("TOKENLAB_HOST") {
        let h = h.trim().trim_start_matches('[').trim_end_matches(']');
        if let Ok(ip) = h.parse::<std::net::IpAddr>() {
            if !ip.is_unspecified() {
                let a = SocketAddr::new(ip, port);
                if !v.contains(&a) {
                    v.push(a);
                }
            }
        }
    }
    v
}

fn health_probe(addr: SocketAddr, port: u16, timeout: Duration) -> bool {
    let Ok(mut s) = TcpStream::connect_timeout(&addr, timeout) else {
        return false;
    };
    let _ = s.set_read_timeout(Some(timeout));
    let _ = s.set_write_timeout(Some(timeout));
    let req = format!(
        "GET /api/health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nAccept: */*\r\n\r\n"
    );
    if s.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut buf = [0u8; 64];
    let mut n = 0;
    while n < 12 {
        match s.read(&mut buf[n..]) {
            Ok(0) | Err(_) => break,
            Ok(k) => n += k,
        }
    }
    status_is_200(&buf[..n])
}

// ---------------------------------------------------------------------------
// process observation (platform specific)

/// `(pid, port)` from a heartbeat body `<ms>\n<pid>\n<uptime>\n[<port>\n]`.
fn parse_heartbeat(body: &str) -> (Option<u32>, Option<u16>) {
    let mut it = body.lines().skip(1);
    let pid = it.next().and_then(|l| l.trim().parse::<u32>().ok());
    let _uptime = it.next();
    let port = it.next().and_then(|l| l.trim().parse::<u16>().ok());
    (pid, port)
}

/// Candidate server pids: the heartbeat writer (skipped when it declares a
/// different port: an ad-hoc instance) and the pid we spawned last.
fn candidate_pids(port: u16, st: &State) -> Vec<u32> {
    let mut v = Vec::new();
    let body = std::fs::read_to_string(crate::process_guard::heartbeat_path()).unwrap_or_default();
    let (pid, hb_port) = parse_heartbeat(&body);
    if let Some(p) = pid {
        if hb_port.map_or(true, |hp| hp == port) {
            v.push(p);
        }
    }
    if st.spawn_pid != 0 && !v.contains(&st.spawn_pid) {
        v.push(st.spawn_pid);
    }
    v.retain(|p| *p != std::process::id());
    v
}

fn find_serve(port: u16, st: &State) -> Option<ServeProc> {
    candidate_pids(port, st).into_iter().find_map(|pid| {
        sys::inspect(pid).map(|age_secs| ServeProc { pid, age_secs })
    })
}

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(attrs: *const c_void, initial_owner: i32, name: *const u16) -> isize;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn CloseHandle(h: isize) -> i32;
        fn WaitForSingleObject(h: isize, ms: u32) -> u32;
        fn TerminateProcess(h: isize, code: u32) -> i32;
        fn QueryFullProcessImageNameW(h: isize, flags: u32, buf: *mut u16, size: *mut u32) -> i32;
        fn GetProcessTimes(h: isize, c: *mut u64, e: *mut u64, k: *mut u64, u: *mut u64) -> i32;
    }

    const PROCESS_TERMINATE: u32 = 0x0001;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const WAIT_TIMEOUT: u32 = 258;
    const ERROR_ALREADY_EXISTS: i32 = 183;

    /// Named mutex handle; closed on drop so later runs in the same process
    /// (e.g. `tokenlab setup`) can lock again. `0` = no handle (create failed).
    pub struct Lock(isize);

    impl Drop for Lock {
        fn drop(&mut self) {
            if self.0 != 0 {
                // SAFETY: handle obtained from CreateMutexW and closed once.
                unsafe { CloseHandle(self.0) };
            }
        }
    }

    /// `Some(Lock)` = we own it (or could not create one: proceed unlocked),
    /// `None` = another ensure run holds it.
    pub fn acquire_lock() -> Option<Lock> {
        let name: Vec<u16> = "Local\\TokenLabEnsure\0".encode_utf16().collect();
        // SAFETY: valid NUL-terminated name; no security attributes.
        let h = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        let err = std::io::Error::last_os_error().raw_os_error();
        if h == 0 {
            return Some(Lock(0));
        }
        if err == Some(ERROR_ALREADY_EXISTS) {
            // SAFETY: h is a handle we just obtained.
            unsafe { CloseHandle(h) };
            return None;
        }
        Some(Lock(h))
    }

    /// If `pid` is a live process whose image is tokenlab(.exe): `Some(age)`.
    pub fn inspect(pid: u32) -> Option<Option<u64>> {
        if pid == 0 {
            return None;
        }
        // SAFETY: plain FFI; every handle opened here is closed below.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, 0, pid);
            if h == 0 {
                return None;
            }
            let result = (|| {
                if WaitForSingleObject(h, 0) != WAIT_TIMEOUT {
                    return None; // already exited
                }
                let mut buf = [0u16; 520];
                let mut len = buf.len() as u32;
                if QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) == 0 {
                    return None;
                }
                let path = String::from_utf16_lossy(&buf[..len as usize]);
                let stem = std::path::Path::new(&path)
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                if stem != "tokenlab" {
                    return None;
                }
                let (mut c, mut e, mut k, mut u) = (0u64, 0u64, 0u64, 0u64);
                if GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) == 0 || c == 0 {
                    return Some(None);
                }
                // FILETIME (100ns since 1601) -> epoch ms.
                let created_ms = (c / 10_000).saturating_sub(11_644_473_600_000);
                Some(Some(super::now_ms().saturating_sub(created_ms) / 1000))
            })();
            CloseHandle(h);
            result
        }
    }

    /// Hard-kill `pid` (the server's kill-on-close job takes its children).
    pub fn kill(pid: u32) -> bool {
        // SAFETY: plain FFI; handle closed below.
        unsafe {
            let h = OpenProcess(PROCESS_TERMINATE | SYNCHRONIZE, 0, pid);
            if h == 0 {
                return false;
            }
            let ok = TerminateProcess(h, 1) != 0;
            if ok {
                WaitForSingleObject(h, 5000);
            }
            CloseHandle(h);
            ok
        }
    }
}

#[cfg(not(windows))]
mod sys {
    pub struct Lock(std::path::PathBuf);

    impl Drop for Lock {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    /// Exclusive-create lock file with 2-minute stale detection.
    pub fn acquire_lock() -> Option<Lock> {
        let dir = super::data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("ensure.lock");
        for _ in 0..2 {
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(_) => return Some(Lock(path)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    let stale = std::fs::metadata(&path)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.elapsed().ok())
                        .map_or(true, |d| d.as_secs() > 120);
                    if stale {
                        let _ = std::fs::remove_file(&path);
                    } else {
                        return None;
                    }
                }
                Err(_) => return Some(Lock(path)),
            }
        }
        None
    }

    pub fn inspect(pid: u32) -> Option<Option<u64>> {
        let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
        let name = exe.file_name()?.to_string_lossy().to_string();
        if !name.starts_with("tokenlab") {
            return None;
        }
        Some(None)
    }

    pub fn kill(pid: u32) -> bool {
        std::process::Command::new("kill")
            .args(["-9", &pid.to_string()])
            .status()
            .map_or(false, |s| s.success())
    }
}

// ---------------------------------------------------------------------------
// spawn

/// True when the private maintainer sync scripts are on disk. Public checkouts
/// do not ship `scripts/sync-ubuntu-usage.py`, so the flag stays off there.
fn maintainer_mirror_scripts_present(exe: &str) -> bool {
    let name = "sync-ubuntu-usage.py";
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(dir) = Path::new(exe).parent() {
        candidates.push(dir.join("scripts").join(name));
        candidates.push(dir.join("../../scripts").join(name));
        candidates.push(dir.join("../../../scripts").join(name));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("scripts").join(name));
    }
    candidates.iter().any(|p| p.is_file())
}

/// Start `tokenlab serve --supervised` detached and hidden. Returns its pid.
fn spawn_serve(port: u16) -> Result<u32, String> {
    let cur = crate::autostart::resolve_exe_path()?;
    // Prefer the stable copy (also refreshes it when the running exe is a build
    // output) so the server never runs from `target\release`.
    let exe = crate::autostart::stable_exe_blocking(&cur);
    let build = |flags: u32| {
        let mut cmd = std::process::Command::new(&exe);
        cmd.arg("serve").arg("--supervised");
        if port != default_port() {
            cmd.arg("--port").arg(port.to_string());
        }
        // The public default stays off. On this machine the private Ubuntu/VPS
        // sync scripts live next to the exe or the checkout; turn them on so a
        // supervised restart keeps scanning those hosts.
        if maintainer_mirror_scripts_present(&exe) {
            cmd.env("TOKENLAB_MIRROR_SCRIPTS", "1");
        }
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        if let Some(dir) = std::path::Path::new(&exe).parent() {
            cmd.current_dir(dir);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(flags);
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            let _ = flags;
            cmd.process_group(0);
        }
        cmd
    };
    // CREATE_NO_WINDOW | DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP, plus
    // CREATE_BREAKAWAY_FROM_JOB so a Task Scheduler / launcher job cannot take
    // the server down with ensure. Breakaway is refused when the job forbids
    // it; retry without.
    const BASE: u32 = 0x0800_0000 | 0x0000_0008 | 0x0000_0200;
    const BREAKAWAY: u32 = 0x0100_0000;
    match build(BASE | BREAKAWAY).spawn() {
        Ok(c) => Ok(c.id()),
        Err(e1) => match build(BASE).spawn() {
            Ok(c) => {
                log(&format!(
                    "[WARN] spawn with CREATE_BREAKAWAY_FROM_JOB refused ({e1}); spawned inside the caller's job: the server may be terminated when this job ends (watch for repeated 'no server process' respawns)"
                ));
                Ok(c.id())
            }
            Err(e2) => Err(format!("spawn {exe} failed: {e2}")),
        },
    }
}

// ---------------------------------------------------------------------------
// orchestration

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub ok: bool,
    /// A new server process was started by this run.
    pub spawned: bool,
    pub message: String,
}

/// Politely wait (bounded) for a killed pid's port to be released.
fn wait_port_free(port: u16, max: Duration) {
    let t0 = std::time::Instant::now();
    while t0.elapsed() < max && health_ok(port, Duration::from_millis(300)) {
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// One idempotent ensure pass. `login`: first drop a stale `stop.flag`.
pub fn ensure_once(port: u16, login: bool) -> Outcome {
    let _ = std::fs::create_dir_all(data_dir());
    let stop_path = crate::autostart::stop_sentinel_path();
    // Idempotent and lock-free, so a concurrent task run holding the lock
    // cannot make us skip the login reset.
    if login && std::path::Path::new(&stop_path).exists() {
        match std::fs::remove_file(&stop_path) {
            Ok(()) => log("login: removed stale stop.flag (explicit quit lasts until next login)"),
            Err(e) => log(&format!("login: could not remove stop.flag: {e}")),
        }
    }
    let Some(_lock) = sys::acquire_lock() else {
        return Outcome { ok: true, spawned: false, message: "another ensure run is active".into() };
    };
    let prev_raw = std::fs::read_to_string(state_path()).unwrap_or_default();
    let prev = State::parse(&prev_raw);
    let stop_flag = std::path::Path::new(&stop_path).exists();
    // No probe needed when the user quit explicitly.
    let health = !stop_flag && health_ok(port, HEALTH_TIMEOUT);
    let serve = if stop_flag || health { None } else { find_serve(port, &prev) };
    let now = now_ms();
    let d = decide(&Observed { stop_flag, health_ok: health, serve, state: prev, now_ms: now });
    let mut state = d.state;

    let outcome = match d.action {
        Action::Nothing(why) => {
            if why != "healthy" || prev.failures > 0 {
                log(&format!("port {port}: {why} (failures={})", state.failures));
            }
            Outcome { ok: true, spawned: false, message: why.to_string() }
        }
        Action::Spawn | Action::KillAndSpawn(_) => {
            if let Action::KillAndSpawn(pid) = d.action {
                log(&format!(
                    "port {port}: pid {pid} failed {} health checks over >=2min: killing wedged server",
                    WEDGE_FAILURES
                ));
                if !sys::kill(pid) {
                    log(&format!("could not terminate pid {pid}; will retry next run"));
                    state = d.state;
                    state.failures = WEDGE_FAILURES;
                    state.streak_start_ms = prev.streak_start_ms.min(now);
                    let _ = std::fs::write(state_path(), state.render());
                    return Outcome { ok: false, spawned: false, message: "kill failed".into() };
                }
                wait_port_free(port, Duration::from_secs(5));
            } else {
                log(&format!("port {port}: no server process: starting"));
            }
            // Re-check: never spawn onto a port that answers (another instance
            // may have come up while we decided).
            if health_ok(port, Duration::from_millis(500)) {
                log("port answered just before spawn; not spawning");
                Outcome { ok: true, spawned: false, message: "healthy".into() }
            } else {
                match spawn_serve(port) {
                    Ok(pid) => {
                        state.spawn_pid = pid;
                        log(&format!("spawned serve --supervised pid={pid} port={port}"));
                        Outcome { ok: true, spawned: true, message: format!("started server (pid {pid})") }
                    }
                    Err(e) => {
                        log(&format!("[ERROR] spawn failed: {e}"));
                        Outcome { ok: false, spawned: false, message: e }
                    }
                }
            }
        }
    };
    if !stop_flag {
        let _ = std::fs::write(state_path(), state.render());
    }
    outcome
}

/// Kill the server on `port`'s heartbeat pid (used by `autostart off` when a
/// graceful stop overran). Returns true if a process was terminated.
pub fn kill_serve_if_any(port: u16) -> bool {
    let st = State::parse(&std::fs::read_to_string(state_path()).unwrap_or_default());
    match find_serve(port, &st) {
        Some(p) => {
            log(&format!("terminating server pid {} (forced)", p.pid));
            sys::kill(p.pid)
        }
        None => false,
    }
}

/// True if a tokenlab server process for `port` is alive (health or pid).
pub fn server_alive(port: u16) -> bool {
    if health_ok(port, Duration::from_millis(800)) {
        return true;
    }
    let st = State::parse(&std::fs::read_to_string(state_path()).unwrap_or_default());
    find_serve(port, &st).is_some()
}

fn parse_port_arg(args: &[String]) -> Option<u16> {
    let i = args.iter().position(|a| a == "--port")?;
    args.get(i + 1)?.trim().parse::<u16>().ok().filter(|p| *p != 0)
}

/// CLI entry (`args` after the `ensure` word). Prints nothing; exit 0 unless a
/// needed spawn/kill failed.
pub fn run(args: &[String]) -> i32 {
    let login = args.iter().any(|a| a == "--login");
    let port = parse_port_arg(args).unwrap_or_else(default_port);
    let out = ensure_once(port, login);
    if out.ok {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: u64 = 60_000;

    fn obs(health: bool, serve: Option<ServeProc>, st: State, now: u64) -> Observed {
        Observed { stop_flag: false, health_ok: health, serve, state: st, now_ms: now }
    }

    fn old(pid: u32) -> Option<ServeProc> {
        Some(ServeProc { pid, age_secs: Some(10_000) })
    }

    #[test]
    fn mirror_scripts_detected_beside_exe() {
        let root = std::env::temp_dir().join(format!("tokenlab-mirror-{}", std::process::id()));
        let scripts = root.join("scripts");
        std::fs::create_dir_all(&scripts).unwrap();
        std::fs::write(scripts.join("sync-ubuntu-usage.py"), b"#").unwrap();
        let exe = root.join("tokenlab.exe");
        assert!(maintainer_mirror_scripts_present(exe.to_str().unwrap()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn mirror_scripts_absent_for_a_plain_install() {
        let root = std::env::temp_dir().join(format!("tokenlab-nomirror-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let exe = root.join("tokenlab.exe");
        let cwd_has_script = std::env::current_dir()
            .ok()
            .map(|d| d.join("scripts").join("sync-ubuntu-usage.py").is_file())
            .unwrap_or(false);
        if !cwd_has_script {
            assert!(!maintainer_mirror_scripts_present(exe.to_str().unwrap()));
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn stop_flag_does_nothing_and_keeps_state() {
        let st = State { failures: 2, streak_start_ms: 5, last_run_ms: 6, spawn_pid: 7 };
        let mut o = obs(false, None, st, 1_000_000);
        o.stop_flag = true;
        let d = decide(&o);
        assert_eq!(d.action, Action::Nothing("stop.flag present"));
        assert_eq!(d.state, st);
    }

    #[test]
    fn healthy_resets_counter() {
        let st = State { failures: 2, streak_start_ms: 5, last_run_ms: 6, spawn_pid: 7 };
        let d = decide(&obs(true, old(9), st, 1_000_000));
        assert_eq!(d.action, Action::Nothing("healthy"));
        assert_eq!((d.state.failures, d.state.streak_start_ms), (0, 0));
        assert_eq!(d.state.last_run_ms, 1_000_000);
    }

    #[test]
    fn no_process_spawns() {
        let d = decide(&obs(false, None, State::default(), 1_000_000));
        assert_eq!(d.action, Action::Spawn);
    }

    #[test]
    fn booting_process_is_left_alone_and_not_counted() {
        let p = Some(ServeProc { pid: 4, age_secs: Some(30) });
        let st = State { failures: 2, streak_start_ms: 1, last_run_ms: 900_000, spawn_pid: 4 };
        let d = decide(&obs(false, p, st, 1_000_000));
        assert!(matches!(d.action, Action::Nothing(_)));
        assert_eq!(d.state.failures, 0);
    }

    #[test]
    fn wedged_after_three_failures_over_two_minutes() {
        let t0 = 10_000_000u64;
        let d1 = decide(&obs(false, old(4), State::default(), t0));
        assert!(matches!(d1.action, Action::Nothing(_)));
        assert_eq!(d1.state.failures, 1);
        let d2 = decide(&obs(false, old(4), d1.state, t0 + MIN));
        assert!(matches!(d2.action, Action::Nothing(_)));
        assert_eq!(d2.state.failures, 2);
        let d3 = decide(&obs(false, old(4), d2.state, t0 + 2 * MIN));
        assert_eq!(d3.action, Action::KillAndSpawn(4));
        assert_eq!(d3.state.failures, 0);
    }

    #[test]
    fn three_quick_failures_do_not_kill() {
        // Three runs within seconds (manual runs) must not count as 2 minutes.
        let t0 = 10_000_000u64;
        let mut st = State::default();
        for i in 0..5 {
            let d = decide(&obs(false, old(4), st, t0 + i * 1_000));
            assert!(matches!(d.action, Action::Nothing(_)), "run {i}");
            st = d.state;
        }
    }

    #[test]
    fn success_in_between_resets_streak() {
        let t0 = 10_000_000u64;
        let d1 = decide(&obs(false, old(4), State::default(), t0));
        let d2 = decide(&obs(false, old(4), d1.state, t0 + MIN));
        let ok = decide(&obs(true, old(4), d2.state, t0 + 2 * MIN));
        let d4 = decide(&obs(false, old(4), ok.state, t0 + 3 * MIN));
        assert!(matches!(d4.action, Action::Nothing(_)));
        assert_eq!(d4.state.failures, 1);
    }

    #[test]
    fn stale_state_after_resume_starts_new_streak() {
        let t0 = 10_000_000u64;
        let st = State { failures: 2, streak_start_ms: t0 - 2 * MIN, last_run_ms: t0 - 10 * MIN, spawn_pid: 0 };
        let d = decide(&obs(false, old(4), st, t0));
        assert!(matches!(d.action, Action::Nothing(_)));
        assert_eq!(d.state.failures, 1);
        assert_eq!(d.state.streak_start_ms, t0);
    }

    #[test]
    fn state_roundtrip_and_garbage() {
        let st = State { failures: 3, streak_start_ms: 11, last_run_ms: 22, spawn_pid: 33 };
        assert_eq!(State::parse(&st.render()), st);
        assert_eq!(State::parse("garbage\nfailures=x\n"), State::default());
    }

    #[test]
    fn heartbeat_parsing() {
        assert_eq!(parse_heartbeat("1700\n4242\n12\n"), (Some(4242), None));
        assert_eq!(parse_heartbeat("1700\n4242\n12\n3737\n"), (Some(4242), Some(3737)));
        assert_eq!(parse_heartbeat(""), (None, None));
    }

    #[test]
    fn status_line_parsing() {
        assert!(status_is_200(b"HTTP/1.1 200 OK\r\n"));
        assert!(!status_is_200(b"HTTP/1.1 503 Service"));
        assert!(!status_is_200(b"HTTP/1."));
    }
}
