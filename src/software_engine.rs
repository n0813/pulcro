//! Real read-only software inventory and winget update detection engine.
//!
//! Production enumerates classic desktop software from the Windows `Uninstall`
//! registry keys (HKCU, HKLM 64-bit and HKLM WOW6432Node) in read-only mode and
//! asks winget for available upgrades (query only). It never installs, updates,
//! repairs or uninstalls software. The only side effects are writing a CSV
//! report under `%LOCALAPPDATA%\Pulcro\software-reports` and opening the
//! Windows «Aplicaciones instaladas» settings page through `ShellExecuteW`.
//!
//! Tests use `FakeUninstallOps`/`FakeUpdateOps`, pure parsing/normalization/
//! correlation helpers, an isolated HKCU test subtree and temporary directories;
//! they never call winget, `ShellExecuteW`, HKLM or production report dirs.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegEnumKeyExW,
    RegOpenKeyExW, RegQueryValueExW, REG_DWORD, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
};
use windows::core::{PCWSTR, PWSTR};

use crate::model::{InstalledApp, SoftwareScope, SoftwareSource, SoftwareUpdate};

const MONTHS: [&str; 12] = [
    "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic",
];

const UNINSTALL_SUFFIX: &str = "Microsoft\\Windows\\CurrentVersion\\Uninstall";
const UNINSTALL_SUFFIX_32: &str = "WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall";
const WINGET_TIMEOUT: Duration = Duration::from_secs(120);
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// ---------------------------------------------------------------------------
// Roots and raw backend types
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct SoftwareRoots {
    /// `Software` in production; `Software\CCleanerMockTests\<id>` in tests.
    pub software: String,
    /// `%LOCALAPPDATA%\Pulcro\software-reports` in production; temporary
    /// directory in tests. Empty when `%LOCALAPPDATA%` could not be resolved.
    pub report_dir: PathBuf,
}

impl SoftwareRoots {
    pub fn production() -> Self {
        let report_dir = match std::env::var_os("LOCALAPPDATA") {
            Some(v) if !v.is_empty() => PathBuf::from(v)
                .join("Pulcro")
                .join("software-reports"),
            _ => PathBuf::new(),
        };
        Self {
            software: "Software".to_string(),
            report_dir,
        }
    }

    #[cfg(test)]
    pub fn new(software: impl Into<String>, report_dir: impl Into<PathBuf>) -> Self {
        Self {
            software: software.into(),
            report_dir: report_dir.into(),
        }
    }
}

/// Raw Uninstall entry as returned by a backend, before normalization.
#[derive(Clone, Debug, Default)]
pub struct RawApp {
    pub key_id: String,
    pub name: Option<String>,
    pub version: Option<String>,
    pub publisher: Option<String>,
    pub install_date: Option<String>,
    pub estimated_size_kb: Option<u32>,
    pub install_location: Option<String>,
    pub system_component: Option<u32>,
    pub parent_key_name: Option<String>,
    pub scope: SoftwareScope,
    pub source: SoftwareSource,
}

impl Default for SoftwareScope {
    fn default() -> Self {
        Self::User
    }
}

impl Default for SoftwareSource {
    fn default() -> Self {
        Self::User
    }
}

/// Raw winget upgrade row before normalization/correlation.
#[derive(Clone, Debug, Default)]
pub struct RawWingetUpdate {
    pub name: String,
    pub id: String,
    pub installed_version: Option<String>,
    pub available_version: Option<String>,
    pub source: Option<String>,
}

pub trait UninstallOps: Send + Sync {
    /// Enumerates classic installed software (read-only).
    fn list_installed(&self) -> Result<Vec<RawApp>, String>;
}

pub trait UpdateOps: Send + Sync {
    /// Queries winget for available upgrades only; never installs or updates.
    fn search_updates(&self) -> Result<Vec<RawWingetUpdate>, String>;
}

/// Production registry backend (read-only).
pub struct Win32UninstallOps;

/// Production winget backend (query only).
pub struct Win32WingetOps;

impl UninstallOps for Win32UninstallOps {
    fn list_installed(&self) -> Result<Vec<RawApp>, String> {
        scan_registry(&SoftwareRoots::production())
    }
}

impl UpdateOps for Win32WingetOps {
    fn search_updates(&self) -> Result<Vec<RawWingetUpdate>, String> {
        run_winget()
    }
}

// ---------------------------------------------------------------------------
// Normalization, correlation and sorting
// ---------------------------------------------------------------------------

fn clean_opt(value: Option<String>) -> Option<String> {
    value
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn source_key(source: SoftwareSource) -> &'static str {
    match source {
        SoftwareSource::Registry64 => "reg64",
        SoftwareSource::Registry32 => "reg32",
        SoftwareSource::User => "user",
    }
}

/// Formats an `InstallDate` registry value (`YYYYMMDD`) as `dd mmm aaaa`.
pub fn format_install_date(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.len() != 8 || !raw.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let year: i32 = raw[0..4].parse().ok()?;
    let month: u32 = raw[4..6].parse().ok()?;
    let day: u32 = raw[6..8].parse().ok()?;
    if !(1900..=2200).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let month_name = MONTHS[(month - 1) as usize];
    Some(format!("{day:02} {month_name} {year:04}"))
}

fn normalize_apps(raw: Vec<RawApp>) -> Vec<InstalledApp> {
    let mut out = Vec::new();
    for r in raw {
        let Some(name) = clean_opt(r.name) else {
            continue;
        };
        if r.system_component == Some(1) {
            continue;
        }
        if clean_opt(r.parent_key_name).is_some() {
            continue;
        }
        let key_id = r.key_id.trim().to_string();
        if key_id.is_empty() {
            continue;
        }
        let id = format!("{}:{}", source_key(r.source), key_id);
        let install_date = r
            .install_date
            .as_deref()
            .and_then(format_install_date);
        out.push(InstalledApp {
            id,
            name,
            version: clean_opt(r.version),
            publisher: clean_opt(r.publisher),
            install_date,
            size_bytes: r
                .estimated_size_kb
                .filter(|kb| *kb > 0)
                .map(|kb| kb as u64 * 1024),
            install_location: clean_opt(r.install_location),
            scope: r.scope,
            source: r.source,
            update_available: false,
        });
    }
    sort_apps(&mut out);
    out
}

fn sort_apps(apps: &mut [InstalledApp]) {
    apps.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
}

fn normalize_updates(raw: Vec<RawWingetUpdate>) -> Vec<SoftwareUpdate> {
    let mut out = Vec::new();
    for r in raw {
        let name = r.name.trim().to_string();
        let id = r.id.trim().to_string();
        if name.is_empty() || id.is_empty() {
            continue;
        }
        out.push(SoftwareUpdate {
            id,
            name,
            installed_version: clean_opt(r.installed_version),
            available_version: clean_opt(r.available_version),
            source: clean_opt(r.source),
            matched_app: None,
        });
    }
    out.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    out
}

fn normalize_name(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Clears previous matches, correlates winget updates with inventory apps by
/// normalized name (preferring matching installed version on ties) and re-sorts
/// apps by name. Unmatched updates keep `matched_app = None`.
pub fn match_updates(apps: &mut [InstalledApp], updates: &mut [SoftwareUpdate]) {
    for app in apps.iter_mut() {
        app.update_available = false;
    }
    for update in updates.iter_mut() {
        update.matched_app = None;
    }
    for update in updates.iter_mut() {
        let update_name = normalize_name(&update.name);
        if update_name.is_empty() {
            continue;
        }
        let mut fallback: Option<usize> = None;
        let mut exact_version: Option<usize> = None;
        for (index, app) in apps.iter().enumerate() {
            if normalize_name(&app.name) != update_name {
                continue;
            }
            if fallback.is_none() {
                fallback = Some(index);
            }
            if let (Some(installed), Some(app_version)) =
                (update.installed_version.as_deref(), app.version.as_deref())
            {
                if installed.trim() == app_version.trim() {
                    exact_version = Some(index);
                    break;
                }
            }
        }
        if let Some(index) = exact_version.or(fallback) {
            apps[index].update_available = true;
            update.matched_app = Some(apps[index].id.clone());
        }
    }
    sort_apps(apps);
}

/// Production registry scan + normalization.
pub fn scan_win32_installed() -> Result<Vec<InstalledApp>, String> {
    list_installed(&Win32UninstallOps)
}

/// Production winget search + normalization.
pub fn search_winget_updates() -> Result<Vec<SoftwareUpdate>, String> {
    search_updates(&Win32WingetOps)
}

pub fn list_installed(ops: &dyn UninstallOps) -> Result<Vec<InstalledApp>, String> {
    Ok(normalize_apps(ops.list_installed()?))
}

pub fn search_updates(ops: &dyn UpdateOps) -> Result<Vec<SoftwareUpdate>, String> {
    Ok(normalize_updates(ops.search_updates()?))
}

// ---------------------------------------------------------------------------
// Winget query + parser
// ---------------------------------------------------------------------------

/// Exact read-only winget query arguments. Never includes install/upgrade --id,
/// `--all`, `uninstall` or any mutating flag.
pub fn winget_arguments() -> [&'static str; 4] {
    [
        "upgrade",
        "--include-unknown",
        "--disable-interactivity",
        "--accept-source-agreements",
    ]
}

fn strip_terminal_sequences(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if let Some(&next) = chars.peek() {
                if next == '[' {
                    chars.next();
                    while let Some(n) = chars.next() {
                        if ('@'..='~').contains(&n) {
                            break;
                        }
                    }
                } else if next == ']' {
                    chars.next();
                    while let Some(n) = chars.next() {
                        if n == '\u{7}' {
                            break;
                        }
                        if n == '\u{1b}' {
                            if chars.peek() == Some(&'\\') {
                                chars.next();
                            }
                            break;
                        }
                    }
                }
            }
            continue;
        }
        if c == '\u{8}' {
            out.pop();
            continue;
        }
        if c == '\r' {
            continue;
        }
        out.push(c);
    }
    out
}

fn is_winget_no_updates_message(output: &str) -> bool {
    let lower = output.to_lowercase();
    [
        "no installed package found matching input criteria",
        "no available upgrade found",
        "no applicable update found",
        "no updates available",
        "no se encontró ningún paquete instalado",
        "no hay actualizaciones disponibles",
        "no se encontraron actualizaciones",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn is_winget_summary_line(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.chars().all(|c| c == '-') {
        return true;
    }
    let lower = trimmed.to_lowercase();
    if lower.contains("upgrades available")
        || lower.contains("upgrade available")
        || lower.contains("actualizaciones disponibles")
        || lower.contains("actualización disponible")
    {
        return true;
    }
    trimmed.chars().next().is_some_and(|c| c.is_ascii_digit())
        && (lower.contains("available")
            || lower.contains("disponible")
            || lower.contains("actualiz"))
}

fn header_columns(header: &str) -> Option<Vec<usize>> {
    let mut cols = Vec::new();
    let mut in_token = false;
    for (idx, c) in header.chars().enumerate() {
        if c.is_whitespace() {
            in_token = false;
        } else if !in_token {
            cols.push(idx);
            in_token = true;
        }
    }
    (cols.len() == 5).then_some(cols)
}

/// Parses the real `winget upgrade` table. Columns are derived from the header
/// tokens of the header line that precedes the dashed separator, so localized
/// header labels work as long as there are five columns. Progress/ANSI/summary
/// lines are ignored. A missing/unrecognized table returns an error unless the
/// output is the known "no upgrades" message.
pub fn parse_winget_upgrade_output(output: &str) -> Result<Vec<RawWingetUpdate>, String> {
    let cleaned = strip_terminal_sequences(output);
    let lines: Vec<&str> = cleaned.lines().collect();

    let mut table: Option<(usize, Vec<usize>)> = None;
    for i in 0..lines.len().saturating_sub(1) {
        let sep = lines[i + 1].trim();
        if sep.len() >= 10 && sep.chars().all(|c| c == '-') {
            if let Some(cols) = header_columns(lines[i]) {
                table = Some((i, cols));
                break;
            }
        }
    }

    let Some((header_idx, cols)) = table else {
        if is_winget_no_updates_message(&cleaned) {
            return Ok(Vec::new());
        }
        return Err("No se pudo interpretar la salida de winget: no se encontró la tabla de actualizaciones".to_string());
    };

    let mut rows = Vec::new();
    let mut saw_summary = false;
    for line in lines.iter().skip(header_idx + 2) {
        if line.trim().is_empty() || line.trim().chars().all(|c| c == '-') {
            continue;
        }
        if is_winget_summary_line(line) {
            saw_summary = true;
            continue;
        }
        let chars: Vec<char> = line.chars().collect();
        if chars.len() <= cols[1] {
            return Err(format!(
                "Fila de winget no reconocida: {}",
                line.trim()
            ));
        }
        let slice = |from: usize, to: usize| -> String {
            let end = to.min(chars.len());
            if from >= end {
                String::new()
            } else {
                chars[from..end].iter().collect::<String>().trim().to_string()
            }
        };
        let name = slice(0, cols[1]);
        let id = slice(cols[1], cols[2]);
        if name.is_empty() || id.is_empty() {
            if is_winget_no_updates_message(line) {
                saw_summary = true;
                continue;
            }
            return Err(format!(
                "Fila de winget no reconocida: {}",
                line.trim()
            ));
        }
        let installed = slice(cols[2], cols[3]);
        let available = slice(cols[3], cols[4]);
        let source = slice(cols[4], chars.len());
        rows.push(RawWingetUpdate {
            name,
            id,
            installed_version: (!installed.is_empty()).then_some(installed),
            available_version: (!available.is_empty()).then_some(available),
            source: (!source.is_empty()).then_some(source),
        });
    }

    if rows.is_empty() {
        if saw_summary || is_winget_no_updates_message(&cleaned) {
            return Ok(Vec::new());
        }
        return Err("winget no devolvió filas de actualizaciones reconocibles".to_string());
    }
    Ok(rows)
}

fn find_winget() -> Option<PathBuf> {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let alias = PathBuf::from(local)
            .join("Microsoft")
            .join("WindowsApps")
            .join("winget.exe");
        if alias.is_file() {
            return Some(alias);
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join("winget.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn short_output(text: &str) -> String {
    let trimmed = text.trim();
    let snippet: String = trimmed.chars().take(300).collect();
    if trimmed.chars().count() > 300 {
        format!("{snippet}…")
    } else {
        snippet
    }
}

fn run_winget() -> Result<Vec<RawWingetUpdate>, String> {
    let Some(exe) = find_winget() else {
        return Err("winget no está instalado o no se encontró winget.exe".to_string());
    };
    let mut command = Command::new(exe);
    command
        .args(winget_arguments())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("No se pudo ejecutar winget: {e}"))?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let stdout_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut pipe) = stdout_pipe {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });
    let stderr_thread = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut pipe) = stderr_pipe {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    });

    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if started.elapsed() >= WINGET_TIMEOUT {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "winget tardó más de {} segundos y se canceló la consulta",
                        WINGET_TIMEOUT.as_secs()
                    ));
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(e) => {
                let _ = child.kill();
                return Err(format!("No se pudo esperar a winget: {e}"));
            }
        }
    };

    let stdout = stdout_thread.join().unwrap_or_default();
    let stderr = stderr_thread.join().unwrap_or_default();
    let stdout = String::from_utf8_lossy(&stdout);
    let stderr = String::from_utf8_lossy(&stderr);
    if !status.success() {
        let detail = if !stderr.trim().is_empty() {
            short_output(&stderr)
        } else {
            short_output(&stdout)
        };
        return Err(format!(
            "winget falló (código {}): {}",
            status.code().unwrap_or(-1),
            detail
        ));
    }
    parse_winget_upgrade_output(&stdout)
}

// ---------------------------------------------------------------------------
// CSV report export
// ---------------------------------------------------------------------------

fn csv_field(value: &str) -> String {
    if value.contains(',')
        || value.contains('"')
        || value.contains('\n')
        || value.contains('\r')
    {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn csv_row(fields: &[String]) -> String {
    fields
        .iter()
        .map(|f| csv_field(f))
        .collect::<Vec<_>>()
        .join(",")
}

fn scope_label(scope: SoftwareScope) -> &'static str {
    match scope {
        SoftwareScope::User => "Usuario",
        SoftwareScope::Machine => "Equipo",
    }
}

fn source_label(source: SoftwareSource) -> &'static str {
    match source {
        SoftwareSource::Registry64 => "Registro (64 bits)",
        SoftwareSource::Registry32 => "Registro (32 bits)",
        SoftwareSource::User => "Registro (usuario)",
    }
}

fn build_csv(apps: &[InstalledApp], updates: &[SoftwareUpdate]) -> String {
    let header = [
        "tipo",
        "nombre",
        "fabricante",
        "version",
        "fecha_instalacion",
        "tamano_bytes",
        "ubicacion",
        "ambito",
        "origen",
        "id_winget",
        "version_instalada",
        "version_disponible",
        "origen_actualizacion",
        "actualizacion_disponible",
    ];
    let mut lines = vec![header.join(",")];
    for app in apps {
        let matched = updates
            .iter()
            .find(|u| u.matched_app.as_deref() == Some(app.id.as_str()));
        let fields = vec![
            "aplicacion".to_string(),
            app.name.clone(),
            app.publisher.clone().unwrap_or_default(),
            app.version.clone().unwrap_or_default(),
            app.install_date.clone().unwrap_or_default(),
            app.size_bytes.map(|s| s.to_string()).unwrap_or_default(),
            app.install_location.clone().unwrap_or_default(),
            scope_label(app.scope).to_string(),
            source_label(app.source).to_string(),
            matched.map(|u| u.id.clone()).unwrap_or_default(),
            matched
                .and_then(|u| u.installed_version.clone())
                .unwrap_or_default(),
            matched
                .and_then(|u| u.available_version.clone())
                .unwrap_or_default(),
            matched
                .and_then(|u| u.source.clone())
                .unwrap_or_default(),
            if app.update_available { "si" } else { "no" }.to_string(),
        ];
        lines.push(csv_row(&fields));
    }
    for u in updates.iter().filter(|u| u.matched_app.is_none()) {
        let fields = vec![
            "actualizacion".to_string(),
            u.name.clone(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            String::new(),
            u.id.clone(),
            u.installed_version.clone().unwrap_or_default(),
            u.available_version.clone().unwrap_or_default(),
            u.source.clone().unwrap_or_default(),
            "si".to_string(),
        ];
        lines.push(csv_row(&fields));
    }
    lines.join("\r\n") + "\r\n"
}

fn export_csv_at(
    roots: &SoftwareRoots,
    apps: &[InstalledApp],
    updates: &[SoftwareUpdate],
    stamp: &str,
) -> Result<PathBuf, String> {
    if roots.report_dir.as_os_str().is_empty() {
        return Err("No se pudo resolver la carpeta de informes (%LOCALAPPDATA%)".to_string());
    }
    std::fs::create_dir_all(&roots.report_dir)
        .map_err(|e| format!("No se pudo crear la carpeta de informes: {e}"))?;
    let path = roots
        .report_dir
        .join(format!("software-{stamp}.csv"));
    let csv = build_csv(apps, updates);
    let mut bytes = Vec::with_capacity(csv.len() + 3);
    bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    bytes.extend_from_slice(csv.as_bytes());
    std::fs::write(&path, &bytes)
        .map_err(|e| format!("No se pudo escribir el informe CSV: {e}"))?;
    let len = std::fs::metadata(&path)
        .map_err(|e| format!("No se pudo verificar el informe CSV: {e}"))?
        .len();
    if len == 0 {
        return Err("El informe CSV se creó vacío".to_string());
    }
    Ok(path)
}

/// Writes the real CSV report to `roots.report_dir` using the current local
/// timestamp in the file name. Returns the created path.
pub fn export_csv(
    roots: &SoftwareRoots,
    apps: &[InstalledApp],
    updates: &[SoftwareUpdate],
) -> Result<PathBuf, String> {
    let stamp = current_local_stamp()?;
    export_csv_at(roots, apps, updates, &stamp)
}

// ---------------------------------------------------------------------------
// Local date/time helpers
// ---------------------------------------------------------------------------

fn local_time_parts() -> (i32, u32, u32, u32, u32, u32) {
    let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (
        st.wYear as i32,
        st.wMonth as u32,
        st.wDay as u32,
        st.wHour as u32,
        st.wMinute as u32,
        st.wSecond as u32,
    )
}

/// Current local date/time formatted as `dd mmm aaaa, HH:MM`.
pub fn local_datetime() -> String {
    let (y, m, d, hh, mm, _) = local_time_parts();
    let month = MONTHS[(m.saturating_sub(1) as usize).min(11)];
    format!("{d:02} {month} {y:04}, {hh:02}:{mm:02}")
}

fn current_local_stamp() -> Result<String, String> {
    let (y, m, d, hh, mm, ss) = local_time_parts();
    if y < 2000 {
        return Err("Hora local no disponible para nombrar el informe".to_string());
    }
    Ok(format!("{y:04}{m:02}{d:02}-{hh:02}{mm:02}{ss:02}"))
}

// ---------------------------------------------------------------------------
// Registry backend (read-only; test mode only reads isolated HKCU subtree)
// ---------------------------------------------------------------------------

struct RegKey(HKEY);

impl Drop for RegKey {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn win32_error(err: WIN32_ERROR) -> String {
    let io = std::io::Error::from_raw_os_error(err.0 as i32);
    format!("{io} (código {})", err.0)
}

fn open_key(hive: HKEY, path: &str) -> Result<RegKey, WIN32_ERROR> {
    let wide = wide_null(path);
    let mut raw = HKEY(std::ptr::null_mut());
    let err = unsafe { RegOpenKeyExW(hive, PCWSTR(wide.as_ptr()), None, KEY_READ, &mut raw) };
    if err.0 == ERROR_SUCCESS.0 {
        Ok(RegKey(raw))
    } else {
        Err(err)
    }
}

fn enum_subkeys(key: &RegKey) -> Result<Vec<String>, WIN32_ERROR> {
    let mut out = Vec::new();
    let mut index = 0u32;
    loop {
        let mut buf = vec![0u16; 512];
        let mut len = buf.len() as u32;
        let err = unsafe {
            RegEnumKeyExW(
                key.0,
                index,
                Some(PWSTR(buf.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
        };
        if err.0 == ERROR_NO_MORE_ITEMS.0 {
            break;
        }
        if err.0 != ERROR_SUCCESS.0 {
            return Err(err);
        }
        out.push(String::from_utf16_lossy(&buf[..len as usize]));
        index += 1;
    }
    Ok(out)
}

fn query_raw_value(
    key: &RegKey,
    name: &str,
) -> Result<(REG_VALUE_TYPE, Vec<u8>), WIN32_ERROR> {
    let wide = wide_null(name);
    let mut vtype = REG_VALUE_TYPE(0);
    let mut size = 0u32;
    let err = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR(wide.as_ptr()),
            None,
            Some(&mut vtype),
            None,
            Some(&mut size),
        )
    };
    if err.0 != ERROR_SUCCESS.0 {
        return Err(err);
    }
    if size == 0 {
        return Ok((vtype, Vec::new()));
    }
    let mut data = vec![0u8; size as usize];
    let mut got = size;
    let err = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR(wide.as_ptr()),
            None,
            Some(&mut vtype),
            Some(data.as_mut_ptr()),
            Some(&mut got),
        )
    };
    if err.0 != ERROR_SUCCESS.0 {
        return Err(err);
    }
    data.truncate(got as usize);
    Ok((vtype, data))
}

fn decode_utf16(data: &[u8]) -> Option<String> {
    if data.len() % 2 != 0 {
        return None;
    }
    let mut units: Vec<u16> = data
        .chunks_exact(2)
        .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
        .collect();
    while units.last().copied() == Some(0) {
        units.pop();
    }
    String::from_utf16(&units).ok()
}

fn read_string_value(key: &RegKey, name: &str) -> Option<String> {
    let (vtype, data) = query_raw_value(key, name).ok()?;
    if vtype != REG_SZ && vtype != REG_EXPAND_SZ {
        return None;
    }
    decode_utf16(&data)
}

fn read_dword_value(key: &RegKey, name: &str) -> Option<u32> {
    let (vtype, data) = query_raw_value(key, name).ok()?;
    if vtype != REG_DWORD || data.len() < 4 {
        return None;
    }
    Some(u32::from_le_bytes([data[0], data[1], data[2], data[3]]))
}

fn uninstall_roots(roots: &SoftwareRoots) -> Vec<(HKEY, String, SoftwareScope, SoftwareSource)> {
    let software = roots.software.trim_end_matches('\\');
    if software == "Software" {
        vec![
            (
                HKEY_CURRENT_USER,
                format!("Software\\{UNINSTALL_SUFFIX}"),
                SoftwareScope::User,
                SoftwareSource::User,
            ),
            (
                HKEY_LOCAL_MACHINE,
                format!("Software\\{UNINSTALL_SUFFIX}"),
                SoftwareScope::Machine,
                SoftwareSource::Registry64,
            ),
            (
                HKEY_LOCAL_MACHINE,
                format!("Software\\{UNINSTALL_SUFFIX_32}"),
                SoftwareScope::Machine,
                SoftwareSource::Registry32,
            ),
        ]
    } else {
        vec![
            (
                HKEY_CURRENT_USER,
                format!("{software}\\UninstallUser"),
                SoftwareScope::User,
                SoftwareSource::User,
            ),
            (
                HKEY_CURRENT_USER,
                format!("{software}\\Uninstall64"),
                SoftwareScope::Machine,
                SoftwareSource::Registry64,
            ),
            (
                HKEY_CURRENT_USER,
                format!("{software}\\Uninstall32"),
                SoftwareScope::Machine,
                SoftwareSource::Registry32,
            ),
        ]
    }
}

fn registry_is_missing(err: WIN32_ERROR) -> bool {
    err.0 == 2 || err.0 == 3
}

fn scan_registry(roots: &SoftwareRoots) -> Result<Vec<RawApp>, String> {
    let mut out = Vec::new();
    let mut errors = Vec::new();
    for (hive, path, scope, source) in uninstall_roots(roots) {
        let root = match open_key(hive, &path) {
            Ok(key) => key,
            Err(err) if registry_is_missing(err) => continue,
            Err(err) => {
                errors.push(format!("{path}: {}", win32_error(err)));
                continue;
            }
        };
        let subkeys = match enum_subkeys(&root) {
            Ok(keys) => keys,
            Err(err) => {
                errors.push(format!("{path}: {}", win32_error(err)));
                continue;
            }
        };
        for sub in subkeys {
            let sub_path = format!("{path}\\{sub}");
            let Ok(sub_key) = open_key(hive, &sub_path) else {
                continue;
            };
            out.push(RawApp {
                key_id: sub,
                name: read_string_value(&sub_key, "DisplayName"),
                version: read_string_value(&sub_key, "DisplayVersion"),
                publisher: read_string_value(&sub_key, "Publisher"),
                install_date: read_string_value(&sub_key, "InstallDate"),
                estimated_size_kb: read_dword_value(&sub_key, "EstimatedSize"),
                install_location: read_string_value(&sub_key, "InstallLocation"),
                system_component: read_dword_value(&sub_key, "SystemComponent"),
                parent_key_name: read_string_value(&sub_key, "ParentKeyName"),
                scope,
                source,
            });
        }
    }
    if out.is_empty() && !errors.is_empty() {
        return Err(errors.join(" · "));
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Shell action (open Windows' own Installed Apps; never modifies software)
// ---------------------------------------------------------------------------

/// Opens Windows Settings → Aplicaciones instaladas (`ms-settings:appsfeatures`).
pub fn open_installed_apps() -> Result<(), String> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let target = "ms-settings:appsfeatures";
    let file: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    let result = unsafe {
        ShellExecuteW(
            None,
            windows::core::w!("open"),
            PCWSTR(file.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    let code = result.0 as isize;
    if code > 32 {
        Ok(())
    } else {
        Err(format!(
            "Windows no pudo abrir «{target}» (código {code})"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    use windows::Win32::System::Registry::{
        RegCreateKeyExW, RegDeleteKeyW, RegDeleteTreeW, RegSetValueExW, KEY_ALL_ACCESS,
        REG_CREATE_KEY_DISPOSITION, REG_OPTION_NON_VOLATILE,
    };

    struct FakeUninstallOps(Result<Vec<RawApp>, String>);

    impl UninstallOps for FakeUninstallOps {
        fn list_installed(&self) -> Result<Vec<RawApp>, String> {
            self.0.clone()
        }
    }

    struct FakeUpdateOps(Result<Vec<RawWingetUpdate>, String>);

    impl UpdateOps for FakeUpdateOps {
        fn search_updates(&self) -> Result<Vec<RawWingetUpdate>, String> {
            self.0.clone()
        }
    }

    fn raw_app(key: &str, name: &str, source: SoftwareSource) -> RawApp {
        RawApp {
            key_id: key.into(),
            name: Some(name.into()),
            version: Some("1.0".into()),
            publisher: Some("Fabricante".into()),
            install_date: Some("20260105".into()),
            estimated_size_kb: Some(1024),
            install_location: Some("C:\\Program Files\\App".into()),
            system_component: None,
            parent_key_name: None,
            scope: if source == SoftwareSource::User {
                SoftwareScope::User
            } else {
                SoftwareScope::Machine
            },
            source,
        }
    }

    fn app(id: &str, name: &str, version: Option<&str>) -> InstalledApp {
        InstalledApp {
            id: id.into(),
            name: name.into(),
            version: version.map(str::to_string),
            publisher: Some("Fabricante".into()),
            install_date: Some("05 ene 2026".into()),
            size_bytes: Some(1024 * 1024),
            install_location: Some("C:\\Program Files\\App".into()),
            scope: SoftwareScope::Machine,
            source: SoftwareSource::Registry64,
            update_available: false,
        }
    }

    fn update(
        id: &str,
        name: &str,
        installed: Option<&str>,
        available: &str,
        source: Option<&str>,
    ) -> SoftwareUpdate {
        SoftwareUpdate {
            id: id.into(),
            name: name.into(),
            installed_version: installed.map(str::to_string),
            available_version: Some(available.into()),
            source: source.map(str::to_string),
            matched_app: None,
        }
    }

    fn winget_fixture(rows: &[(&str, &str, &str, &str, &str)], footer: &str) -> String {
        let mut out = format!(
            "{:<61}{:<33}{:<16}{:<16}{}\r\n",
            "Name", "Id", "Version", "Available", "Source"
        );
        out.push_str(&"-".repeat(133));
        out.push_str("\r\n");
        for (name, id, installed, available, source) in rows {
            out.push_str(&format!(
                "{:<61}{:<33}{:<16}{:<16}{}\r\n",
                name, id, installed, available, source
            ));
        }
        out.push_str(footer);
        out
    }

    fn temp_report_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "ccleaner_software_test_{}_{}_{}",
            std::process::id(),
            tag,
            nanos
        ))
    }

    #[test]
    fn formats_install_dates_from_registry() {
        assert_eq!(format_install_date("20260105"), Some("05 ene 2026".into()));
        assert_eq!(format_install_date("20261231"), Some("31 dic 2026".into()));
        assert_eq!(format_install_date(""), None);
        assert_eq!(format_install_date("202601"), None);
        assert_eq!(format_install_date("20261301"), None);
        assert_eq!(format_install_date("20260010"), None);
        assert_eq!(format_install_date("20260100"), None);
        assert_eq!(format_install_date("abcdefgh"), None);
    }

    #[test]
    fn filters_and_normalizes_inventory_entries() {
        let mut normal = raw_app("App", "  Aplicación, \"Útil\"  ", SoftwareSource::Registry64);
        normal.version = Some("  2.5.1  ".into());
        normal.install_location = Some("  ".into());
        let mut no_name = raw_app("NoName", "Sin nombre", SoftwareSource::User);
        no_name.name = Some("   ".into());
        let mut system = raw_app("System", "Componente de sistema", SoftwareSource::Registry64);
        system.system_component = Some(1);
        let mut child = raw_app("Child", "Entrada hija", SoftwareSource::Registry32);
        child.parent_key_name = Some("Padre".into());
        let mut zero = raw_app("Zero", "Sin tamaño", SoftwareSource::User);
        zero.estimated_size_kb = Some(0);
        zero.install_date = Some("fecha-mala".into());
        zero.system_component = Some(0);
        let mut empty_id = raw_app("  ", "Sin clave", SoftwareSource::Registry32);
        empty_id.key_id = "".into();

        let ops = FakeUninstallOps(Ok(vec![
            normal, no_name, system, child, zero, empty_id,
        ]));
        let apps = list_installed(&ops).unwrap();
        assert_eq!(apps.len(), 2);
        let a = apps.iter().find(|a| a.id == "reg64:App").unwrap();
        assert_eq!(a.name, "Aplicación, \"Útil\"");
        assert_eq!(a.version.as_deref(), Some("2.5.1"));
        assert_eq!(a.install_location, None);
        assert_eq!(a.install_date.as_deref(), Some("05 ene 2026"));
        assert_eq!(a.size_bytes, Some(1024 * 1024));
        assert_eq!(a.scope, SoftwareScope::Machine);
        assert_eq!(a.source, SoftwareSource::Registry64);
        let z = apps.iter().find(|a| a.id == "user:Zero").unwrap();
        assert_eq!(z.size_bytes, None);
        assert_eq!(z.install_date, None);
        assert_eq!(z.scope, SoftwareScope::User);
        // Sorted by name: "Aplicación..." before "Sin tamaño".
        assert_eq!(apps[0].id, "reg64:App");

        let err = FakeUninstallOps(Err("fallo de prueba".into()));
        assert_eq!(list_installed(&err).unwrap_err(), "fallo de prueba");
    }

    #[test]
    fn parses_winget_upgrade_table_and_no_update_outputs() {
        let fixture = winget_fixture(
            &[
                (
                    "7-Zip 26.05 (x64)",
                    "7zip.7zip",
                    "26.05",
                    "26.06",
                    "winget",
                ),
                (
                    "PowerToys (Preview) x64",
                    "XP89DCGQ3K6VLD",
                    "0.102.3101.0",
                    "0.103.3551.0",
                    "msstore",
                ),
                (
                    "App con espacios y nombre largo",
                    "Fabricante.App",
                    "1.2.3",
                    "2.0.0",
                    "winget",
                ),
            ],
            "3 upgrades available.\r\n",
        );
        let rows = parse_winget_upgrade_output(&fixture).unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].name, "7-Zip 26.05 (x64)");
        assert_eq!(rows[0].id, "7zip.7zip");
        assert_eq!(rows[0].installed_version.as_deref(), Some("26.05"));
        assert_eq!(rows[0].available_version.as_deref(), Some("26.06"));
        assert_eq!(rows[0].source.as_deref(), Some("winget"));
        assert_eq!(rows[1].id, "XP89DCGQ3K6VLD");
        assert_eq!(rows[1].source.as_deref(), Some("msstore"));
        assert_eq!(rows[2].name, "App con espacios y nombre largo");

        // ANSI sequences and localized headers still parse by column position.
        let localized = format!(
            "\u{1b}[?25l{:<61}{:<33}{:<16}{:<16}{}\r\n{}\r\n{:<61}{:<33}{:<16}{:<16}{}\r\n1 actualización disponible.\r\n\u{1b}[?25h",
            "Nombre",
            "Id",
            "Versión",
            "Disponible",
            "Origen",
            "-".repeat(133),
            "Git",
            "Git.Git",
            "2.56.0.3",
            "2.56.1.2",
            "winget"
        );
        let rows = parse_winget_upgrade_output(&localized).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "Git.Git");
        assert_eq!(rows[0].installed_version.as_deref(), Some("2.56.0.3"));
        assert_eq!(rows[0].source.as_deref(), Some("winget"));

        // Empty table + summary is a valid "no updates" answer.
        let empty = winget_fixture(&[], "0 upgrades available.\r\n");
        assert!(parse_winget_upgrade_output(&empty).unwrap().is_empty());

        // Known no-updates messages without a table are valid empty results.
        assert!(parse_winget_upgrade_output(
            "No installed package found matching input criteria.\r\n"
        )
        .unwrap()
        .is_empty());

        // Unrecognized output is an honest error, never "no updates".
        assert!(parse_winget_upgrade_output("").is_err());
        assert!(parse_winget_upgrade_output("texto que no es una tabla\r\n").is_err());
        assert!(parse_winget_upgrade_output(
            "Name  Id  Version  Available  Source\r\n----\r\nsin columnas válidas\r\n"
        )
        .is_err());

        let args = winget_arguments();
        assert_eq!(args[0], "upgrade");
        assert!(args.contains(&"--include-unknown"));
        assert!(args.contains(&"--disable-interactivity"));
        assert!(args.contains(&"--accept-source-agreements"));
        for forbidden in ["install", "uninstall", "--all", "--id", "--silent"] {
            assert!(!args.contains(&forbidden));
        }
    }

    #[test]
    fn normalizes_and_correlates_updates_by_normalized_name_and_version() {
        let raw = FakeUpdateOps(Ok(vec![
            RawWingetUpdate {
                name: "  7-Zip   26.05 (x64) ".into(),
                id: " 7zip.7zip ".into(),
                installed_version: Some(" 26.05 ".into()),
                available_version: Some(" 26.06 ".into()),
                source: Some(" winget ".into()),
            },
            RawWingetUpdate {
                name: "   ".into(),
                id: "empty".into(),
                ..Default::default()
            },
        ]));
        let updates = search_updates(&raw).unwrap();
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].name, "7-Zip   26.05 (x64)");
        assert_eq!(updates[0].id, "7zip.7zip");
        assert_eq!(updates[0].installed_version.as_deref(), Some("26.05"));
        assert_eq!(updates[0].available_version.as_deref(), Some("26.06"));
        assert_eq!(updates[0].source.as_deref(), Some("winget"));
        assert!(updates[0].matched_app.is_none());

        let err = FakeUpdateOps(Err("winget falló".into()));
        assert_eq!(search_updates(&err).unwrap_err(), "winget falló");

        let mut apps = vec![
            app("reg32:7zip-x86", "7-Zip 26.05 (x64)", Some("25.00")),
            app("reg64:7zip-x64", "7-Zip 26.05 (x64)", Some("26.05")),
            app("reg64:git", "Git", Some("2.56.0.3")),
            app("reg64:other", "Otro programa", Some("1.0")),
        ];
        let mut updates = vec![
            update(
                "7zip.7zip",
                "7-Zip 26.05 (x64)",
                Some("26.05"),
                "26.06",
                Some("winget"),
            ),
            update(
                "XP89DCGQ3K6VLD",
                "PowerToys (Preview) x64",
                Some("0.102.3101.0"),
                "0.103.3551.0",
                Some("msstore"),
            ),
            update(
                "Git.Git",
                "  git ",
                Some("2.56.0.3"),
                "2.56.1.2",
                Some("winget"),
            ),
        ];
        match_updates(&mut apps, &mut updates);
        let zip = apps.iter().find(|a| a.id == "reg64:7zip-x64").unwrap();
        let zip_x86 = apps.iter().find(|a| a.id == "reg32:7zip-x86").unwrap();
        let git = apps.iter().find(|a| a.id == "reg64:git").unwrap();
        let other = apps.iter().find(|a| a.id == "reg64:other").unwrap();
        assert!(zip.update_available);
        assert!(!zip_x86.update_available);
        assert!(git.update_available);
        assert!(!other.update_available);
        assert_eq!(updates[0].matched_app.as_deref(), Some("reg64:7zip-x64"));
        assert_eq!(updates[1].matched_app, None);
        assert_eq!(updates[2].matched_app.as_deref(), Some("reg64:git"));

        // Clearing updates resets previous marks.
        updates.clear();
        match_updates(&mut apps, &mut updates);
        assert!(apps.iter().all(|a| !a.update_available));
    }

    #[test]
    fn csv_export_writes_bom_escapes_fields_and_unmatched_updates() {
        let dir = temp_report_dir("csv");
        let roots = SoftwareRoots::new("Software", &dir);
        let mut apps = vec![
            app("reg64:7zip", "7-Zip, \"x64\"", Some("26.05")),
            app("user:bruno", "Bruno", Some("4.4.0")),
        ];
        apps[0].publisher = Some("Igor, Pavlov".into());
        apps[0].install_location = Some("C:\\Program Files\\7-Zip \"x64\"".into());
        apps[1].scope = SoftwareScope::User;
        apps[1].source = SoftwareSource::User;
        let mut updates = vec![
            update(
                "7zip.7zip",
                "7-Zip, \"x64\"",
                Some("26.05"),
                "26.06",
                Some("winget"),
            ),
            update(
                "XP89DCGQ3K6VLD",
                "PowerToys (Preview) x64",
                Some("0.102.3101.0"),
                "0.103.3551.0",
                Some("msstore"),
            ),
        ];
        match_updates(&mut apps, &mut updates);

        let path = export_csv_at(&roots, &apps, &updates, "20261226-143005").unwrap();
        assert_eq!(
            path.file_name().unwrap().to_string_lossy(),
            "software-20261226-143005.csv"
        );
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.starts_with(&[0xEF, 0xBB, 0xBF]));
        let text = String::from_utf8(bytes[3..].to_vec()).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 4, "header + 2 apps + 1 unmatched update");
        assert!(lines[0].starts_with("tipo,nombre,fabricante,version,fecha_instalacion,tamano_bytes,ubicacion,ambito,origen,id_winget,version_instalada,version_disponible,origen_actualizacion,actualizacion_disponible"));
        // Sorted by name: "7-Zip..." first, "Bruno" second.
        assert!(lines[1].starts_with("aplicacion,\"7-Zip, \"\"x64\"\"\""));
        assert!(lines[1].contains("\"Igor, Pavlov\""));
        assert!(lines[1].contains("7zip.7zip"));
        assert!(lines[1].contains("26.06"));
        assert!(lines[1].contains("Equipo"));
        assert!(lines[1].ends_with(",si"));
        assert!(lines[2].starts_with("aplicacion,Bruno"));
        assert!(lines[2].contains("Usuario"));
        assert!(lines[2].ends_with(",no"));
        assert!(lines[3].starts_with("actualizacion,PowerToys (Preview) x64"));
        assert!(lines[3].contains("msstore"));
        assert!(lines[3].ends_with(",si"));
        assert!(!text.contains("actualizacion,7-Zip"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn csv_export_reports_errors_and_production_root() {
        let empty = SoftwareRoots::new("Software", "");
        assert!(export_csv_at(&empty, &[], &[], "20261226-143005").is_err());

        let file = temp_report_dir("not_a_dir");
        std::fs::write(&file, b"x").unwrap();
        let roots = SoftwareRoots::new("Software", &file);
        let err = export_csv_at(&roots, &[], &[], "20261226-143005").unwrap_err();
        assert!(err.contains("carpeta de informes"));
        std::fs::remove_file(&file).unwrap();

        if let Some(base) = std::env::var_os("LOCALAPPDATA") {
            assert_eq!(
                SoftwareRoots::production().report_dir,
                PathBuf::from(base).join("Pulcro").join("software-reports")
            );
        }
    }

    // ---- isolated HKCU sandbox for real registry reads --------------------

    static TEST_COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn test_wide(s: &str) -> Vec<u16> {
        wide_null(s)
    }

    fn create_key_path(full: &str) -> HKEY {
        let mut current = String::new();
        let mut last = HKEY(std::ptr::null_mut());
        let parts: Vec<&str> = full.split('\\').collect();
        for (idx, part) in parts.iter().enumerate() {
            if current.is_empty() {
                current.push_str(part);
            } else {
                current.push('\\');
                current.push_str(part);
            }
            let wide = test_wide(&current);
            let mut hkey = HKEY(std::ptr::null_mut());
            let err = unsafe {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    PCWSTR(wide.as_ptr()),
                    None,
                    PCWSTR(std::ptr::null()),
                    REG_OPTION_NON_VOLATILE,
                    KEY_ALL_ACCESS,
                    None,
                    &mut hkey,
                    None::<*mut REG_CREATE_KEY_DISPOSITION>,
                )
            };
            assert_eq!(err.0, ERROR_SUCCESS.0, "RegCreateKeyExW {current}");
            if idx + 1 == parts.len() {
                last = hkey;
            } else {
                unsafe {
                    let _ = RegCloseKey(hkey);
                }
            }
        }
        last
    }

    fn close_key(key: HKEY) {
        unsafe {
            let _ = RegCloseKey(key);
        }
    }

    fn set_string(key: HKEY, name: &str, value: &str) {
        let name_wide = test_wide(name);
        let mut data: Vec<u8> = value
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        data.extend_from_slice(&[0, 0]);
        let err = unsafe {
            RegSetValueExW(
                key,
                PCWSTR(name_wide.as_ptr()),
                None,
                REG_SZ,
                Some(&data),
            )
        };
        assert_eq!(err.0, ERROR_SUCCESS.0);
    }

    fn set_dword(key: HKEY, name: &str, value: u32) {
        let name_wide = test_wide(name);
        let data = value.to_le_bytes();
        let err = unsafe {
            RegSetValueExW(
                key,
                PCWSTR(name_wide.as_ptr()),
                None,
                REG_DWORD,
                Some(&data),
            )
        };
        assert_eq!(err.0, ERROR_SUCCESS.0);
    }

    fn remove_test_tree(path: &str) {
        let wide = test_wide(path);
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(wide.as_ptr()));
            let _ = RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(wide.as_ptr()));
        }
    }

    struct RegistrySandbox {
        software: String,
        report_dir: PathBuf,
    }

    impl RegistrySandbox {
        fn new() -> Self {
            let n = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let software = format!(
                "Software\\CCleanerMockTests\\{}_{}_{}_software",
                std::process::id(),
                n,
                nanos
            );
            let report_dir = temp_report_dir("sandbox");
            let sb = Self {
                software,
                report_dir,
            };
            let root = create_key_path(&sb.software);
            close_key(root);
            sb
        }

        fn key(&self, suffix: &str) -> HKEY {
            create_key_path(&format!("{}\\{}", self.software, suffix))
        }

        fn roots(&self) -> SoftwareRoots {
            SoftwareRoots::new(self.software.clone(), self.report_dir.clone())
        }
    }

    impl Drop for RegistrySandbox {
        fn drop(&mut self) {
            remove_test_tree(&self.software);
            let _ = std::fs::remove_dir_all(&self.report_dir);
        }
    }

    #[test]
    fn registry_scan_reads_sandbox_roots_and_filters() {
        let sb = RegistrySandbox::new();

        let user = sb.key("UninstallUser\\AppUsuario");
        set_string(user, "DisplayName", "Aplicación de usuario");
        set_string(user, "DisplayVersion", "1.2.3");
        set_string(user, "Publisher", "Fabricante Usuario");
        set_string(user, "InstallDate", "20260105");
        set_string(user, "InstallLocation", "C:\\Users\\Test\\App");
        set_dword(user, "EstimatedSize", 2048);
        set_dword(user, "SystemComponent", 0);
        close_key(user);

        let system = sb.key("UninstallUser\\Oculto");
        set_string(system, "DisplayName", "Componente de sistema");
        set_dword(system, "SystemComponent", 1);
        close_key(system);

        let child = sb.key("UninstallUser\\Hijo");
        set_string(child, "DisplayName", "Entrada hija");
        set_string(child, "ParentKeyName", "Padre");
        close_key(child);

        let no_name = sb.key("UninstallUser\\SinNombre");
        set_string(no_name, "DisplayVersion", "9.9");
        close_key(no_name);

        let machine64 = sb.key("Uninstall64\\AppEquipo64");
        set_string(machine64, "DisplayName", "App de equipo 64");
        set_string(machine64, "InstallDate", "fecha-invalida");
        close_key(machine64);

        let machine32 = sb.key("Uninstall32\\AppEquipo32");
        set_string(machine32, "DisplayName", "App de equipo 32");
        set_string(machine32, "DisplayVersion", "4.0");
        close_key(machine32);

        let raw = scan_registry(&sb.roots()).unwrap();
        let apps = normalize_apps(raw);
        assert_eq!(apps.len(), 3);
        let user_app = apps
            .iter()
            .find(|a| a.id == "user:AppUsuario")
            .expect("user app");
        assert_eq!(user_app.name, "Aplicación de usuario");
        assert_eq!(user_app.version.as_deref(), Some("1.2.3"));
        assert_eq!(user_app.publisher.as_deref(), Some("Fabricante Usuario"));
        assert_eq!(user_app.install_date.as_deref(), Some("05 ene 2026"));
        assert_eq!(user_app.size_bytes, Some(2048 * 1024));
        assert_eq!(user_app.scope, SoftwareScope::User);
        assert_eq!(user_app.source, SoftwareSource::User);
        assert_eq!(
            user_app.install_location.as_deref(),
            Some("C:\\Users\\Test\\App")
        );

        let m64 = apps.iter().find(|a| a.id == "reg64:AppEquipo64").unwrap();
        assert_eq!(m64.scope, SoftwareScope::Machine);
        assert_eq!(m64.source, SoftwareSource::Registry64);
        assert_eq!(m64.install_date, None);

        let m32 = apps.iter().find(|a| a.id == "reg32:AppEquipo32").unwrap();
        assert_eq!(m32.scope, SoftwareScope::Machine);
        assert_eq!(m32.source, SoftwareSource::Registry32);
        assert_eq!(m32.version.as_deref(), Some("4.0"));

        // Missing roots are skipped without creating keys or panicking.
        let missing = SoftwareRoots::new(
            format!("{}\\NoExiste", sb.software),
            &sb.report_dir,
        );
        assert!(scan_registry(&missing).unwrap().is_empty());
    }

    #[test]
    fn local_datetime_is_real_and_formatted() {
        let text = local_datetime();
        assert!(text.contains(','));
        assert!(MONTHS.iter().any(|m| text.contains(m)));
        let (y, m, d, ..) = local_time_parts();
        assert!((2000..=2200).contains(&y));
        assert!((1..=12).contains(&m));
        assert!((1..=31).contains(&d));
        assert!(Path::new("x").is_relative());
    }
}
