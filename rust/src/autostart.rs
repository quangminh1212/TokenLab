//! Port of `src/autostart.ts`.
//!
//! Login autostart for `tokenlab serve`.
//! Windows (no admin): HKCU Run value `XLabToken` -> `"<exe>" ensure --login`
//! plus a per-user Scheduled Task `TokenLabEnsure` running `"<exe>" ensure` at
//! logon and every minute (see `crate::ensure`), plus a desktop shortcut.
//! The old generated `autostart.vbs` wscript supervisor is migrated away.
//! Other platforms: autostart not implemented (status only), desktop launcher
//! best-effort.

use crate::util::{env_nonempty, host_platform, js_trim, local_app_data_dir, pjoin};
use chrono::{SecondsFormat, Utc};
use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

pub use crate::process_guard::heartbeat_path;

/// HKCU Run value name (shows in Windows Startup apps)
pub const AUTOSTART_NAME: &str = "XLabToken";

/// Scheduled Task that re-runs `ensure` every minute.
pub const TASK_NAME: &str = "TokenLabEnsure";

const RUN_KEY: &str = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run";

/// Favicon bundled into the binary so the desktop shortcut / tray always have
/// an icon even when the web assets are not next to the executable.
const EMBEDDED_ICON: &[u8] = include_bytes!("../../web/public/assets/favicon.ico");

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AutostartStatus {
    pub platform: String,
    pub enabled: bool,
    /// HKCU Run value present (Windows only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_key: Option<bool>,
    /// `TokenLabEnsure` Scheduled Task present (Windows only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scheduled_task: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AutostartResult {
    pub ok: bool,
    pub message: String,
    pub status: AutostartStatus,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DesktopShortcutResult {
    pub ok: bool,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// How to invoke `serve`: the Rust binary itself (replaces `node cli.js serve`).
#[derive(Debug, Clone, PartialEq)]
pub struct ServeInvocation {
    /// Absolute path of the running `tokenlab` executable.
    pub exe: String,
    /// Arguments after the executable (`["serve"]`).
    pub args: Vec<String>,
}

// ---------------------------------------------------------------------------
// logging to %LOCALAPPDATA%\tokenlab\autostart.txt

fn log_dir() -> PathBuf {
    let base = env_nonempty("LOCALAPPDATA")
        .or_else(|| env_nonempty("APPDATA"))
        .unwrap_or_else(crate::util::cwd_string);
    Path::new(&base).join("tokenlab")
}

pub(crate) fn log(message: &str) {
    use std::io::Write;
    let line = format!(
        "[{}] {}",
        Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
        message
    );
    let dir = log_dir();
    let _ = std::fs::create_dir_all(&dir);
    crate::util::rotate_log_if_big(&dir.join("autostart.txt"));
    let _ = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("autostart.txt"))
        .and_then(|mut f| f.write_all(format!("{line}\r\n").as_bytes()));
}

pub(crate) fn log_error(message: &str) {
    log(&format!("[ERROR] {message}"));
}

// ---------------------------------------------------------------------------
// paths

fn data_dir() -> String {
    pjoin(&[local_app_data_dir().as_str(), "tokenlab"])
}

/// Legacy generated wscript supervisor (migrated away on install).
fn launcher_path() -> String {
    pjoin(&[data_dir().as_str(), "autostart.vbs"])
}

/// One-click desktop launcher (starts setup: server + tray + open dashboard).
fn desktop_launcher_path() -> String {
    pjoin(&[data_dir().as_str(), "desktop-launch.vbs"])
}

fn desktop_icon_path() -> String {
    pjoin(&[data_dir().as_str(), "app.ico"])
}

/// Sentinel file written by `serve` when the user quits via tray/SIGINT.
/// The supervisor VBS checks this after the serve process exits; if present,
/// it stops restarting. Absent => crash/unexpected exit => restart.
pub fn stop_sentinel_path() -> String {
    pjoin(&[data_dir().as_str(), "stop.flag"])
}

fn strip_verbatim(p: &Path) -> String {
    let s = p.to_string_lossy().to_string();
    s.strip_prefix("\\\\?\\").map(|x| x.to_string()).unwrap_or(s)
}

/// Absolute path of the running executable (no `\?\` prefix).
pub fn resolve_exe_path() -> Result<String, String> {
    std::env::current_exe()
        .map(|p| strip_verbatim(&p))
        .map_err(|e| format!("Cannot resolve the tokenlab executable path: {e}"))
}

/// Resolve the executable used for `serve`. Replaces the Node CLI lookup: the
/// Rust build is a single binary, so this is the current executable.
pub fn resolve_serve_invocation() -> Result<ServeInvocation, String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("Cannot resolve the tokenlab executable path: {e}"))?;
    let exe = strip_verbatim(&exe);
    log(&format!(
        "Resolved serve invocation: {}",
        serde_json::json!({ "exe": exe })
    ));
    Ok(ServeInvocation {
        exe,
        args: vec!["serve".to_string()],
    })
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
}

/// Directories that may hold the packaged web assets (favicon/logo).
pub fn icon_search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(d) = exe_dir() {
        dirs.push(d.join("server").join("assets"));
        dirs.push(d.join("assets"));
        dirs.push(d.join("web").join("assets"));
        // dev layout: <repo>/rust/target/{debug,release}/tokenlab(.exe)
        for anc in d.ancestors().skip(1).take(4) {
            dirs.push(anc.join("web").join("public").join("assets"));
            dirs.push(anc.join("web").join("dist").join("assets"));
        }
    }
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("web");
    dirs.push(manifest.join("public").join("assets"));
    dirs.push(manifest.join("dist").join("assets"));
    dirs
}

/// Resolve package favicon.ico on disk.
fn resolve_package_icon() -> Option<String> {
    icon_search_dirs()
        .into_iter()
        .map(|d| d.join("favicon.ico"))
        .find(|p| p.exists())
        .map(|p| strip_verbatim(&p))
}

/// Write the bundled favicon to `%LOCALAPPDATA%\tokenlab\app.ico` (stable
/// location) and return its path.
pub fn materialize_embedded_icon() -> Option<String> {
    let dest = desktop_icon_path();
    let _ = std::fs::create_dir_all(data_dir());
    match std::fs::read(&dest) {
        Ok(existing) if existing == EMBEDDED_ICON => return Some(dest),
        _ => {}
    }
    match std::fs::write(&dest, EMBEDDED_ICON) {
        Ok(()) => Some(dest),
        Err(e) => {
            log_error(&format!("Embedded icon write failed: {e}"));
            None
        }
    }
}

fn path_exists(p: &str) -> bool {
    Path::new(p).exists()
}

// ---------------------------------------------------------------------------
// process helpers

/// `execFile` equivalent: Err on spawn failure, non-zero exit or timeout.
async fn exec_file(program: &str, args: &[String], timeout_ms: Option<u64>) -> Result<String, String> {
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW (windowsHide)
    }
    let fut = cmd.output();
    let out = match timeout_ms {
        Some(ms) => match tokio::time::timeout(Duration::from_millis(ms), fut).await {
            Ok(r) => r,
            Err(_) => return Err(format!("Command timed out after {ms}ms: {program}")),
        },
        None => fut.await,
    }
    .map_err(|e| format!("spawn {program} failed: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "Command failed: {} {}\n{}",
            program,
            args.join(" "),
            stderr
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

fn svec(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

// ---------------------------------------------------------------------------
// stop sentinel

pub async fn write_stop_sentinel() {
    log(&format!("Writing stop sentinel: {}", stop_sentinel_path()));
    let r: std::io::Result<()> = async {
        tokio::fs::create_dir_all(data_dir()).await?;
        tokio::fs::write(stop_sentinel_path(), "stop").await
    }
    .await;
    if let Err(e) = r {
        log_error(&format!("Failed to write stop sentinel: {e}"));
    }
}

pub async fn clear_stop_sentinel() {
    log(&format!("Clearing stop sentinel: {}", stop_sentinel_path()));
    // NotFound is the normal case (no prior Quit).
    for attempt in 0..3 {
        match tokio::fs::remove_file(stop_sentinel_path()).await {
            Ok(()) => return,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied && attempt < 2 => {
                // Antivirus may briefly hold the file on Windows.
                tokio::time::sleep(Duration::from_millis(150)).await;
            }
            Err(e) => {
                log_error(&format!("Failed to clear stop sentinel: {e}"));
                return;
            }
        }
    }
}

fn vbs_q(s: &str) -> String {
    s.replace('"', "\"\"")
}

/// WSH decodes BOM-less files with the ANSI code page, which mangles non-ASCII
/// paths. UTF-16LE with a BOM is read correctly.
fn encode_vbs(content: &str) -> Vec<u8> {
    let mut out = vec![0xFF, 0xFE];
    for u in content.encode_utf16() {
        out.extend_from_slice(&u.to_le_bytes());
    }
    out
}

/// Dev builds live under `target\`, which `cargo build`/`clean` overwrite or
/// delete. Registered launchers must point at a stable copy instead.
fn is_build_output(exe: &Path) -> bool {
    let comps: Vec<_> = exe.components().map(|c| c.as_os_str().to_owned()).collect();
    comps.windows(2).any(|w| {
        w[0].eq_ignore_ascii_case("target")
            && (w[1].eq_ignore_ascii_case("release") || w[1].eq_ignore_ascii_case("debug"))
    })
}

fn stable_exe_dest(exe: &Path) -> Option<PathBuf> {
    let name = exe.file_name()?;
    Some(
        Path::new(&local_app_data_dir())
            .join("Programs")
            .join("tokenlab")
            .join(name),
    )
}

/// Return the executable path to register. When running from a cargo `target`
/// directory (Windows), install a copy to `%LOCALAPPDATA%\Programs\tokenlab`
/// and return that path. A running copy is swapped by renaming it aside.
fn ensure_stable_exe_blocking(exe: &str) -> String {
    let src = Path::new(exe);
    if !cfg!(windows) || !is_build_output(src) {
        return exe.to_string();
    }
    let Some(dest) = stable_exe_dest(src) else {
        return exe.to_string();
    };
    // Refresh the installed copy unless it has the same size and is at least as
    // new as the source (a rebuild changes size and/or mtime).
    if let (Ok(d), Ok(s)) = (std::fs::metadata(&dest), std::fs::metadata(src)) {
        let same_len = d.len() == s.len();
        let dest_not_older = match (d.modified(), s.modified()) {
            (Ok(dm), Ok(sm)) => dm >= sm,
            _ => false,
        };
        if same_len && dest_not_older {
            return strip_verbatim(&dest);
        }
    }
    let result: std::io::Result<()> = (|| {
        let dir = dest.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(dir)?;
        let tmp = dest.with_extension("exe.new");
        let _ = std::fs::remove_file(&tmp);
        std::fs::copy(src, &tmp)?;
        // Unique aside name: a previous .old may still be a running image and
        // cannot be deleted or overwritten.
        let old = dest.with_extension(format!("exe.{}.old", std::process::id()));
        let mut moved = false;
        if dest.exists() {
            std::fs::rename(&dest, &old)?;
            moved = true;
        }
        if let Err(e) = std::fs::rename(&tmp, &dest) {
            // Put the previous copy back so the registration never dangles.
            if moved {
                let _ = std::fs::rename(&old, &dest);
            }
            return Err(e);
        }
        // Best-effort cleanup of leftover aside copies (running ones stay locked).
        if let Ok(rd) = std::fs::read_dir(dir) {
            for ent in rd.flatten() {
                let n = ent.file_name().to_string_lossy().to_ascii_lowercase();
                if n.ends_with(".old") {
                    let _ = std::fs::remove_file(ent.path());
                }
            }
        }
        Ok(())
    })();
    match result {
        Ok(()) => {
            log(&format!("Installed stable executable: {}", dest.display()));
            strip_verbatim(&dest)
        }
        Err(e) => {
            log_error(&format!("Stable exe install failed: {e}"));
            if dest.exists() {
                strip_verbatim(&dest)
            } else {
                log_error("Registering the build-output path; it breaks on rebuild/clean");
                exe.to_string()
            }
        }
    }
}

/// Blocking variant for `ensure` (which must stay synchronous): the path to
/// register/spawn, installing or refreshing the stable copy when `exe` is a
/// cargo build output.
pub fn stable_exe_blocking(exe: &str) -> String {
    ensure_stable_exe_blocking(exe)
}

async fn ensure_stable_exe(exe: String) -> String {
    let fallback = exe.clone();
    tokio::task::spawn_blocking(move || ensure_stable_exe_blocking(&exe))
        .await
        .unwrap_or(fallback)
}

// ---------------------------------------------------------------------------
// registry

static REG_SZ_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"(?m)REG_SZ\s+(.+)$").unwrap());

async fn reg_query_run() -> Option<String> {
    let out = exec_file(
        "reg",
        &svec(&["query", RUN_KEY, "/v", AUTOSTART_NAME]),
        Some(5000),
    )
    .await
    .ok()?;
    REG_SZ_RE
        .captures(&out)
        .map(|c| js_trim(c.get(1).map(|m| m.as_str()).unwrap_or("")).to_string())
}

async fn reg_set_run(command: &str) -> Result<(), String> {
    exec_file(
        "reg",
        &svec(&[
            "add",
            RUN_KEY,
            "/v",
            AUTOSTART_NAME,
            "/t",
            "REG_SZ",
            "/d",
            command,
            "/f",
        ]),
        Some(5000),
    )
    .await
    .map(|_| ())
}

async fn reg_delete_run() -> bool {
    exec_file(
        "reg",
        &svec(&["delete", RUN_KEY, "/v", AUTOSTART_NAME, "/f"]),
        Some(5000),
    )
    .await
    .is_ok()
}

// ---------------------------------------------------------------------------
// scheduled task (periodic `ensure`)

fn xml_esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// `conhost.exe --headless` lets a console program run with no visible window
/// when started by Task Scheduler (Windows 10 1809+). `None` when absent.
fn conhost_path() -> Option<String> {
    let root = env_nonempty("SystemRoot").or_else(|| env_nonempty("windir"))?;
    let p = Path::new(&root).join("System32").join("conhost.exe");
    p.exists().then(|| p.to_string_lossy().to_string())
}

/// Task definition: logon trigger plus a time trigger repeating every minute
/// (a LogonTrigger alone never fires in the already-open session),  hidden, current user, least
/// privilege, never start a second instance, keep running on battery.
pub(crate) fn build_task_xml(exe: &str, user: Option<&str>, conhost: Option<&str>) -> String {
    let (command, arguments) = match conhost {
        Some(c) => (c.to_string(), format!("--headless \"{exe}\" ensure")),
        None => (exe.to_string(), "ensure".to_string()),
    };
    let user_el = user
        .map(|u| format!("<UserId>{}</UserId>", xml_esc(u)))
        .unwrap_or_default();
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>TokenLab: keeps the local dashboard server running (runs "tokenlab ensure" at logon and every minute).</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Repetition>
        <Interval>PT1M</Interval>
        <StopAtDurationEnd>false</StopAtDurationEnd>
      </Repetition>
      <Enabled>true</Enabled>
      {user_el}
    </LogonTrigger>
    <TimeTrigger>
      <StartBoundary>2020-01-01T00:00:00</StartBoundary>
      <Repetition>
        <Interval>PT1M</Interval>
        <StopAtDurationEnd>false</StopAtDurationEnd>
      </Repetition>
      <Enabled>true</Enabled>
    </TimeTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      {user_el}
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>true</Hidden>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>7</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{command}</Command>
      <Arguments>{arguments}</Arguments>
    </Exec>
  </Actions>
</Task>
"#,
        command = xml_esc(&command),
        arguments = xml_esc(&arguments),
    )
}

fn current_user_id() -> Option<String> {
    let name = env_nonempty("USERNAME")?;
    Some(match env_nonempty("USERDOMAIN") {
        Some(d) => format!("{d}\\{name}"),
        None => name,
    })
}

async fn create_task(exe: &str) -> Result<(), String> {
    let xml = build_task_xml(exe, current_user_id().as_deref(), conhost_path().as_deref());
    tokio::fs::create_dir_all(data_dir())
        .await
        .map_err(|e| e.to_string())?;
    let xml_path = pjoin(&[data_dir().as_str(), "ensure-task.xml"]);
    tokio::fs::write(&xml_path, encode_vbs(&xml))
        .await
        .map_err(|e| e.to_string())?;
    let r = exec_file(
        "schtasks",
        &svec(&["/Create", "/TN", TASK_NAME, "/XML", &xml_path, "/F"]),
        Some(20_000),
    )
    .await
    .map(|_| ());
    let _ = tokio::fs::remove_file(&xml_path).await;
    r
}

async fn task_exists() -> bool {
    exec_file("schtasks", &svec(&["/Query", "/TN", TASK_NAME]), Some(8_000))
        .await
        .is_ok()
}

async fn delete_task() -> bool {
    exec_file("schtasks", &svec(&["/Delete", "/TN", TASK_NAME, "/F"]), Some(10_000))
        .await
        .is_ok()
}

// ---------------------------------------------------------------------------
// legacy wscript supervisor (autostart.vbs) migration

/// PIDs of wscript/cscript hosting OUR legacy autostart.vbs (matched by its
/// full path, so another product's script is never touched).
async fn list_legacy_supervisor_pids() -> Vec<u32> {
    if !cfg!(windows) {
        return Vec::new();
    }
    let key = launcher_path().to_lowercase().replace('\'', "''");
    let script = format!(
        "Get-CimInstance Win32_Process -Filter \"Name='wscript.exe' OR Name='cscript.exe'\" | Where-Object {{ $_.CommandLine -and $_.CommandLine.ToLower().Contains('{key}') }} | Select-Object -ExpandProperty ProcessId"
    );
    let args = svec(&["-NoProfile", "-NonInteractive", "-Command", &script]);
    match exec_file("powershell.exe", &args, Some(8000)).await {
        Ok(stdout) => stdout
            .lines()
            .filter_map(|s| js_trim(s).parse::<u32>().ok())
            .filter(|n| *n > 0)
            .collect(),
        Err(e) => {
            log_error(&format!("list legacy supervisors failed: {e}"));
            Vec::new()
        }
    }
}

/// Kill legacy supervisor hosts. The serve they spawned keeps running;
/// `ensure` adopts it.
async fn kill_legacy_supervisors() -> usize {
    let pids = list_legacy_supervisor_pids().await;
    for pid in &pids {
        log(&format!("Stopping legacy wscript supervisor pid {pid}"));
        let r = exec_file(
            "taskkill",
            &["/F".to_string(), "/PID".to_string(), pid.to_string()],
            Some(8000),
        )
        .await;
        if let Err(e) = r {
            log_error(&format!("taskkill legacy supervisor {pid} failed: {e}"));
        }
    }
    pids.len()
}

/// Stop legacy supervisors and retire `autostart.vbs` (renamed `.legacy`).
async fn migrate_legacy_launcher() {
    let vbs = launcher_path();
    let n = kill_legacy_supervisors().await;
    if n > 0 {
        log(&format!("Legacy supervisors stopped: {n}"));
    }
    if path_exists(&vbs) {
        let legacy = format!("{vbs}.legacy");
        let _ = tokio::fs::remove_file(&legacy).await;
        match tokio::fs::rename(&vbs, &legacy).await {
            Ok(()) => log(&format!("Legacy launcher retired: {legacy}")),
            Err(e) => {
                log_error(&format!("Could not rename legacy launcher ({e}); deleting"));
                let _ = tokio::fs::remove_file(&vbs).await;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// install / uninstall

/// HKCU Run command. The binary is console-subsystem, so wrap it in
/// `conhost --headless` (when available) to avoid a visible console at login.
fn run_command(exe: &str, conhost: Option<&str>) -> String {
    match conhost {
        Some(c) => format!("\"{c}\" --headless \"{exe}\" ensure --login"),
        None => format!("\"{exe}\" ensure --login"),
    }
}

/// Run one ensure pass off the async runtime (it blocks on a short HTTP probe).
pub async fn start_server_now(port: u16) -> crate::ensure::Outcome {
    tokio::task::spawn_blocking(move || crate::ensure::ensure_once(port, false))
        .await
        .unwrap_or_else(|e| crate::ensure::Outcome {
            ok: false,
            spawned: false,
            message: format!("ensure task failed: {e}"),
        })
}

/// Max wait for a graceful stop (scan-cache flush) before killing the server.
const SERVER_STOP_WAIT: Duration = Duration::from_secs(40);

async fn server_alive(port: u16) -> bool {
    tokio::task::spawn_blocking(move || crate::ensure::server_alive(port))
        .await
        .unwrap_or(false)
}

async fn install_windows() -> AutostartResult {
    log("Installing Windows autostart");
    let cur = match resolve_exe_path() {
        Ok(p) => p,
        Err(msg) => {
            log_error(&msg);
            return AutostartResult {
                ok: false,
                message: msg,
                status: get_autostart_status().await,
            };
        }
    };
    let exe = ensure_stable_exe(cur).await;
    migrate_legacy_launcher().await;

    let run_cmd = run_command(&exe, conhost_path().as_deref());
    log(&format!("Run command: {run_cmd}"));
    // HKCU Run: no admin needed, visible in Settings -> Apps -> Startup. The
    // value name is unchanged, so older installs are migrated, not duplicated.
    match reg_set_run(&run_cmd).await {
        Ok(()) => log("Registry Run key set successfully"),
        Err(msg) => {
            log_error(&format!("Failed to write registry Run key: {msg}"));
            return AutostartResult {
                ok: false,
                message: format!("Failed to write registry Run key: {msg}"),
                status: get_autostart_status().await,
            };
        }
    }
    let mut task_note = String::new();
    match create_task(&exe).await {
        Ok(()) => log(&format!("Scheduled task {TASK_NAME} created")),
        Err(e) => {
            log_error(&format!("Scheduled task creation failed (Run key still active): {e}"));
            task_note = format!(
                " Note: the {TASK_NAME} scheduled task could not be created ({}); the server starts at login but is not re-checked every minute.",
                e.lines().next().unwrap_or("error")
            );
        }
    }

    // Autostart on means the user wants it running: lift an old explicit quit
    // and start (or adopt) the server now.
    clear_stop_sentinel().await;
    let started = start_server_now(crate::ensure::default_port()).await;
    if !started.ok {
        log_error(&format!("Initial ensure failed: {}", started.message));
    }

    let status = get_autostart_status().await;
    log(&format!(
        "Autostart installed, status: {}",
        serde_json::to_string(&status).unwrap_or_default()
    ));
    AutostartResult {
        ok: true,
        message: format!(
            "Autostart enabled. tokenlab starts at login and a per-user scheduled task re-checks it every minute (restarts after a crash, hang or kill). Tray Quit stops it until next login; 'tokenlab autostart off' removes everything.{task_note}"
        ),
        status,
    }
}

async fn uninstall_windows() -> AutostartResult {
    log("Uninstalling Windows autostart");
    let reg_removed = reg_delete_run().await;
    let task_removed = delete_task().await;
    log(&format!(
        "Registry removed: {reg_removed}, scheduled task removed: {task_removed}"
    ));

    // stop.flag first so no ensure run (or legacy supervisor) can resurrect the
    // server. A running serve polls it and does its normal graceful shutdown;
    // only if that overruns do we kill it.
    // Retire legacy supervisors first so none can relaunch the server while it
    // is being stopped.
    let n = kill_legacy_supervisors().await;
    if n > 0 {
        log(&format!("Legacy supervisors stopped: {n}"));
    }
    write_stop_sentinel().await;
    let port = crate::ensure::default_port();
    if server_alive(port).await {
        let deadline = std::time::Instant::now() + SERVER_STOP_WAIT;
        while std::time::Instant::now() < deadline && server_alive(port).await {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        if server_alive(port).await {
            let killed = tokio::task::spawn_blocking(move || crate::ensure::kill_serve_if_any(port))
                .await
                .unwrap_or(false);
            log(&format!("Server force-stopped after graceful wait: {killed}"));
        }
    }

    // Legacy launcher files from older installs.
    for suffix in ["", ".legacy"] {
        let f = format!("{}{suffix}", launcher_path());
        if path_exists(&f) {
            match tokio::fs::remove_file(&f).await {
                Ok(()) => log(&format!("Launcher removed: {f}")),
                Err(e) => log_error(&format!("Failed to remove launcher {f}: {e}")),
            }
        }
    }

    // Leftover Startup-folder copy from much older installs.
    {
        let appdata = std::env::var("APPDATA").unwrap_or_default();
        let legacy = Path::new(&appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Startup")
            .join("TokenLab.vbs");
        if legacy.exists() {
            match tokio::fs::remove_file(&legacy).await {
                Ok(()) => log(&format!("Legacy startup shortcut removed: {}", legacy.display())),
                Err(e) => log_error(&format!("Failed to remove legacy shortcut: {e}")),
            }
        }
    }

    let status = get_autostart_status().await;
    log(&format!(
        "Autostart uninstalled, status: {}",
        serde_json::to_string(&status).unwrap_or_default()
    ));
    let message = if !reg_removed && !task_removed {
        "Autostart was already off.".to_string()
    } else {
        "Autostart disabled (Run key and scheduled task removed; the server was stopped).".to_string()
    };
    AutostartResult { ok: true, message, status }
}

pub async fn get_autostart_status() -> AutostartStatus {
    log("Getting autostart status");
    let exe = match resolve_exe_path() {
        Ok(p) => p,
        Err(e) => {
            log_error(&e);
            "tokenlab".to_string()
        }
    };
    let command = run_command(&exe, conhost_path().as_deref());

    if !cfg!(windows) {
        log("Autostart status: not Windows");
        return AutostartStatus {
            platform: host_platform().to_string(),
            enabled: false,
            run_key: None,
            scheduled_task: None,
            method: None,
            detail: Some("Autostart is currently implemented for Windows only.".to_string()),
            command: Some(command),
        };
    }

    let (reg, task) = tokio::join!(reg_query_run(), task_exists());
    let run_key = reg.as_deref().map_or(false, |s| !s.is_empty());
    let enabled = run_key || task;
    let mut detail = format!(
        "Run key (HKCU {AUTOSTART_NAME}): {}; scheduled task {TASK_NAME}: {}",
        if run_key { reg.clone().unwrap_or_default() } else { "missing".to_string() },
        if task { "present" } else { "missing" }
    );
    if reg
        .as_deref()
        .map_or(false, |s| s.to_ascii_lowercase().contains("autostart.vbs"))
    {
        detail.push_str(" [legacy wscript registration: run 'tokenlab autostart on' to migrate]");
    }
    if path_exists(&launcher_path()) {
        detail.push_str(" [legacy autostart.vbs still on disk]");
    }
    let method = match (run_key, task) {
        (true, true) => Some("HKCU Run + Scheduled Task (ensure at login and every minute)"),
        (true, false) => Some("HKCU Run only (no periodic re-check)"),
        (false, true) => Some("Scheduled Task only (no Run key)"),
        (false, false) => None,
    };
    let status = AutostartStatus {
        platform: "win32".to_string(),
        enabled,
        run_key: Some(run_key),
        scheduled_task: Some(task),
        method: method.map(str::to_string),
        detail: Some(if enabled {
            detail
        } else {
            "Not registered for login startup.".to_string()
        }),
        command: Some(command),
    };
    log(&format!(
        "Autostart status: {}",
        serde_json::to_string(&status).unwrap_or_default()
    ));
    status
}

pub async fn enable_autostart() -> AutostartResult {
    log("enableAutostart called");
    if !cfg!(windows) {
        log_error("Autostart enable failed: not Windows");
        return AutostartResult {
            ok: false,
            message: "Autostart is currently supported on Windows only.".to_string(),
            status: get_autostart_status().await,
        };
    }
    install_windows().await
}

pub async fn disable_autostart() -> AutostartResult {
    log("disableAutostart called");
    if !cfg!(windows) {
        log_error("Autostart disable failed: not Windows");
        return AutostartResult {
            ok: false,
            message: "Autostart is currently supported on Windows only.".to_string(),
            status: get_autostart_status().await,
        };
    }
    uninstall_windows().await
}

// ---------------------------------------------------------------------------
// desktop shortcut

/// Write a hidden desktop launcher VBS:
/// runs `tokenlab setup --open` (start serve+tray if needed, open dashboard)
/// without a console flash.
async fn write_desktop_launcher_vbs() -> Result<String, String> {
    let inv = resolve_serve_invocation()?;
    tokio::fs::create_dir_all(data_dir())
        .await
        .map_err(|e| e.to_string())?;
    let vbs_path = desktop_launcher_path();
    let exe_q = vbs_q(&ensure_stable_exe(inv.exe.clone()).await);
    // setup: ensure autostart, start supervised serve + tray, open browser (hidden console)
    let content = [
        "' TokenLab desktop launcher (generated)".to_string(),
        "Set sh = CreateObject(\"WScript.Shell\")".to_string(),
        format!("sh.Run \"\"\"{exe_q}\"\" setup --open\", 0, False"),
        String::new(),
    ]
    .join("\r\n");
    tokio::fs::write(&vbs_path, encode_vbs(&content))
        .await
        .map_err(|e| e.to_string())?;
    log(&format!("Desktop launcher written: {vbs_path}"));
    Ok(vbs_path)
}

fn os_homedir_fallback() -> String {
    env_nonempty("HOME")
        .or_else(|| env_nonempty("USERPROFILE"))
        .unwrap_or_else(crate::util::cwd_string)
}

async fn resolve_windows_desktop_dir() -> String {
    let args = svec(&[
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "[Environment]::GetFolderPath('Desktop')",
    ]);
    match exec_file("powershell.exe", &args, Some(8000)).await {
        Ok(stdout) => {
            let dir = js_trim(&stdout).to_string();
            if !dir.is_empty() && Path::new(&dir).exists() {
                return dir;
            }
        }
        Err(e) => log_error(&format!("GetFolderPath Desktop failed: {e}")),
    }
    // Fallbacks (OneDrive Desktop is common on modern Windows)
    let one_drive = env_nonempty("OneDrive");
    let profile = env_nonempty("USERPROFILE");
    let candidates: Vec<PathBuf> = [
        one_drive.as_ref().map(|o| Path::new(o).join("Desktop")),
        profile.as_ref().map(|p| Path::new(p).join("Desktop")),
        profile.as_ref().map(|p| Path::new(p).join("OneDrive").join("Desktop")),
    ]
    .into_iter()
    .flatten()
    .collect();
    for c in candidates {
        if c.exists() {
            return c.to_string_lossy().to_string();
        }
    }
    match profile {
        Some(p) => Path::new(&p).join("Desktop").to_string_lossy().to_string(),
        None => Path::new(&os_homedir_fallback()).join("Desktop").to_string_lossy().to_string(),
    }
}

fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
}

/// Create/refresh "TokenLab.lnk" on the user Desktop (Windows).
/// Called from setup so users can double-click to start the app.
pub async fn install_desktop_shortcut() -> DesktopShortcutResult {
    log("installDesktopShortcut called");
    if !cfg!(windows) {
        // Best-effort Linux .desktop; macOS gets a simple .command launcher
        return install_desktop_shortcut_non_windows().await;
    }

    let result: Result<String, String> = async {
        let vbs = write_desktop_launcher_vbs().await?;
        // Stable icon under %LOCALAPPDATA% so the .lnk keeps working after package updates
        let mut icon = desktop_icon_path();
        match resolve_package_icon() {
            Some(icon_src) => match std::fs::copy(&icon_src, &icon) {
                Ok(_) => log(&format!("Desktop icon copied: {icon_src} -> {icon}")),
                Err(e) => {
                    log_error(&format!("Icon copy failed: {e}"));
                    icon = icon_src;
                }
            },
            None => match materialize_embedded_icon() {
                Some(p) => {
                    icon = p;
                    log("Package icon not found on disk; using bundled icon");
                }
                None => {
                    icon = String::new();
                    log("Package icon not found; shortcut will use default icon");
                }
            },
        }

        let desktop = resolve_windows_desktop_dir().await;
        tokio::fs::create_dir_all(&desktop)
            .await
            .map_err(|e| e.to_string())?;
        let lnk_path = Path::new(&desktop)
            .join("TokenLab.lnk")
            .to_string_lossy()
            .to_string();

        let ps = [
            "$ErrorActionPreference = 'Stop'".to_string(),
            format!("$desktop = {}", json_str(&desktop)),
            format!("$lnkPath = {}", json_str(&lnk_path)),
            format!("$vbs = {}", json_str(&vbs)),
            format!("$icon = {}", json_str(&icon)),
            "$w = New-Object -ComObject WScript.Shell".to_string(),
            "$s = $w.CreateShortcut($lnkPath)".to_string(),
            "$s.TargetPath = 'wscript.exe'".to_string(),
            "$s.Arguments = '\"' + $vbs + '\"'".to_string(),
            "$s.WorkingDirectory = [IO.Path]::GetDirectoryName($vbs)".to_string(),
            "$s.WindowStyle = 7".to_string(),
            "$s.Description = 'TokenLab \u{2014} start local usage dashboard'".to_string(),
            "if ($icon -and (Test-Path -LiteralPath $icon)) { $s.IconLocation = $icon }".to_string(),
            "$s.Save()".to_string(),
            "Write-Output $lnkPath".to_string(),
        ]
        .join("; ");

        let stdout = exec_file(
            "powershell.exe",
            &svec(&["-NoProfile", "-NonInteractive", "-STA", "-Command", &ps]),
            Some(15000),
        )
        .await?;
        let trimmed = js_trim(&stdout).to_string();
        Ok(if trimmed.is_empty() { lnk_path } else { trimmed })
    }
    .await;

    match result {
        Ok(created) => {
            log(&format!("Desktop shortcut created: {created}"));
            DesktopShortcutResult {
                ok: true,
                message: format!("Desktop shortcut: {created}"),
                path: Some(created),
            }
        }
        Err(msg) => {
            log_error(&format!("installDesktopShortcut failed: {msg}"));
            DesktopShortcutResult {
                ok: false,
                message: format!("Desktop shortcut failed: {msg}"),
                path: None,
            }
        }
    }
}

#[cfg(unix)]
fn write_executable(path: &str, body: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o755)
        .open(path)?;
    f.write_all(body.as_bytes())
}

#[cfg(not(unix))]
fn write_executable(path: &str, body: &str) -> std::io::Result<()> {
    std::fs::write(path, body)
}

async fn install_desktop_shortcut_non_windows() -> DesktopShortcutResult {
    let fail = |msg: String| DesktopShortcutResult {
        ok: false,
        message: format!("Desktop shortcut failed: {msg}"),
        path: None,
    };
    let inv = match resolve_serve_invocation() {
        Ok(i) => i,
        Err(e) => return fail(e),
    };
    let home = env_nonempty("HOME").unwrap_or_else(os_homedir_fallback);
    let desktop = Path::new(&home).join("Desktop");
    if !desktop.exists() {
        return DesktopShortcutResult {
            ok: false,
            message: "Desktop folder not found".to_string(),
            path: None,
        };
    }
    let exe_dir = Path::new(&inv.exe)
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();

    if host_platform() == "darwin" {
        let cmd_path = desktop.join("TokenLab.command").to_string_lossy().to_string();
        let body = [
            "#!/bin/bash".to_string(),
            format!("cd {}", json_str(&exe_dir)),
            format!("exec {} setup", json_str(&inv.exe)),
            String::new(),
        ]
        .join("\n");
        if let Err(e) = write_executable(&cmd_path, &body) {
            return fail(e.to_string());
        }
        let _ = exec_file("chmod", &svec(&["+x", &cmd_path]), None).await;
        return DesktopShortcutResult {
            ok: true,
            message: format!("Desktop launcher: {cmd_path}"),
            path: Some(cmd_path),
        };
    }

    // Linux .desktop
    let desktop_file = desktop.join("tokenlab.desktop").to_string_lossy().to_string();
    let icon_src = resolve_package_icon().or_else(materialize_embedded_icon);
    let lines: Vec<String> = [
        "[Desktop Entry]".to_string(),
        "Type=Application".to_string(),
        "Name=TokenLab".to_string(),
        "Comment=Local AI token usage & cost dashboard".to_string(),
        format!("Exec={} setup", json_str(&inv.exe)),
        "Terminal=false".to_string(),
        "Categories=Utility;Development;".to_string(),
        icon_src.map(|i| format!("Icon={i}")).unwrap_or_default(),
        String::new(),
    ]
    .into_iter()
    .filter(|l| !l.is_empty())
    .collect();
    if let Err(e) = write_executable(&desktop_file, &lines.join("\n")) {
        return fail(e.to_string());
    }
    DesktopShortcutResult {
        ok: true,
        message: format!("Desktop launcher: {desktop_file}"),
        path: Some(desktop_file),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_serializes_camel_case_without_undefined() {
        let s = AutostartStatus {
            platform: "win32".into(),
            enabled: false,
            run_key: None,
            scheduled_task: None,
            method: None,
            detail: Some("x".into()),
            command: Some("y".into()),
        };
        assert_eq!(
            serde_json::to_string(&s).unwrap(),
            r#"{"platform":"win32","enabled":false,"detail":"x","command":"y"}"#
        );
        let s2 = AutostartStatus { run_key: Some(true), scheduled_task: Some(false), ..s };
        let j = serde_json::to_string(&s2).unwrap();
        assert!(j.contains(r#""runKey":true"#) && j.contains(r#""scheduledTask":false"#));
    }

    #[test]
    fn utf16_encoding_has_bom_and_keeps_non_ascii() {
        let text = "C:\\Users\\Nguy\u{1ec5}n\\tokenlab.exe";
        let bytes = encode_vbs(text);
        assert_eq!(&bytes[..2], &[0xFF, 0xFE]);
        let units: Vec<u16> = bytes[2..]
            .chunks(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        assert_eq!(String::from_utf16(&units).unwrap(), text);
    }

    #[test]
    fn task_xml_has_required_settings() {
        let x = build_task_xml("C:\\Apps\\a&b\\tokenlab.exe", Some("PC\\me"), None);
        assert!(x.contains("<Interval>PT1M</Interval>"));
        assert!(x.contains("<LogonTrigger>"));
        assert!(x.contains("<TimeTrigger>"));
        assert!(x.contains("<MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>"));
        assert!(x.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"));
        assert!(x.contains("<StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>"));
        assert!(x.contains("<Hidden>true</Hidden>"));
        assert!(x.contains("<RunLevel>LeastPrivilege</RunLevel>"));
        assert!(x.contains("<UserId>PC\\me</UserId>"));
        assert!(x.contains("<Command>C:\\Apps\\a&amp;b\\tokenlab.exe</Command>"));
        assert!(x.contains("<Arguments>ensure</Arguments>"));
    }

    #[test]
    fn task_xml_conhost_wrapper_quotes_exe() {
        let x = build_task_xml("C:\\t\\tokenlab.exe", None, Some("C:\\Windows\\System32\\conhost.exe"));
        assert!(x.contains("<Command>C:\\Windows\\System32\\conhost.exe</Command>"));
        assert!(x.contains("<Arguments>--headless &quot;C:\\t\\tokenlab.exe&quot; ensure</Arguments>"));
        assert!(!x.contains("<UserId>"));
    }

    #[test]
    fn run_command_has_no_wscript() {
        let c = run_command("C:\\a b\\tokenlab.exe", None);
        assert_eq!(c, "\"C:\\a b\\tokenlab.exe\" ensure --login");
        assert!(!c.contains("wscript"));
        let h = run_command("C:\\a b\\tokenlab.exe", Some("C:\\Windows\\System32\\conhost.exe"));
        assert_eq!(
            h,
            "\"C:\\Windows\\System32\\conhost.exe\" --headless \"C:\\a b\\tokenlab.exe\" ensure --login"
        );
    }

    #[test]
    fn build_output_detection() {
        assert!(is_build_output(Path::new("C:\\Dev\\TokenLab\\rust\\target\\release\\tokenlab.exe")));
        assert!(!is_build_output(Path::new("C:\\Apps\\tokenlab\\tokenlab.exe")));
        assert!(!is_build_output(Path::new("C:\\Users\\x\\target\\app\\tokenlab.exe")));
    }

    #[test]
    fn reg_sz_regex_extracts_value() {
        let out = "\r\nHKEY_CURRENT_USER\\...\\Run\r\n    XLabToken    REG_SZ    wscript.exe \"C:\\a b\\autostart.vbs\"\r\n\r\n";
        let m = REG_SZ_RE.captures(out).unwrap();
        assert_eq!(js_trim(&m[1]), "wscript.exe \"C:\\a b\\autostart.vbs\"");
    }
}
