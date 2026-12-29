//! Real user-level performance engine: startup entries, UWP background permissions
//! and Windows power schemes.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
#[cfg(test)]
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, HLOCAL, LocalFree, WIN32_ERROR,
};
use windows::Win32::System::Power::{
    ACCESS_SCHEME, GetPwrCapabilities, PowerEnumerate, PowerGetActiveScheme, PowerReadFriendlyName,
    PowerSetActiveScheme, SYSTEM_POWER_CAPABILITIES,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_ALL_ACCESS, KEY_READ, KEY_SET_VALUE,
    REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE,
    RegCloseKey, RegCreateKeyExW, RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW,
};
use windows::core::{GUID, PCWSTR, PWSTR};

use crate::clean_engine::EngineRoots;
use crate::model::{BackgroundApp, PowerScheme, StartupItem, StartupScope, StartupSource};

const PRODUCTION_SOFTWARE: &str = "Software";

// ---------------------------------------------------------------------------
// Roots and power abstraction
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct PerfRoots {
    /// "Software" en producción; "Software\\CCleanerMockTests\\<id>" en tests.
    pub software: String,
    pub user_startup_folder: PathBuf,
    pub common_startup_folder: PathBuf,
}

impl PerfRoots {
    pub fn production() -> Self {
        let roaming = EngineRoots::real().roaming_appdata;
        let program_data = std::env::var_os("ProgramData")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("C:\\ProgramData"));
        Self {
            software: PRODUCTION_SOFTWARE.to_string(),
            user_startup_folder: roaming
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("Startup"),
            common_startup_folder: program_data
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join("Startup"),
        }
    }

    fn key(&self, suffix: &str) -> String {
        let base = self.software.trim_end_matches('\\');
        if suffix.is_empty() {
            base.to_string()
        } else {
            format!("{base}\\{suffix}")
        }
    }

    fn is_production_software(&self) -> bool {
        self.software == PRODUCTION_SOFTWARE
    }
}

pub trait PowerOps: Send + Sync {
    fn list_schemes(&self) -> Result<Vec<PowerScheme>, String>;
    fn set_active_scheme(&self, guid: &str) -> Result<(), String>;
    fn modern_standby(&self) -> Result<bool, String>;
}

pub struct Win32PowerOps;

#[derive(Default)]
pub struct PerfSnapshot {
    pub startup: Vec<StartupItem>,
    pub background: Vec<BackgroundApp>,
    pub background_global_allowed: bool,
    pub modern_standby: Option<bool>,
    pub power_schemes: Vec<PowerScheme>,
    pub errors: Vec<String>,
}

// ---------------------------------------------------------------------------
// Win32 registry helpers
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hive {
    CurrentUser,
    LocalMachine,
}

impl Hive {
    fn raw(self) -> HKEY {
        match self {
            Hive::CurrentUser => HKEY_CURRENT_USER,
            Hive::LocalMachine => HKEY_LOCAL_MACHINE,
        }
    }
}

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

fn open_key(
    hive: Hive,
    path: &str,
    access: windows::Win32::System::Registry::REG_SAM_FLAGS,
) -> Result<RegKey, WIN32_ERROR> {
    let wide = wide_null(path);
    let mut raw = HKEY(std::ptr::null_mut());
    let err = unsafe {
        RegOpenKeyExW(
            hive.raw(),
            PCWSTR(wide.as_ptr()),
            None,
            access,
            &mut raw,
        )
    };
    if err.0 == ERROR_SUCCESS.0 {
        Ok(RegKey(raw))
    } else {
        Err(err)
    }
}

fn create_hkcu_key(path: &str) -> Result<RegKey, String> {
    let wide = wide_null(path);
    let mut raw = HKEY(std::ptr::null_mut());
    let err = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wide.as_ptr()),
            None,
            PCWSTR(std::ptr::null()),
            REG_OPTION_NON_VOLATILE,
            KEY_ALL_ACCESS,
            None,
            &mut raw,
            None,
        )
    };
    if err.0 == ERROR_SUCCESS.0 {
        Ok(RegKey(raw))
    } else {
        Err(format!("{path}: {}", win32_error(err)))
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

fn enum_values(key: &RegKey) -> Result<Vec<(String, REG_VALUE_TYPE)>, WIN32_ERROR> {
    let mut out = Vec::new();
    let mut index = 0u32;
    loop {
        let mut buf = vec![0u16; 512];
        let mut len = buf.len() as u32;
        let mut raw_type = 0u32;
        let err = unsafe {
            RegEnumValueW(
                key.0,
                index,
                Some(PWSTR(buf.as_mut_ptr())),
                &mut len,
                None,
                Some(&mut raw_type),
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
        out.push((
            String::from_utf16_lossy(&buf[..len as usize]),
            REG_VALUE_TYPE(raw_type),
        ));
        index += 1;
    }
    Ok(out)
}

fn query_raw_value(
    key: &RegKey,
    name: Option<&str>,
) -> Result<(REG_VALUE_TYPE, Vec<u8>), WIN32_ERROR> {
    let wide = wide_null(name.unwrap_or(""));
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

fn read_string_value(key: &RegKey, name: Option<&str>) -> Option<String> {
    let (vtype, data) = query_raw_value(key, name).ok()?;
    if vtype != REG_SZ && vtype != REG_EXPAND_SZ {
        return None;
    }
    decode_utf16(&data)
}

fn read_dword_value(key: &RegKey, name: &str) -> Option<u32> {
    let (vtype, data) = query_raw_value(key, Some(name)).ok()?;
    if vtype != REG_DWORD || data.len() < 4 {
        return None;
    }
    Some(u32::from_le_bytes([data[0], data[1], data[2], data[3]]))
}

fn read_binary_value(key: &RegKey, name: &str) -> Option<Vec<u8>> {
    let (vtype, data) = query_raw_value(key, Some(name)).ok()?;
    if vtype != REG_BINARY {
        return None;
    }
    Some(data)
}

fn write_binary_creating(key_path: &str, value_name: &str, data: &[u8]) -> Result<(), String> {
    let key = create_hkcu_key(key_path)?;
    let wide_name = wide_null(value_name);
    let err = unsafe {
        RegSetValueExW(
            key.0,
            PCWSTR(wide_name.as_ptr()),
            None,
            REG_BINARY,
            Some(data),
        )
    };
    if err.0 == ERROR_SUCCESS.0 {
        Ok(())
    } else {
        Err(format!("{key_path}\\{value_name}: {}", win32_error(err)))
    }
}

fn write_dword_creating(key_path: &str, value_name: &str, value: u32) -> Result<(), String> {
    let key = create_hkcu_key(key_path)?;
    let wide_name = wide_null(value_name);
    let data = value.to_le_bytes();
    let err = unsafe {
        RegSetValueExW(
            key.0,
            PCWSTR(wide_name.as_ptr()),
            None,
            REG_DWORD,
            Some(&data),
        )
    };
    if err.0 == ERROR_SUCCESS.0 {
        Ok(())
    } else {
        Err(format!("{key_path}\\{value_name}: {}", win32_error(err)))
    }
}

fn write_dword_existing(key_path: &str, value_name: &str, value: u32) -> Result<(), String> {
    let key = open_key(Hive::CurrentUser, key_path, KEY_SET_VALUE)
        .map_err(|e| format!("{key_path}: {}", win32_error(e)))?;
    let wide_name = wide_null(value_name);
    let data = value.to_le_bytes();
    let err = unsafe {
        RegSetValueExW(
            key.0,
            PCWSTR(wide_name.as_ptr()),
            None,
            REG_DWORD,
            Some(&data),
        )
    };
    if err.0 == ERROR_SUCCESS.0 {
        Ok(())
    } else {
        Err(format!("{key_path}\\{value_name}: {}", win32_error(err)))
    }
}

// ---------------------------------------------------------------------------
// StartupApproved
// ---------------------------------------------------------------------------

/// `None` means no StartupApproved value, which Windows treats as enabled.
pub fn parse_startup_approved(bytes: Option<&[u8]>) -> bool {
    match bytes {
        None => true,
        Some(data) if data.is_empty() => true,
        Some(data) => matches!(data[0], 0x02 | 0x06),
    }
}

pub fn startup_approved_bytes(enabled: bool) -> [u8; 12] {
    let mut out = [0u8; 12];
    out[0] = if enabled { 0x02 } else { 0x03 };
    out
}

fn startup_approved_path(roots: &PerfRoots, scope: StartupScope, source: StartupSource) -> (Hive, String) {
    let suffix = match source {
        StartupSource::RegistryRun => "Explorer\\StartupApproved\\Run",
        StartupSource::StartupFolder => "Explorer\\StartupApproved\\StartupFolder",
    };
    match scope {
        StartupScope::User => (
            Hive::CurrentUser,
            roots.key(&format!(
                "Microsoft\\Windows\\CurrentVersion\\{suffix}"
            )),
        ),
        StartupScope::Machine => (
            Hive::LocalMachine,
            format!("{PRODUCTION_SOFTWARE}\\Microsoft\\Windows\\CurrentVersion\\{suffix}"),
        ),
    }
}

fn read_approved(
    roots: &PerfRoots,
    scope: StartupScope,
    source: StartupSource,
    value_name: &str,
    errors: &mut Vec<String>,
) -> Option<Vec<u8>> {
    // Tests use an injected HKCU sandbox; never read the real HKLM hive from tests.
    if scope == StartupScope::Machine && !roots.is_production_software() {
        return None;
    }
    let (hive, path) = startup_approved_path(roots, scope, source);
    let key = match open_key(hive, &path, KEY_READ) {
        Ok(key) => key,
        Err(err) if err.0 == ERROR_FILE_NOT_FOUND.0 => return None,
        Err(err) => {
            errors.push(format!("{path}: {}", win32_error(err)));
            return None;
        }
    };
    read_binary_value(&key, value_name)
}

fn expand_env(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '%' {
            if let Some(end_rel) = chars[i + 1..].iter().position(|c| *c == '%') {
                let end = i + 1 + end_rel;
                let name: String = chars[i + 1..end].iter().collect();
                if !name.is_empty() {
                    if let Ok(value) = std::env::var(&name) {
                        out.push_str(&value);
                        i = end + 1;
                        continue;
                    }
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn command_executable(command: &str) -> Option<PathBuf> {
    let expanded = expand_env(command.trim());
    if expanded.is_empty() {
        return None;
    }
    let raw = if let Some(rest) = expanded.trim_start().strip_prefix('"') {
        let end = rest.find('"')?;
        rest[..end].to_string()
    } else {
        let trimmed = expanded.trim();
        let full = PathBuf::from(trimmed);
        if full.is_absolute() && full.exists() {
            trimmed.to_string()
        } else {
            let mut prefix = None;
            for (idx, ch) in trimmed.char_indices() {
                if ch.is_whitespace() {
                    let candidate = PathBuf::from(&trimmed[..idx]);
                    if candidate.is_absolute() && candidate.exists() {
                        prefix = Some(trimmed[..idx].to_string());
                        break;
                    }
                }
            }
            prefix.unwrap_or_else(|| {
                trimmed
                    .split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_string()
            })
        }
    };
    let path = PathBuf::from(raw);
    if path.is_absolute() {
        Some(path)
    } else {
        None
    }
}

fn command_warning(command: &str) -> Option<String> {
    let exe = command_executable(command)?;
    if exe.exists() {
        None
    } else {
        Some(format!("El ejecutable no existe: {}", exe.display()))
    }
}

fn scan_registry_run(
    roots: &PerfRoots,
    scope: StartupScope,
    errors: &mut Vec<String>,
) -> Vec<StartupItem> {
    let mut out = Vec::new();
    let (hive, key_path) = match scope {
        StartupScope::User => (
            Hive::CurrentUser,
            roots.key("Microsoft\\Windows\\CurrentVersion\\Run"),
        ),
        StartupScope::Machine => {
            if !roots.is_production_software() {
                return out;
            }
            (
                Hive::LocalMachine,
                format!("{PRODUCTION_SOFTWARE}\\Microsoft\\Windows\\CurrentVersion\\Run"),
            )
        }
    };
    let key = match open_key(hive, &key_path, KEY_READ) {
        Ok(key) => key,
        Err(err) if err.0 == ERROR_FILE_NOT_FOUND.0 => return out,
        Err(err) => {
            errors.push(format!("{key_path}: {}", win32_error(err)));
            return out;
        }
    };
    let values = match enum_values(&key) {
        Ok(values) => values,
        Err(err) => {
            errors.push(format!("{key_path}: {}", win32_error(err)));
            return out;
        }
    };
    for (name, vtype) in values {
        if name.is_empty() || (vtype != REG_SZ && vtype != REG_EXPAND_SZ) {
            continue;
        }
        let Some(command) = read_string_value(&key, Some(&name)) else {
            continue;
        };
        if command.trim().is_empty() {
            continue;
        }
        let approved = read_approved(
            roots,
            scope,
            StartupSource::RegistryRun,
            &name,
            errors,
        );
        let enabled = parse_startup_approved(approved.as_deref());
        let prefix = match scope {
            StartupScope::User => "user",
            StartupScope::Machine => "machine",
        };
        out.push(StartupItem {
            id: format!("{prefix}:run:{name}"),
            name: name.clone(),
            warning: command_warning(&command),
            command,
            scope,
            source: StartupSource::RegistryRun,
            enabled,
            editable: scope == StartupScope::User,
        });
    }
    out
}

fn scan_startup_folder(
    roots: &PerfRoots,
    scope: StartupScope,
    errors: &mut Vec<String>,
) -> Vec<StartupItem> {
    let mut out = Vec::new();
    let folder = match scope {
        StartupScope::User => &roots.user_startup_folder,
        StartupScope::Machine => &roots.common_startup_folder,
    };
    let read_dir = match fs::read_dir(folder) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return out,
        Err(e) => {
            errors.push(format!("{}: {e}", folder.display()));
            return out;
        }
    };
    let mut names = Vec::new();
    for entry in read_dir {
        match entry {
            Ok(entry) => {
                let file_name = entry.file_name().to_string_lossy().into_owned();
                if file_name.eq_ignore_ascii_case("desktop.ini") {
                    continue;
                }
                let path = entry.path();
                match fs::symlink_metadata(&path) {
                    Ok(meta) if meta.is_file() => names.push((file_name, path)),
                    Ok(meta) if meta.file_type().is_symlink() => {
                        // Keep shortcut-like reparse files but do not follow directories.
                        if meta.is_file() {
                            names.push((file_name, path));
                        }
                    }
                    Ok(_) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => errors.push(format!("{}: {e}", path.display())),
                }
            }
            Err(e) => errors.push(format!("{}: {e}", folder.display())),
        }
    }
    names.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    for (file_name, path) in names {
        let approved = read_approved(
            roots,
            scope,
            StartupSource::StartupFolder,
            &file_name,
            errors,
        );
        let enabled = parse_startup_approved(approved.as_deref());
        let prefix = match scope {
            StartupScope::User => "user",
            StartupScope::Machine => "machine",
        };
        out.push(StartupItem {
            id: format!("{prefix}:folder:{file_name}"),
            name: file_name,
            command: path.to_string_lossy().into_owned(),
            scope,
            source: StartupSource::StartupFolder,
            enabled,
            editable: scope == StartupScope::User,
            warning: None,
        });
    }
    out
}

fn load_startup(roots: &PerfRoots, errors: &mut Vec<String>, cancel: &AtomicBool) -> Vec<StartupItem> {
    let mut out = Vec::new();
    if cancel.load(Ordering::Relaxed) {
        return out;
    }
    out.extend(scan_registry_run(roots, StartupScope::User, errors));
    out.extend(scan_startup_folder(roots, StartupScope::User, errors));
    if cancel.load(Ordering::Relaxed) {
        return out;
    }
    out.extend(scan_registry_run(roots, StartupScope::Machine, errors));
    out.extend(scan_startup_folder(roots, StartupScope::Machine, errors));
    out
}

pub fn set_startup_enabled(roots: &PerfRoots, item: &StartupItem, enabled: bool) -> Result<(), String> {
    if !item.editable || item.scope != StartupScope::User {
        return Err("Esta entrada requiere administrador y es de solo lectura".to_string());
    }
    let (hive, key_path) = startup_approved_path(roots, StartupScope::User, item.source);
    if hive != Hive::CurrentUser {
        return Err("Solo se pueden modificar entradas de usuario en HKCU".to_string());
    }
    let value_name = match item.source {
        StartupSource::RegistryRun => item.name.as_str(),
        StartupSource::StartupFolder => item.name.as_str(),
    };
    let data = startup_approved_bytes(enabled);
    write_binary_creating(&key_path, value_name, &data)
}

// ---------------------------------------------------------------------------
// Background apps (UWP)
// ---------------------------------------------------------------------------

fn package_family_from_full_name(full_name: &str) -> Option<String> {
    let parts: Vec<&str> = full_name.split('_').collect();
    if parts.len() >= 2 && !parts[0].is_empty() {
        Some(format!("{}_{}", parts[0], parts[parts.len() - 1]))
    } else {
        None
    }
}

fn package_display_names(roots: &PerfRoots) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let repo_path = roots.key(
        "Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\Repository\\Packages",
    );
    let repo = match open_key(Hive::CurrentUser, &repo_path, KEY_READ) {
        Ok(key) => key,
        Err(_) => return map,
    };
    let subkeys = match enum_subkeys(&repo) {
        Ok(subkeys) => subkeys,
        Err(_) => return map,
    };
    for full_name in subkeys {
        let Some(family) = package_family_from_full_name(&full_name) else {
            continue;
        };
        let key_path = format!("{repo_path}\\{full_name}");
        let Ok(key) = open_key(Hive::CurrentUser, &key_path, KEY_READ) else {
            continue;
        };
        let Some(display) = read_string_value(&key, Some("DisplayName")) else {
            continue;
        };
        let trimmed = display.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('@')
            || trimmed.to_ascii_lowercase().contains("ms-resource")
        {
            continue;
        }
        map.entry(family).or_insert_with(|| trimmed.to_string());
    }
    map
}

fn valid_package_family(name: &str) -> bool {
    !name.is_empty()
        && name.contains('_')
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

fn scan_background(roots: &PerfRoots, errors: &mut Vec<String>) -> (Vec<BackgroundApp>, bool) {
    let mut apps = Vec::new();
    let root_path = roots.key("Microsoft\\Windows\\CurrentVersion\\BackgroundAccessApplications");
    let root = match open_key(Hive::CurrentUser, &root_path, KEY_READ) {
        Ok(key) => key,
        Err(err) if err.0 == ERROR_FILE_NOT_FOUND.0 => return (apps, true),
        Err(err) => {
            errors.push(format!("{root_path}: {}", win32_error(err)));
            return (apps, true);
        }
    };
    let global_allowed = read_dword_value(&root, "GlobalUserDisabled").unwrap_or(0) != 1;
    let subkeys = match enum_subkeys(&root) {
        Ok(subkeys) => subkeys,
        Err(err) => {
            errors.push(format!("{root_path}: {}", win32_error(err)));
            return (apps, global_allowed);
        }
    };
    let names = package_display_names(roots);
    for package_family in subkeys {
        if !package_family.contains('_') {
            continue;
        }
        let key_path = format!("{root_path}\\{package_family}");
        let key = match open_key(Hive::CurrentUser, &key_path, KEY_READ) {
            Ok(key) => key,
            Err(err) if err.0 == ERROR_FILE_NOT_FOUND.0 => continue,
            Err(err) => {
                errors.push(format!("{key_path}: {}", win32_error(err)));
                continue;
            }
        };
        let disabled = read_dword_value(&key, "Disabled").unwrap_or(0) == 1;
        let disabled_by_user = read_dword_value(&key, "DisabledByUser").unwrap_or(0) == 1;
        let allowed = !(disabled || disabled_by_user);
        let display_name = names
            .get(&package_family)
            .cloned()
            .unwrap_or_else(|| package_family.clone());
        apps.push(BackgroundApp {
            package_family,
            display_name,
            allowed,
        });
    }
    apps.sort_by(|a, b| {
        a.display_name
            .to_lowercase()
            .cmp(&b.display_name.to_lowercase())
            .then_with(|| a.package_family.cmp(&b.package_family))
    });
    (apps, global_allowed)
}

pub fn set_background_allowed(
    roots: &PerfRoots,
    package_family: &str,
    allowed: bool,
) -> Result<(), String> {
    if !valid_package_family(package_family) {
        return Err(format!("Nombre de paquete inválido: {package_family}"));
    }
    let key_path = format!(
        "{}\\{}",
        roots.key("Microsoft\\Windows\\CurrentVersion\\BackgroundAccessApplications"),
        package_family
    );
    let value = if allowed { 0 } else { 1 };
    write_dword_existing(&key_path, "Disabled", value)?;
    write_dword_existing(&key_path, "DisabledByUser", value)
}

pub fn set_background_global_allowed(roots: &PerfRoots, allowed: bool) -> Result<(), String> {
    let key_path = roots.key("Microsoft\\Windows\\CurrentVersion\\BackgroundAccessApplications");
    let value = if allowed { 0 } else { 1 };
    write_dword_creating(&key_path, "GlobalUserDisabled", value)
}

// ---------------------------------------------------------------------------
// Power schemes
// ---------------------------------------------------------------------------

fn guid_string(guid: &GUID) -> String {
    format!("{guid:?}")
        .trim_matches(|c| c == '{' || c == '}')
        .to_ascii_lowercase()
}

fn parse_guid(value: &str) -> Result<GUID, String> {
    let clean: String = value
        .chars()
        .filter(|c| *c != '-' && *c != '{' && *c != '}')
        .collect();
    let number = u128::from_str_radix(&clean, 16)
        .map_err(|_| format!("GUID de energía inválido: {value}"))?;
    Ok(GUID::from_u128(number))
}

fn read_scheme_name(guid: &GUID) -> Result<String, String> {
    let mut size = 0u32;
    let err = unsafe {
        PowerReadFriendlyName(None, Some(guid as *const GUID), None, None, None, &mut size)
    };
    if err.0 != ERROR_SUCCESS.0 {
        return Err(win32_error(err));
    }
    if size == 0 {
        return Ok(guid_string(guid));
    }
    let mut buf = vec![0u8; size as usize];
    let err = unsafe {
        PowerReadFriendlyName(
            None,
            Some(guid as *const GUID),
            None,
            None,
            Some(buf.as_mut_ptr()),
            &mut size,
        )
    };
    if err.0 != ERROR_SUCCESS.0 {
        return Err(win32_error(err));
    }
    let len = (size as usize).min(buf.len());
    decode_utf16(&buf[..len])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Nombre de plan de energía inválido".to_string())
}

fn active_power_guid() -> Result<GUID, String> {
    let mut ptr: *mut GUID = std::ptr::null_mut();
    let err = unsafe { PowerGetActiveScheme(None, &mut ptr) };
    if err.0 != ERROR_SUCCESS.0 {
        return Err(win32_error(err));
    }
    if ptr.is_null() {
        return Err("PowerGetActiveScheme devolvió un puntero nulo".to_string());
    }
    let guid = unsafe { *ptr };
    unsafe {
        let _ = LocalFree(Some(HLOCAL(ptr.cast())));
    }
    Ok(guid)
}

impl PowerOps for Win32PowerOps {
    fn list_schemes(&self) -> Result<Vec<PowerScheme>, String> {
        let mut schemes = Vec::new();
        let mut index = 0u32;
        loop {
            let mut guid = GUID::zeroed();
            let mut size = std::mem::size_of::<GUID>() as u32;
            let err = unsafe {
                PowerEnumerate(
                    None,
                    None,
                    None,
                    ACCESS_SCHEME,
                    index,
                    Some((&mut guid as *mut GUID).cast()),
                    &mut size,
                )
            };
            if err.0 == ERROR_NO_MORE_ITEMS.0 {
                break;
            }
            if err.0 != ERROR_SUCCESS.0 {
                return Err(win32_error(err));
            }
            let guid_text = guid_string(&guid);
            let name = read_scheme_name(&guid).unwrap_or_else(|_| guid_text.clone());
            schemes.push(PowerScheme {
                guid: guid_text,
                name,
                active: false,
            });
            index += 1;
        }
        let active = guid_string(&active_power_guid()?);
        for scheme in &mut schemes {
            scheme.active = scheme.guid == active;
        }
        Ok(schemes)
    }

    fn set_active_scheme(&self, guid: &str) -> Result<(), String> {
        let parsed = parse_guid(guid)?;
        let err = unsafe { PowerSetActiveScheme(None, Some(&parsed)) };
        if err.0 == ERROR_SUCCESS.0 {
            Ok(())
        } else {
            Err(win32_error(err))
        }
    }

    fn modern_standby(&self) -> Result<bool, String> {
        let mut caps = SYSTEM_POWER_CAPABILITIES::default();
        let ok = unsafe { GetPwrCapabilities(&mut caps) };
        if ok {
            Ok(caps.AoAc)
        } else {
            Err("GetPwrCapabilities falló".to_string())
        }
    }
}

// ---------------------------------------------------------------------------
// Public load
// ---------------------------------------------------------------------------

pub fn load(roots: &PerfRoots, power: &dyn PowerOps, cancel: &AtomicBool) -> PerfSnapshot {
    let mut errors = Vec::new();
    let mut snapshot = PerfSnapshot {
        background_global_allowed: true,
        ..Default::default()
    };
    if cancel.load(Ordering::Relaxed) {
        return snapshot;
    }
    snapshot.startup = load_startup(roots, &mut errors, cancel);
    if cancel.load(Ordering::Relaxed) {
        snapshot.errors = errors;
        return snapshot;
    }
    let (background, global_allowed) = scan_background(roots, &mut errors);
    snapshot.background = background;
    snapshot.background_global_allowed = global_allowed;
    match power.list_schemes() {
        Ok(schemes) => snapshot.power_schemes = schemes,
        Err(e) => errors.push(format!("Energía: {e}")),
    }
    match power.modern_standby() {
        Ok(value) => snapshot.modern_standby = Some(value),
        Err(e) => errors.push(format!("Capacidades de energía: {e}")),
    }
    snapshot.errors = errors;
    snapshot
}

// ---------------------------------------------------------------------------
// Tests (isolated HKCU test subtree + temp startup folders + FakePowerOps)
// ---------------------------------------------------------------------------

#[cfg(test)]
#[derive(Clone, Debug, Default)]
pub struct FakePowerState {
    pub schemes: Vec<PowerScheme>,
    pub modern_standby: bool,
    pub fail_list: bool,
    pub fail_set: bool,
    pub set_calls: Vec<String>,
}

#[cfg(test)]
pub struct FakePowerOps {
    state: Mutex<FakePowerState>,
}

#[cfg(test)]
impl FakePowerOps {
    pub fn new(state: FakePowerState) -> Self {
        Self {
            state: Mutex::new(state),
        }
    }

    pub fn snapshot(&self) -> FakePowerState {
        self.state.lock().unwrap().clone()
    }
}

#[cfg(test)]
impl PowerOps for FakePowerOps {
    fn list_schemes(&self) -> Result<Vec<PowerScheme>, String> {
        let s = self.state.lock().unwrap();
        if s.fail_list {
            Err("Fake list_schemes failure".to_string())
        } else {
            Ok(s.schemes.clone())
        }
    }

    fn set_active_scheme(&self, guid: &str) -> Result<(), String> {
        let mut s = self.state.lock().unwrap();
        s.set_calls.push(guid.to_string());
        if s.fail_set {
            return Err("Fake set_active_scheme failure".to_string());
        }
        if !s.schemes.iter().any(|scheme| scheme.guid == guid) {
            return Err(format!("Plan no encontrado: {guid}"));
        }
        for scheme in &mut s.schemes {
            scheme.active = scheme.guid == guid;
        }
        Ok(())
    }

    fn modern_standby(&self) -> Result<bool, String> {
        Ok(self.state.lock().unwrap().modern_standby)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::atomic::AtomicUsize;
    use windows::Win32::System::Registry::{
        REG_CREATE_KEY_DISPOSITION, RegCreateKeyExW, RegSetValueExW,
    };

    static TEST_COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct TestSandbox {
        root_dir: PathBuf,
        software: String,
        roots: PerfRoots,
    }

    impl TestSandbox {
        fn new() -> Self {
            let n = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let software = format!(
                "Software\\CCleanerMockTests\\{}_perf_{}_{}",
                std::process::id(),
                n,
                nanos
            );
            let root_dir = std::env::temp_dir().join(format!(
                "ccleaner_perf_test_{}_{}_{}",
                std::process::id(),
                n,
                nanos
            ));
            let user_startup = root_dir.join("user_startup");
            let common_startup = root_dir.join("common_startup");
            fs::create_dir_all(&user_startup).unwrap();
            fs::create_dir_all(&common_startup).unwrap();
            let sandbox = Self {
                root_dir,
                software: software.clone(),
                roots: PerfRoots {
                    software,
                    user_startup_folder: user_startup,
                    common_startup_folder: common_startup,
                },
            };
            let key = create_test_key(&sandbox.software);
            close_key(key);
            sandbox
        }

        fn key_path(&self, suffix: &str) -> String {
            format!("{}\\{}", self.software, suffix)
        }
    }

    impl Drop for TestSandbox {
        fn drop(&mut self) {
            remove_test_tree(&self.software);
            let _ = fs::remove_dir_all(&self.root_dir);
        }
    }

    fn create_test_key(path: &str) -> HKEY {
        let mut current = String::new();
        let mut last = HKEY(std::ptr::null_mut());
        let parts: Vec<&str> = path.split('\\').collect();
        for (idx, part) in parts.iter().enumerate() {
            if current.is_empty() {
                current.push_str(part);
            } else {
                current.push('\\');
                current.push_str(part);
            }
            let wide = wide_null(&current);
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
            assert_eq!(err.0, ERROR_SUCCESS.0, "create key {current}");
            if idx + 1 == parts.len() {
                last = hkey;
            } else {
                close_key(hkey);
            }
        }
        last
    }

    fn close_key(key: HKEY) {
        unsafe {
            let _ = RegCloseKey(key);
        }
    }

    fn remove_test_tree(path: &str) {
        use windows::Win32::System::Registry::{RegDeleteKeyW, RegDeleteTreeW};
        let wide = wide_null(path);
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(wide.as_ptr()));
            let _ = RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(wide.as_ptr()));
        }
    }

    fn set_string(key: HKEY, name: &str, value: &str) {
        let wide_name = wide_null(name);
        let mut data: Vec<u8> = value
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        data.extend_from_slice(&[0, 0]);
        let err = unsafe {
            RegSetValueExW(key, PCWSTR(wide_name.as_ptr()), None, REG_SZ, Some(&data))
        };
        assert_eq!(err.0, ERROR_SUCCESS.0);
    }

    fn set_dword(key: HKEY, name: &str, value: u32) {
        let wide_name = wide_null(name);
        let data = value.to_le_bytes();
        let err = unsafe {
            RegSetValueExW(
                key,
                PCWSTR(wide_name.as_ptr()),
                None,
                REG_DWORD,
                Some(&data),
            )
        };
        assert_eq!(err.0, ERROR_SUCCESS.0);
    }

    fn set_binary(key: HKEY, name: &str, data: &[u8]) {
        let wide_name = wide_null(name);
        let err = unsafe {
            RegSetValueExW(
                key,
                PCWSTR(wide_name.as_ptr()),
                None,
                REG_BINARY,
                Some(data),
            )
        };
        assert_eq!(err.0, ERROR_SUCCESS.0);
    }

    fn read_file_binary(sandbox: &TestSandbox, suffix: &str, name: &str) -> Option<Vec<u8>> {
        let key = open_key(Hive::CurrentUser, &sandbox.key_path(suffix), KEY_READ).ok()?;
        read_binary_value(&key, name)
    }

    fn read_file_dword(sandbox: &TestSandbox, suffix: &str, name: &str) -> Option<u32> {
        let key = open_key(Hive::CurrentUser, &sandbox.key_path(suffix), KEY_READ).ok()?;
        read_dword_value(&key, name)
    }

    fn test_power() -> FakePowerOps {
        FakePowerOps::new(FakePowerState {
            schemes: vec![
                PowerScheme {
                    guid: "381b4222-f694-41f0-9685-ff5bb260df2e".into(),
                    name: "Equilibrado".into(),
                    active: true,
                },
                PowerScheme {
                    guid: "a1841308-3541-4fab-bc81-f71556f20b4a".into(),
                    name: "Ahorro de energía".into(),
                    active: false,
                },
            ],
            modern_standby: true,
            ..Default::default()
        })
    }

    #[test]
    fn startup_approved_parsing_and_encoding() {
        assert!(parse_startup_approved(None));
        assert!(parse_startup_approved(Some(&[0x02, 0, 0, 0])));
        assert!(parse_startup_approved(Some(&[0x06, 0, 0, 0])));
        assert!(!parse_startup_approved(Some(&[0x03, 0, 0, 0])));
        assert!(!parse_startup_approved(Some(&[0x07, 0, 0, 0])));
        assert_eq!(startup_approved_bytes(true), [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(startup_approved_bytes(false), [3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn load_reads_real_startup_background_and_power_from_injected_roots() {
        let sb = TestSandbox::new();
        let existing = sb.root_dir.join("existing_app.exe");
        fs::write(&existing, b"x").unwrap();
        let missing = sb.root_dir.join("missing_app.exe");

        let run_path = "Microsoft\\Windows\\CurrentVersion\\Run";
        let run = create_test_key(&sb.key_path(run_path));
        set_string(run, "A", &format!("\"{}\" --arg", existing.display()));
        set_string(run, "B", &format!("\"{}\"", existing.display()));
        set_string(run, "C", &format!("\"{}\"", missing.display()));
        set_string(run, "D", "notepad.exe");
        close_key(run);

        let approved_run_path = "Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run";
        let approved_run = create_test_key(&sb.key_path(approved_run_path));
        set_binary(approved_run, "A", &[0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        set_binary(approved_run, "B", &[0x06, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        set_binary(approved_run, "C", &[0x03, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        close_key(approved_run);

        fs::write(sb.roots.user_startup_folder.join("Start.lnk"), b"x").unwrap();
        fs::write(sb.roots.user_startup_folder.join("desktop.ini"), b"x").unwrap();
        let approved_folder_path =
            "Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\StartupFolder";
        let approved_folder = create_test_key(&sb.key_path(approved_folder_path));
        set_binary(approved_folder, "Start.lnk", &[0x03, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        close_key(approved_folder);

        fs::write(sb.roots.common_startup_folder.join("Common.lnk"), b"x").unwrap();

        let bg_root = "Microsoft\\Windows\\CurrentVersion\\BackgroundAccessApplications";
        let bg = create_test_key(&sb.key_path(bg_root));
        set_dword(bg, "GlobalUserDisabled", 1);
        close_key(bg);
        let notes = create_test_key(&sb.key_path(&format!("{bg_root}\\Contoso.Notes_abc123")));
        close_key(notes);
        let blocked = create_test_key(&sb.key_path(&format!("{bg_root}\\Contoso.Blocked_def456")));
        set_dword(blocked, "Disabled", 1);
        set_dword(blocked, "DisabledByUser", 1);
        close_key(blocked);
        let user_off = create_test_key(&sb.key_path(&format!("{bg_root}\\Contoso.UserOff_ghi789")));
        set_dword(user_off, "Disabled", 0);
        set_dword(user_off, "DisabledByUser", 1);
        close_key(user_off);
        let non_package = create_test_key(&sb.key_path(&format!("{bg_root}\\NotAPackage")));
        close_key(non_package);

        let repo_path = "Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\Repository\\Packages";
        let notes_pkg = create_test_key(&sb.key_path(&format!(
            "{repo_path}\\Contoso.Notes_1.0_x64__abc123"
        )));
        set_string(notes_pkg, "DisplayName", "Contoso Notes");
        close_key(notes_pkg);
        let blocked_pkg = create_test_key(&sb.key_path(&format!(
            "{repo_path}\\Contoso.Blocked_1.0_x64__def456"
        )));
        set_string(
            blocked_pkg,
            "DisplayName",
            "@{Contoso.Blocked_1.0_x64__def456?ms-resource://Contoso/Resources/AppName}",
        );
        close_key(blocked_pkg);

        let power = test_power();
        let snapshot = load(&sb.roots, &power, &AtomicBool::new(false));
        assert!(snapshot.errors.is_empty(), "{:?}", snapshot.errors);

        let find_startup = |name: &str| snapshot.startup.iter().find(|i| i.name == name).unwrap();
        let a = find_startup("A");
        assert!(a.enabled && a.editable);
        assert_eq!(a.scope, StartupScope::User);
        assert_eq!(a.source, StartupSource::RegistryRun);
        assert!(a.warning.is_none());
        assert!(a.id.contains(":run:A"));
        assert!(find_startup("B").enabled);
        let c = find_startup("C");
        assert!(!c.enabled);
        assert!(c.warning.is_some());
        assert!(find_startup("D").enabled);
        let start = find_startup("Start.lnk");
        assert!(!start.enabled);
        assert_eq!(start.source, StartupSource::StartupFolder);
        assert_eq!(start.scope, StartupScope::User);
        assert!(start.editable);
        let common = find_startup("Common.lnk");
        assert!(common.enabled);
        assert_eq!(common.scope, StartupScope::Machine);
        assert_eq!(common.source, StartupSource::StartupFolder);
        assert!(!common.editable);
        assert!(snapshot.startup.iter().all(|i| i.name != "desktop.ini"));

        assert!(!snapshot.background_global_allowed);
        assert_eq!(snapshot.background.len(), 3);
        let bg_notes = snapshot
            .background
            .iter()
            .find(|b| b.package_family == "Contoso.Notes_abc123")
            .unwrap();
        assert_eq!(bg_notes.display_name, "Contoso Notes");
        assert!(bg_notes.allowed);
        let bg_blocked = snapshot
            .background
            .iter()
            .find(|b| b.package_family == "Contoso.Blocked_def456")
            .unwrap();
        assert_eq!(bg_blocked.display_name, "Contoso.Blocked_def456");
        assert!(!bg_blocked.allowed);
        let bg_user_off = snapshot
            .background
            .iter()
            .find(|b| b.package_family == "Contoso.UserOff_ghi789")
            .unwrap();
        assert!(!bg_user_off.allowed);
        assert!(snapshot
            .background
            .iter()
            .all(|b| b.package_family != "NotAPackage"));

        assert_eq!(snapshot.power_schemes.len(), 2);
        assert!(snapshot.power_schemes[0].active);
        assert_eq!(snapshot.power_schemes[0].name, "Equilibrado");
        assert_eq!(snapshot.modern_standby, Some(true));
    }

    #[test]
    fn load_missing_folders_and_keys_is_empty_without_errors() {
        let sb = TestSandbox::new();
        fs::remove_dir_all(&sb.roots.user_startup_folder).unwrap();
        fs::remove_dir_all(&sb.roots.common_startup_folder).unwrap();
        let power = FakePowerOps::new(FakePowerState {
            schemes: Vec::new(),
            modern_standby: false,
            ..Default::default()
        });
        let snapshot = load(&sb.roots, &power, &AtomicBool::new(false));
        assert!(snapshot.errors.is_empty(), "{:?}", snapshot.errors);
        assert!(snapshot.startup.is_empty());
        assert!(snapshot.background.is_empty());
        assert!(snapshot.background_global_allowed);
        assert!(snapshot.power_schemes.is_empty());
        assert_eq!(snapshot.modern_standby, Some(false));
    }

    #[test]
    fn startup_toggles_write_approved_bytes_and_preserve_sources() {
        let sb = TestSandbox::new();
        let existing = sb.root_dir.join("existing.exe");
        fs::write(&existing, b"x").unwrap();
        let run_path = "Microsoft\\Windows\\CurrentVersion\\Run";
        let run = create_test_key(&sb.key_path(run_path));
        set_string(run, "App", &format!("\"{}\" --arg", existing.display()));
        close_key(run);

        fs::write(sb.roots.user_startup_folder.join("Tool.lnk"), b"x").unwrap();
        fs::write(sb.roots.common_startup_folder.join("Common.lnk"), b"x").unwrap();

        let power = test_power();
        let snapshot = load(&sb.roots, &power, &AtomicBool::new(false));
        let app = snapshot
            .startup
            .iter()
            .find(|i| i.name == "App")
            .unwrap()
            .clone();
        assert!(app.enabled);

        let approved_run_path =
            "Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run";
        set_startup_enabled(&sb.roots, &app, false).unwrap();
        assert_eq!(
            read_file_binary(&sb, approved_run_path, "App"),
            Some(startup_approved_bytes(false).to_vec())
        );
        let run_key = open_key(Hive::CurrentUser, &sb.key_path(run_path), KEY_READ).unwrap();
        assert!(read_string_value(&run_key, Some("App")).is_some());

        set_startup_enabled(&sb.roots, &app, true).unwrap();
        assert_eq!(
            read_file_binary(&sb, approved_run_path, "App"),
            Some(startup_approved_bytes(true).to_vec())
        );

        let tool = snapshot
            .startup
            .iter()
            .find(|i| i.name == "Tool.lnk")
            .unwrap()
            .clone();
        let approved_folder_path =
            "Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\StartupFolder";
        set_startup_enabled(&sb.roots, &tool, false).unwrap();
        assert_eq!(
            read_file_binary(&sb, approved_folder_path, "Tool.lnk"),
            Some(startup_approved_bytes(false).to_vec())
        );
        assert!(sb.roots.user_startup_folder.join("Tool.lnk").exists());
        set_startup_enabled(&sb.roots, &tool, true).unwrap();
        assert_eq!(
            read_file_binary(&sb, approved_folder_path, "Tool.lnk"),
            Some(startup_approved_bytes(true).to_vec())
        );

        let common = snapshot
            .startup
            .iter()
            .find(|i| i.name == "Common.lnk")
            .unwrap();
        assert!(!common.editable);
        let err = set_startup_enabled(&sb.roots, common, false).unwrap_err();
        assert!(err.to_lowercase().contains("administrador"));
        assert!(read_file_binary(&sb, approved_folder_path, "Common.lnk").is_none());
        assert!(sb.roots.common_startup_folder.join("Common.lnk").exists());
    }

    #[test]
    fn background_toggles_write_flags_and_reject_invalid_packages() {
        let sb = TestSandbox::new();
        let bg_root = "Microsoft\\Windows\\CurrentVersion\\BackgroundAccessApplications";
        let pkg_path = format!("{bg_root}\\App.One_abc");
        let pkg = create_test_key(&sb.key_path(&pkg_path));
        close_key(pkg);

        assert!(set_background_allowed(&sb.roots, "App.One_abc", false).is_ok());
        assert_eq!(read_file_dword(&sb, &pkg_path, "Disabled"), Some(1));
        assert_eq!(read_file_dword(&sb, &pkg_path, "DisabledByUser"), Some(1));
        let power = test_power();
        let snapshot = load(&sb.roots, &power, &AtomicBool::new(false));
        assert!(!snapshot.background[0].allowed);

        assert!(set_background_allowed(&sb.roots, "App.One_abc", true).is_ok());
        assert_eq!(read_file_dword(&sb, &pkg_path, "Disabled"), Some(0));
        assert_eq!(read_file_dword(&sb, &pkg_path, "DisabledByUser"), Some(0));
        let snapshot = load(&sb.roots, &power, &AtomicBool::new(false));
        assert!(snapshot.background[0].allowed);

        assert!(set_background_global_allowed(&sb.roots, false).is_ok());
        assert_eq!(read_file_dword(&sb, bg_root, "GlobalUserDisabled"), Some(1));
        let snapshot = load(&sb.roots, &power, &AtomicBool::new(false));
        assert!(!snapshot.background_global_allowed);
        assert!(set_background_global_allowed(&sb.roots, true).is_ok());
        assert_eq!(read_file_dword(&sb, bg_root, "GlobalUserDisabled"), Some(0));
        let snapshot = load(&sb.roots, &power, &AtomicBool::new(false));
        assert!(snapshot.background_global_allowed);

        assert!(set_background_allowed(&sb.roots, "NoUnderscore", false).is_err());
        assert!(set_background_allowed(&sb.roots, "Bad\\Name_x", false).is_err());
        assert!(set_background_allowed(&sb.roots, "..\\Evil_x", false).is_err());
    }

    #[test]
    fn fake_power_ops_lists_and_switches_without_touching_host() {
        let power = test_power();
        let schemes = power.list_schemes().unwrap();
        assert_eq!(schemes.len(), 2);
        assert!(schemes[0].active);
        assert_eq!(power.modern_standby().unwrap(), true);
        power
            .set_active_scheme("a1841308-3541-4fab-bc81-f71556f20b4a")
            .unwrap();
        let schemes = power.list_schemes().unwrap();
        assert!(!schemes[0].active);
        assert!(schemes[1].active);
        assert_eq!(
            power.snapshot().set_calls,
            vec!["a1841308-3541-4fab-bc81-f71556f20b4a"]
        );

        let failing = FakePowerOps::new(FakePowerState {
            schemes: schemes.clone(),
            fail_set: true,
            ..Default::default()
        });
        let err = failing
            .set_active_scheme("381b4222-f694-41f0-9685-ff5bb260df2e")
            .unwrap_err();
        assert!(err.contains("Fake set_active_scheme failure"));
        assert!(failing.list_schemes().unwrap()[1].active);

        let failing_list = FakePowerOps::new(FakePowerState {
            fail_list: true,
            ..Default::default()
        });
        let snapshot = load(&sb_roots_for_power_test(), &failing_list, &AtomicBool::new(false));
        assert!(snapshot
            .errors
            .iter()
            .any(|e| e.contains("Energía")));
    }

    fn sb_roots_for_power_test() -> PerfRoots {
        PerfRoots {
            software: "Software\\CCleanerMockTests\\unused_power_only".into(),
            user_startup_folder: PathBuf::from("does-not-exist"),
            common_startup_folder: PathBuf::from("does-not-exist-either"),
        }
    }

    #[test]
    fn guid_roundtrip_and_paths() {
        let guid = parse_guid("381b4222-f694-41f0-9685-ff5bb260df2e").unwrap();
        assert_eq!(guid_string(&guid), "381b4222-f694-41f0-9685-ff5bb260df2e");
        let roots = PerfRoots::production();
        assert_eq!(roots.software, "Software");
        assert!(roots
            .user_startup_folder
            .ends_with(Path::new("Microsoft\\Windows\\Start Menu\\Programs\\Startup")));
    }
}
