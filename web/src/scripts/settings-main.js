const $ = (id) => document.getElementById(id);

const ICONS = {
  moon: '<svg class="ui-icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M21 14.5A8.5 8.5 0 0 1 9.5 3 7 7 0 1 0 21 14.5z"/></svg>',
  sun: '<svg class="ui-icon" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M4.93 19.07l1.41-1.41M17.66 6.34l1.41-1.41"/></svg>',
  settings: '<svg class="ui-icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M9.594 3.94c.09-.542.56-.94 1.11-.94h2.593c.55 0 1.02.398 1.11.94l.213 1.281c.063.374.313.686.645.87.074.04.147.083.22.127.324.196.72.257 1.075.124l1.217-.456a1.125 1.125 0 0 1 1.37.49l1.296 2.247a1.125 1.125 0 0 1-.26 1.431l-1.003.827c-.293.241-.438.613-.43.992a6.776 6.776 0 0 1 0 .255c-.008.378.137.75.43.991l1.004.827c.424.35.534.954.26 1.43l-1.298 2.247a1.125 1.125 0 0 1-1.369.491l-1.217-.456c-.355-.133-.75-.072-1.076.124a6.57 6.57 0 0 1-.22.128c-.331.183-.581.495-.644.869l-.213 1.281c-.09.543-.56.94-1.11.94h-2.594c-.55 0-1.019-.398-1.11-.94l-.213-1.281c-.062-.374-.312-.686-.644-.87a6.52 6.52 0 0 1-.22-.127c-.325-.196-.72-.257-1.076-.124l-1.217.456a1.125 1.125 0 0 1-1.369-.49l-1.297-2.247a1.125 1.125 0 0 1 .26-1.431l1.004-.827c.292-.24.437-.613.43-.991a6.932 6.932 0 0 1 0-.255c.007-.38-.138-.751-.43-.992l-1.004-.827a1.125 1.125 0 0 1-.26-1.43l1.297-2.247a1.125 1.125 0 0 1 1.37-.491l1.216.456c.356.133.751.072 1.076-.124.072-.044.146-.086.22-.128.332-.183.582-.495.644-.869l.214-1.28z"/><path d="M15 12a3 3 0 1 1-6 0 3 3 0 0 1 6 0z"/></svg>',
  refresh: '<svg class="ui-icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M21 12a9 9 0 1 1-2.64-6.36"/><path d="M21 3v6h-6"/></svg>',
};

function applyTheme(mode) {
  document.documentElement.classList.toggle('dark', mode === 'dark');
  try { localStorage.setItem('tokenlab-theme', mode); } catch {}
  const btn = $('themeBtn');
  btn.innerHTML = mode === 'dark' ? ICONS.sun : ICONS.moon;
  btn.title = mode === 'dark' ? 'Light mode' : 'Dark mode';
  const label = mode === 'dark' ? 'Dark' : 'Light';
  const icon = mode === 'dark' ? ICONS.sun : ICONS.moon;
  $('settingsThemeBtn').innerHTML = icon + '<span>' + label + '</span>';
}
applyTheme((() => { try { return localStorage.getItem('tokenlab-theme'); } catch { return null; } })() === 'dark' ? 'dark' : 'light');
$('themeBtn').onclick = () => {
  applyTheme(document.documentElement.classList.contains('dark') ? 'light' : 'dark');
};
$('settingsThemeBtn').onclick = () => $('themeBtn').click();
$('settingsBtn').innerHTML = ICONS.settings;
$('rescanBtn').innerHTML = ICONS.refresh + '<span>Rescan</span>';

const TIMEZONES = [
  { value: 'local', label: 'Local (recommended)' },
  { value: 'Asia/Ho_Chi_Minh', label: 'Asia/Ho Chi Minh (UTC+7)' },
  { value: 'UTC', label: 'UTC' },
  { value: 'Asia/Bangkok', label: 'Asia/Bangkok' },
  { value: 'Asia/Singapore', label: 'Asia/Singapore' },
  { value: 'Asia/Tokyo', label: 'Asia/Tokyo' },
  { value: 'Asia/Shanghai', label: 'Asia/Shanghai' },
  { value: 'Asia/Seoul', label: 'Asia/Seoul' },
  { value: 'Asia/Kolkata', label: 'Asia/Kolkata' },
  { value: 'Europe/London', label: 'Europe/London' },
  { value: 'Europe/Paris', label: 'Europe/Paris' },
  { value: 'Europe/Berlin', label: 'Europe/Berlin' },
  { value: 'America/New_York', label: 'America/New York' },
  { value: 'America/Los_Angeles', label: 'America/Los Angeles' },
  { value: 'America/Chicago', label: 'America/Chicago' },
  { value: 'Australia/Sydney', label: 'Australia/Sydney' },
];

function fillTimezoneSelect(selected) {
  const sel = $('timezoneSelect');
  if (!sel) return;
  const cur = selected || 'local';
  const known = new Set(TIMEZONES.map((t) => t.value));
  sel.innerHTML = TIMEZONES.map(
    (t) => `<option value="${t.value}"${t.value === cur ? ' selected' : ''}>${t.label}</option>`,
  ).join('');
  if (cur && !known.has(cur)) {
    const opt = document.createElement('option');
    opt.value = cur;
    opt.textContent = cur;
    opt.selected = true;
    sel.appendChild(opt);
  }
}

function formatTodayStart(iso, tz) {
  if (!iso) return 'Sets when Today begins.';
  try {
    const d = new Date(iso);
    const zone = !tz || tz === 'local' ? undefined : tz;
    const nice = d.toLocaleString(undefined, {
      weekday: 'short',
      month: 'short',
      day: 'numeric',
      hour: '2-digit',
      minute: '2-digit',
      timeZone: zone,
      timeZoneName: 'short',
    });
    return 'Today began ' + nice;
  } catch {
    return 'Sets when Today begins.';
  }
}

let lastHealth = null;
/**
 * Authoritative cadence from /api/config. Kept so periodic refreshes
 * (loadHealth / the 30s tick) relabel from data instead of scraping the DOM,
 * which could race the programmatic <select> rebuild and reset the values.
 */
let lastScanValues = null;

/** fetch + JSON with timeout and HTTP status handling. Error bodies with JSON are returned as-is for non-ok. */
async function postJson(url, opts = {}, ms = 120000) {
  const o = { ...opts };
  if (typeof AbortSignal !== 'undefined' && typeof AbortSignal.timeout === 'function') {
    o.signal = AbortSignal.timeout(ms);
  }
  let r;
  try {
    r = await fetch(url, o);
  } catch (e) {
    if (e && (e.name === 'TimeoutError' || e.name === 'AbortError')) {
      throw new Error('Request timed out (it may still be running on the server)');
    }
    throw e;
  }
  const text = await r.text();
  let data = null;
  try { data = text ? JSON.parse(text) : null; } catch { /* non-JSON body */ }
  if (!r.ok) {
    const msg = data && data.error && data.error.message;
    throw new Error(msg || 'HTTP ' + r.status);
  }
  return data || {};
}

let healthBusy = false;
// Returns true/false for scanning, or null when the API is unreachable.
async function loadHealth() {
  if (healthBusy) return lastHealth ? Boolean(lastHealth.scanning) : null;
  healthBusy = true;
  try {
    const h = await postJson('/api/health', {}, 5000);
    lastHealth = h;
    $('meta').textContent = `v${h.version || ''}`;
    $('versionLabel').textContent = h.version || '\u2014';
    $('eventsLabel').textContent = Number(h.eventCount || 0).toLocaleString();
    $('scanningLabel').textContent = h.scanning ? 'Running' : 'Idle';
    $('scanningLabel').classList.toggle('is-busy', Boolean(h.scanning));
    $('pricingRevLabel').textContent = String(h.pricingRevision ?? '\u2014');
    $('runtimeLabel').textContent = `${h.platform || '\u2014'} \u00B7 ${h.node || '\u2014'}`;
    if (h.todayStartsAt) {
      $('todayStartsLabel').textContent = formatTodayStart(h.todayStartsAt, h.timezone);
    }
    updateScanWordHint(h, lastScanValues);
    return Boolean(h.scanning);
  } catch {
    $('meta').innerHTML = '<span class="err">Server unreachable. Start TokenLab, then reload.</span>';
    return null;
  } finally {
    healthBusy = false;
  }
}

/** Server errors are `{error:{code,message}}`; tolerate a plain string too. */
function apiErrorMessage(j, status) {
  const e = j && j.error;
  if (e && typeof e === 'object' && e.message) return String(e.message);
  if (typeof e === 'string' && e) return e;
  return 'HTTP ' + status;
}

function showGistLink(url, lastAt) {
  const row = $('gistLinkRow');
  const a = $('gistLink');
  const meta = $('gistMeta');
  if (!row || !a) return;
  if (url) {
    row.hidden = false;
    let safe = false;
    try { safe = new URL(url).protocol === 'https:'; } catch { /* not a URL */ }
    if (!safe) { row.hidden = true; return; }
    a.href = url;
    a.textContent = url;
    meta.textContent = lastAt ? ' \u00B7 ' + new Date(lastAt).toLocaleString() : '';
  } else {
    row.hidden = true;
  }
}

/* ---- Scanning ---- */
// Keep in sync with src/config.ts clamp ranges (1–60 min / 5–1440 min).
const SCAN_INTERVALS = [
  { value: 1, label: 'Every 1 minute (heavy)' },
  { value: 2, label: 'Every 2 minutes' },
  { value: 5, label: 'Every 5 minutes' },
  { value: 10, label: 'Every 10 minutes' },
  { value: 15, label: 'Every 15 minutes' },
  { value: 30, label: 'Every 30 minutes' },
  { value: 60, label: 'Every 60 minutes (recommended)' },
];
const SCAN_FULL_INTERVALS = [
  { value: 60, label: 'Every 1 hour (recommended)' },
  { value: 180, label: 'Every 3 hours' },
  { value: 360, label: 'Every 6 hours' },
  { value: 720, label: 'Every 12 hours' },
  { value: 1440, label: 'Every 24 hours' },
];
// Keep in sync with src/config.ts DEFAULT_SCAN_* (both 60 min).
const DEFAULT_SCAN_INTERVAL_MINUTES = 60;
const DEFAULT_SCAN_FULL_INTERVAL_MINUTES = 60;

function fillNumberSelect(id, options, selected, fallback) {
  const sel = $(id);
  if (!sel) return;
  const cur = Number(selected) > 0 ? Math.round(Number(selected)) : fallback;
  sel.innerHTML = options
    .map((o) => `<option value="${o.value}"${o.value === cur ? ' selected' : ''}>${o.label}</option>`)
    .join('');
  // Unknown value (hand-edited config.json) — surface it instead of lying.
  if (cur && !options.some((o) => o.value === cur)) {
    const opt = document.createElement('option');
    opt.value = String(cur);
    opt.textContent = `Every ${cur} minutes (custom)`;
    opt.selected = true;
    sel.appendChild(opt);
  }
}

function readScanForm() {
  // Never coalesce a failed read into a default: that silently rewrote the
  // user's saved cadence back to the 1 h default on reload. Treat it as unset.
  const mins = Number($('scanIntervalSelect')?.value);
  const full = Number($('scanFullIntervalSelect')?.value);
  return {
    periodicEnabled: $('scanPeriodicEnabled') ? $('scanPeriodicEnabled').checked : true,
    ...(Number.isFinite(mins) && mins > 0 ? { intervalMinutes: mins } : {}),
    ...(Number.isFinite(full) && full > 0 ? { fullIntervalMinutes: full } : {}),
  };
}

/** True while the scan form holds edits not yet saved. */
let scanDirty = false;

function applyScanForm(scan, health) {
  scanDirty = false;
  const on = scan?.periodicEnabled !== false;
  if ($('scanPeriodicEnabled')) $('scanPeriodicEnabled').checked = on;
  fillNumberSelect(
    'scanIntervalSelect',
    SCAN_INTERVALS,
    scan?.intervalMinutes,
    DEFAULT_SCAN_INTERVAL_MINUTES,
  );
  fillNumberSelect(
    'scanFullIntervalSelect',
    SCAN_FULL_INTERVALS,
    scan?.fullIntervalMinutes,
    DEFAULT_SCAN_FULL_INTERVAL_MINUTES,
  );
  // Only adopt values the server actually returned. A /api/config response
  // that failed to include `scan` (or omitted one field) must not blank the
  // authoritative cadence — that is what let the 30s tick fall back to the
  // stale <select> and relabel the saved cadence as the 1 h default.
  lastScanValues = {
    intervalMinutes: Number.isFinite(Number(scan?.intervalMinutes))
      ? Number(scan.intervalMinutes)
      : lastScanValues?.intervalMinutes,
    fullIntervalMinutes: Number.isFinite(Number(scan?.fullIntervalMinutes))
      ? Number(scan.fullIntervalMinutes)
      : lastScanValues?.fullIntervalMinutes,
  };
  updateScanWordHint(health, lastScanValues);
}

function describeScanAge(iso) {
  if (!iso) return 'Hasn\'t scanned yet this session';
  const ms = Date.now() - new Date(iso).getTime();
  if (!Number.isFinite(ms) || ms < 0) return 'Last scan: just now';
  const mins = Math.floor(ms / 60000);
  if (mins < 1) return 'Last scan: less than a minute ago';
  if (mins < 60) return `Last scan: ${mins} min ago`;
  const hours = Math.floor(mins / 60);
  if (hours < 24) return `Last scan: ${hours} h ${mins % 60} min ago`;
  return `Last scan: ${Math.floor(hours / 24)} day(s) ago`;
}

/**
 * `values` carries the cadence saved in /api/config. `health` (from
 * /api/health) also reports the server's resolved cadence, so we treat both
 * as authoritative and only fall back to the live <select> when neither
 * source answers. A missing read must never mean "default": the periodic 30s
 * tick used to do exactly that and relabel the saved choice as the 1 h default.
 *
 * Precedence: freshest /api/health value → cached /api/config value → <select>.
 * Health wins because loadHealth() runs on its own 10s interval and can land
 * after a cadence change, whereas `values` is only refreshed on save/reload.
 */
function updateScanWordHint(health, values) {
  const h = health || lastHealth || {};
  const toggle = $('scanPeriodicEnabled');
  const positive = (n) => (Number.isFinite(Number(n)) && Number(n) > 0 ? Number(n) : null);
  // Server-resolved switch wins over the DOM: a failed /api/config load left
  // the checkbox rendered from the HTML default (`checked`) even though the
  // saved config had scanning off, and this hint then disagreed with the
  // dropdown right next to it.
  // While the user has unsaved edits (scanDirty) the form is authoritative:
  // the periodic health refresh must neither flip the switch back nor word
  // the hint differently from the dropdowns.
  const on = scanDirty && toggle
    ? toggle.checked
    : typeof h.scanPeriodicEnabled === 'boolean'
      ? h.scanPeriodicEnabled
      : toggle
        ? toggle.checked
        : true;
  if (toggle && !scanDirty && typeof h.scanPeriodicEnabled === 'boolean') toggle.checked = on;
  const readMins = Number($('scanIntervalSelect')?.value);
  const readFull = Number($('scanFullIntervalSelect')?.value);
  const mins = scanDirty
    ? positive(readMins) ?? positive(values?.intervalMinutes)
    : positive(h.scanIntervalMinutes) ??
      positive(values?.intervalMinutes) ??
      positive(readMins);
  const full = scanDirty
    ? positive(readFull) ?? positive(values?.fullIntervalMinutes)
    : positive(h.scanFullIntervalMinutes) ??
      positive(values?.fullIntervalMinutes) ??
      positive(readFull);
  const hint = $('scanIntervalHint');
  if (hint) {
    if (!on) hint.textContent = 'Background scanning is off.';
    else if (mins == null || full == null) hint.textContent = 'Background light scans.';
    else hint.textContent = `Light scans every ${mins} min, full rescan every ${Math.round(full / 60)} h.`;
  }
  const last = $('scanLastLabel');
  if (last) last.textContent = describeScanAge(h.lastScanAt);
  const next = $('scanNextLabel');
  if (next) next.textContent = on ? 'Auto' : 'Paused';
  // Disable the schedule controls when background scanning is off.
  for (const id of ['scanIntervalSelect', 'scanFullIntervalSelect']) {
    const el = $(id);
    if (el) el.disabled = !on;
  }
}

let configLoaded = false;
let configRetryTimer = 0;
let configRetryCount = 0;

async function loadConfigUi() {
  if (configRetryTimer) { clearTimeout(configRetryTimer); configRetryTimer = 0; }
  try {
    // Health first: it calls updateScanWordHint(), which must not run after
    // applyScanForm() and overwrite the freshly-applied saved cadence.
    await loadHealth();
    const cr = await fetch('/api/config', typeof AbortSignal.timeout === 'function' ? { signal: AbortSignal.timeout(10000) } : {});
    const c = await cr.json();
    if (!cr.ok || c.error) throw new Error(apiErrorMessage(c, cr.status));
    configLoaded = true;
    configRetryCount = 0;
    if ($('prefsStatus') && /retrying/i.test($('prefsStatus').textContent || '')) $('prefsStatus').textContent = '';
    if ($('savePrefs')) $('savePrefs').disabled = false;
    const pathEl = $('configPath');
    pathEl.textContent = c.configPath || '\u2014';
    pathEl.title = c.configPath || '';
    $('currencyLabel').textContent = c.pricing?.currency || 'USD';
    $('preferRouterCost').checked = c.pricing?.preferRouterCost !== false;
    fillTimezoneSelect(c.timezone || 'local');
    applyScanForm(c.scan, lastHealth);
    applyRateLimitForm(c.rateLimit);
    try {
      $('browserTzLabel').textContent = Intl.DateTimeFormat().resolvedOptions().timeZone || 'local';
    } catch {
      $('browserTzLabel').textContent = 'local';
    }
    if (c.backup?.hasGithubToken) {
      $('gistToken').placeholder = 'Token saved / env set \u2014 leave blank to reuse';
    }
    if ($('gistAutoDaily')) {
      $('gistAutoDaily').checked = c.backup?.autoDaily !== false;
    }
    showGistLink(c.backup?.gistUrl, c.backup?.lastBackupAt);
  } catch {
    configLoaded = false;
    if ($('savePrefs')) $('savePrefs').disabled = true;
    $('configPath').textContent = '(unavailable)';
    // Server may still be booting: retry with backoff (3s .. 15s) until it answers.
    configRetryCount += 1;
    const delay = Math.min(15000, 3000 * configRetryCount);
    if ($('prefsStatus')) $('prefsStatus').textContent = "Couldn't load settings. Retrying\u2026";
    configRetryTimer = setTimeout(() => { configRetryTimer = 0; void loadConfigUi(); }, delay);
  }
}

async function downloadBackup(scope) {
  const q = scope === 'settings' ? '?scope=settings' : '?scope=full';
  const statusId = scope === 'settings' ? null : null;
  try {
    if (scope === 'full') {
      // Full export can take a moment with 100k+ events
      const btn = $('backupDownloadFull');
      if (btn) {
        btn.disabled = true;
        btn.textContent = 'Exporting\u2026';
      }
    }
    const res = await fetch('/api/backup' + q, typeof AbortSignal.timeout === 'function' ? { signal: AbortSignal.timeout(300000) } : {});
    if (!res.ok) {
      let msg = 'HTTP ' + res.status;
      try { const j = await res.json(); if (j && j.error) msg = j.error.message || String(j.error); } catch { /* non-JSON */ }
      throw new Error(msg);
    }
    // Stream straight into a Blob: no parse/stringify round trip of a huge payload.
    const blob = await res.blob();
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    const day = new Date().toISOString().slice(0, 10);
    const tag = scope === 'settings' ? 'settings' : 'full';
    a.href = url;
    // Unified filename family for all backup features
    a.download = `tokenlab-${tag}-${day}.json`;
    document.body.appendChild(a);
    a.click();
    a.remove();
    // Revoking immediately can abort large downloads in some browsers.
    setTimeout(() => URL.revokeObjectURL(url), 30000);
    const st = $('backupRestoreStatus');
    if (st) {
      st.textContent = `Exported \u00B7 scope ${tag} \u00B7 ${(blob.size / 1048576).toFixed(1)} MB`;
      setTimeout(() => { st.textContent = ''; }, 3200);
    }
    if (scope === 'full') {
      const btn = $('backupDownloadFull');
      if (btn) {
        btn.disabled = false;
        btn.textContent = 'Full';
      }
    }
  } catch (e) {
    const st = $('backupRestoreStatus');
    const msg = e && (e.name === 'TimeoutError' || e.name === 'AbortError')
      ? 'Export timed out' : (e instanceof Error ? e.message : 'Download failed');
    if (st) st.textContent = msg; else alert(msg);
    const btn = $('backupDownloadFull');
    if (btn) {
      btn.disabled = false;
      btn.textContent = 'Full';
    }
  }
}

$('backupDownloadFull').onclick = () => downloadBackup('full');
$('backupDownloadSettings').onclick = () => downloadBackup('settings');

let restoreBusy = false;
$('backupRestoreBtn').onclick = () => $('backupRestoreFile').click();
$('backupRestoreFile').onchange = async () => {
  const file = $('backupRestoreFile').files && $('backupRestoreFile').files[0];
  $('backupRestoreFile').value = '';
  if (!file) return;
  const st = $('backupRestoreStatus');
  if (restoreBusy) { st.textContent = 'An import is already running'; return; }
  if (!window.confirm(`Restore from "${file.name}"?\n\nThis overwrites your current custom rates, settings, events and mirrors with the contents of this file.`)) {
    st.textContent = 'Import cancelled';
    return;
  }
  restoreBusy = true;
  $('backupRestoreBtn').disabled = true;
  if ($('savePrefs')) $('savePrefs').disabled = true;
  st.textContent = 'Importing\u2026';
  try {
    const text = await file.text();
    const backup = JSON.parse(text);
    if (!backup || typeof backup !== 'object' || Array.isArray(backup)) {
      throw new Error('Not a TokenLab backup file');
    }
    const res = await postJson('/api/backup/restore', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ backup }),
    }, 300000);
    if (res.error) throw new Error(res.error.message || 'Import failed');
    const parts = [
      `${res.customRateCount || 0} rates`,
      res.eventsRestored ? `${res.eventsRestored} events` : null,
      res.openrouterRestored ? 'OpenRouter cache' : null,
      res.mirrorsRestored ? `${res.mirrorsRestored} mirrors` : null,
    ].filter(Boolean);
    st.textContent = 'Imported \u00B7 ' + parts.join(' \u00B7 ');
    await loadConfigUi();
    setTimeout(() => { st.textContent = ''; }, 4000);
  } catch (e) {
    st.textContent = e instanceof Error ? e.message : 'Import failed';
  } finally {
    restoreBusy = false;
    $('backupRestoreBtn').disabled = false;
    if ($('savePrefs')) $('savePrefs').disabled = !configLoaded;
  }
};

$('backupGistBtn').onclick = async () => {
  const btn = $('backupGistBtn');
  const st = $('backupGistStatus');
  btn.disabled = true;
  st.textContent = 'Uploading tokenlab.json\u2026';
  try {
    const token = ($('gistToken').value || '').trim();
    const res = await postJson('/api/backup/gist', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        token: token || undefined,
        saveToken: $('gistSaveToken').checked,
        public: false,
        scope: 'period-stats',
      }),
    }, 120000);
    if (res.error) throw new Error(res.error.message || 'Gist backup failed');
    const g = res.gist || {};
    const models = res.modelCount || 0;
    const agents = res.agentCount || 0;
    const n = res.eventCount || 0;
    const hosts = Array.isArray(res.machines) && res.machines.length
      ? res.machines.join('+')
      : (res.machineId || '');
    st.textContent =
      (g.updated ? 'Updated' : 'Created') +
      ' \u00B7 same backup file' +
      (hosts ? ' \u00B7 ' + hosts : '') +
      ' \u00B7 ' +
      models +
      ' models \u00B7 ' +
      agents +
      ' agents \u00B7 ' +
      n +
      ' src';
    showGistLink(g.htmlUrl, res.exportedAt);
    if ($('gistSaveToken').checked) $('gistToken').value = '';
    setTimeout(() => { st.textContent = ''; }, 4000);
  } catch (e) {
    st.textContent = e instanceof Error ? e.message : 'Failed';
  } finally {
    btn.disabled = false;
  }
};

async function saveAutoDailyPref() {
  const on = $('gistAutoDaily') ? $('gistAutoDaily').checked : true;
  await postJson('/api/config', {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ backup: { autoDaily: on } }),
  }, 10000);
}
if ($('gistAutoDaily')) {
  $('gistAutoDaily').onchange = () => {
    void saveAutoDailyPref().catch(() => {
      // Revert so the toggle reflects what the server has.
      if ($('gistAutoDaily')) $('gistAutoDaily').checked = !$('gistAutoDaily').checked;
    });
  };
}

/**
 * Read the rate-limit form.
 *
 * Empty text fields are sent as empty strings rather than omitted, because
 * the server treats "" as "clear this override" and falls back to the
 * LiteLLM default — that is how a user removes an override. Numeric fields
 * are sent only when they parse, so a half-typed value cannot save NaN.
 */
function readRateLimitForm() {
  const num = (id) => {
    const raw = $(id)?.value;
    if (raw == null || String(raw).trim() === '') return undefined;
    const n = Number(raw);
    return Number.isFinite(n) ? n : undefined;
  };
  const flag = {};
  const span = num('rateFlagSpanHours');
  const active = num('rateFlagActiveHours');
  const gapShare = num('rateFlagGapShare');
  // null = emptied field, so the server can clear the override.
  const raw = (id) => $(id) != null && String($(id).value).trim() === '';
  if (span !== undefined) flag.spanHours = span;
  else if (raw('rateFlagSpanHours')) flag.spanHours = null;
  if (active !== undefined) flag.activeHours = active;
  else if (raw('rateFlagActiveHours')) flag.activeHours = null;
  if (gapShare !== undefined) flag.automatedGapShare = gapShare;
  else if (raw('rateFlagGapShare')) flag.automatedGapShare = null;
  return {
    windows: $('rateLimitWindows')?.value?.trim() ?? '',
    models: $('rateLimitModels')?.value?.trim() ?? '',
    ...(Object.keys(flag).length ? { flag } : {}),
  };
}

/** Populate the rate-limit form from a saved config block. */
function applyRateLimitForm(rl) {
  if ($('rateLimitWindows')) $('rateLimitWindows').value = rl?.windows ?? '';
  if ($('rateLimitModels')) $('rateLimitModels').value = rl?.models ?? '';
  const f = rl?.flag || {};
  if ($('rateFlagSpanHours')) $('rateFlagSpanHours').value = f.spanHours ?? '';
  if ($('rateFlagActiveHours')) $('rateFlagActiveHours').value = f.activeHours ?? '';
  if ($('rateFlagGapShare')) $('rateFlagGapShare').value = f.automatedGapShare ?? '';
}

$('savePrefs').onclick = async () => {
  const btn = $('savePrefs');
  if (!configLoaded) {
    $('prefsStatus').textContent = 'Settings not loaded. Reload the page.';
    return;
  }
  btn.disabled = true;
  $('prefsStatus').textContent = 'Saving\u2026';
  try {
    const tz = $('timezoneSelect').value || 'local';
    const r = await fetch('/api/config', {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        timezone: tz,
        pricing: { preferRouterCost: $('preferRouterCost').checked },
        backup: { autoDaily: $('gistAutoDaily') ? $('gistAutoDaily').checked : true },
        scan: readScanForm(),
        rateLimit: readRateLimitForm(),
      }),
    }).then(async (x) => {
      const j = await x.json().catch(() => ({}));
      if (!x.ok || j.error) throw new Error(apiErrorMessage(j, x.status));
      return j;
    });
    $('prefsStatus').textContent = 'Saved';
    if (r.rateLimit) applyRateLimitForm(r.rateLimit);
    if (r.todayStartsAt) {
      $('todayStartsLabel').textContent = formatTodayStart(r.todayStartsAt, r.timezone || tz);
    }
    // Server clamps the values — mirror back what it actually stored. The
    // PUT response carries the full resolved scan block plus the top-level
    // scan* fields, so derive the health shape from it rather than spreading
    // a stale `lastHealth` (which would shadow the just-saved full interval).
    if (r.scan) {
      applyScanForm(r.scan, {
        scanIntervalMinutes: r.scanIntervalMinutes ?? r.scan.intervalMinutes,
        scanFullIntervalMinutes: r.scanFullIntervalMinutes ?? r.scan.fullIntervalMinutes,
        scanPeriodicEnabled: r.scanPeriodicEnabled ?? r.scan.periodicEnabled,
      });
    }
    // Re-read health so lastHealth stops reporting the pre-save cadence.
    void loadHealth();
    setTimeout(() => { $('prefsStatus').textContent = ''; }, 2200);
  } catch (e) {
    // Keep the user's edits: reloading the form here would discard them and
    // hide the reason. The status line carries the server's message.
    $('prefsStatus').textContent = "Couldn't save settings" + (e && e.message ? ': ' + e.message : '') + '. Your edits are kept.';
  } finally {
    btn.disabled = false;
  }
};

['scanPeriodicEnabled', 'scanIntervalSelect', 'scanFullIntervalSelect'].forEach((id) => {
  const el = $(id);
  if (el) {
    el.onchange = () => {
      scanDirty = true;
      // The user just picked this, so the DOM is authoritative here. Drop the
      // stale health/config cadence instead of passing it along: health-first
      // precedence would otherwise relabel the control back to the old value
      // until the next /api/health poll caught up with the unsaved edit.
      lastScanValues = {
        intervalMinutes: Number($('scanIntervalSelect')?.value),
        fullIntervalMinutes: Number($('scanFullIntervalSelect')?.value),
      };
      const toggle = $('scanPeriodicEnabled');
      updateScanWordHint(
        {
          // Keep last-scan age, but let the pending edit drive the cadence.
          lastScanAt: lastHealth?.lastScanAt,
          scanPeriodicEnabled: toggle ? toggle.checked : undefined,
        },
        lastScanValues,
      );
    };
  }
});

$('rescanBtn').onclick = async () => {
  $('rescanBtn').disabled = true;
  $('rescanStatus').textContent = 'Starting\u2026';
  try {
    const r = await postJson('/api/scan?async=1', { method: 'POST' }, 15000);
    $('rescanStatus').textContent = r.accepted ? 'Scanning\u2026' : 'Done';
    let n = 0;
    const tick = async () => {
      n += 1;
      const sc = await loadHealth();
      if (sc === null) {
        $('rescanStatus').textContent = 'Server unreachable';
        setTimeout(() => { $('rescanStatus').textContent = ''; }, 2200);
        $('rescanBtn').disabled = false;
        return;
      }
      const scanning = sc === true;
      if (scanning && n < 40) {
        setTimeout(tick, 800);
      } else {
        $('rescanStatus').textContent = scanning ? 'Still running\u2026' : 'Up to date';
        setTimeout(() => { $('rescanStatus').textContent = ''; }, 2200);
        $('rescanBtn').disabled = false;
      }
    };
    setTimeout(tick, 500);
  } catch {
    $('rescanStatus').textContent = 'Failed';
    $('rescanBtn').disabled = false;
  }
};

if ($("savePrefs")) $("savePrefs").disabled = true;
loadConfigUi();
setInterval(loadHealth, 10000);
// Keep the "last background scan" relative label honest without a full reload.
setInterval(() => updateScanWordHint(lastHealth, lastScanValues), 30000);

document.querySelectorAll('a.nav-link, a.settings-btn, a.brand-logo-wrap').forEach((a) => {
  a.addEventListener('pointerenter', () => {
    const href = a.getAttribute('href');
    if (!href || href.startsWith('#')) return;
    const link = document.createElement('link');
    link.rel = 'prefetch';
    link.as = 'document';
    link.href = href;
    document.head.appendChild(link);
  }, { once: true, passive: true });
});
