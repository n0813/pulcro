//! Real HKCU registry cleaner engine: conservative read-only scan, mandatory
//! `.reg` backup and whitelisted value/key deletion.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, WIN32_ERROR,
};
use windows::Win32::System::Registry::{
    HKEY, RegCloseKey, RegDeleteKeyW, RegDeleteTreeW, RegDeleteValueW, RegEnumKeyExW,
    RegEnumValueW, RegOpenKeyExW, RegQueryValueExW, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE,
    REG_DWORD, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
};
use windows::core::{PCWSTR, PWSTR};

use crate::clean_engine::EngineRoots;
use crate::model::{RegistryIssue, RegistryOutcome, RegistryTarget};

// ---------------------------------------------------------------------------
// Catalog
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegistryRule {
    pub id: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    pub default_checked: bool,
    pub warning: Option<&'static str>,
}

const UNINSTALL_WARNING: &str =
    "Revisa esta entrada antes de corregirla: podría pertenecer a un programa movido manualmente.";

const RULES: &[RegistryRule] = &[
    RegistryRule {
        id: "startup-obsolete",
        category: "Entradas de inicio obsoletas",
        description: "Valores Run/RunOnce de usuario cuyo ejecutable directo ya no existe.",
        default_checked: true,
        warning: None,
    },
    RegistryRule {
        id: "app-paths-invalid",
        category: "Rutas de aplicaciones inválidas",
        description: "Subclaves App Paths de usuario cuyo ejecutable predeterminado ya no existe.",
        default_checked: true,
        warning: None,
    },
    RegistryRule {
        id: "muicache-obsolete",
        category: "Caché de MUI obsoleta",
        description: "Entradas MuiCache de usuario que apuntan a aplicaciones inexistentes.",
        default_checked: true,
        warning: None,
    },
    RegistryRule {
        id: "uninstall-missing",
        category: "Aplicaciones faltantes",
        description: "Entradas Uninstall de usuario cuya instalación y desinstalador ya no existen.",
        default_checked: false,
        warning: Some(UNINSTALL_WARNING),
    },
];

pub fn all_rules() -> &'static [RegistryRule] {
    RULES
}

fn rule_by_id(id: &str) -> &'static RegistryRule {
    RULES
        .iter()
        .find(|r| r.id == id)
        .expect("unknown registry rule")
}

// ---------------------------------------------------------------------------
// Roots (production or injected sandbox)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct RegistryRoots {
    pub software: String,
    pub backup_dir: PathBuf,
}

impl RegistryRoots {
    pub fn production() -> Self {
        let local = EngineRoots::real().local_appdata;
        Self {
            software: "Software".to_string(),
            backup_dir: local.join("Pulcro").join("registry-backups"),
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
}

const RUN_SUFFIX: &str = "Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_ONCE_SUFFIX: &str = "Microsoft\\Windows\\CurrentVersion\\RunOnce";
const APP_PATHS_SUFFIX: &str = "Microsoft\\Windows\\CurrentVersion\\App Paths";
const UNINSTALL_SUFFIX: &str = "Microsoft\\Windows\\CurrentVersion\\Uninstall";
const MUI_SUFFIX: &str = "Classes\\Local Settings\\Software\\Microsoft\\Windows\\Shell\\MuiCache";

// ---------------------------------------------------------------------------
// Win32 registry helpers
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

fn open_key(path: &str, access: windows::Win32::System::Registry::REG_SAM_FLAGS) -> Result<RegKey, WIN32_ERROR> {
    let wide = wide_null(path);
    let mut raw = HKEY(std::ptr::null_mut());
    let err = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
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
                    if let Some(value) = std::env::var(&name).ok() {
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

fn parse_executable_path(command: &str) -> Option<PathBuf> {
    let expanded = expand_env(command.trim());
    if expanded.is_empty() {
        return None;
    }
    let raw = if let Some(rest) = expanded.trim_start().strip_prefix('"') {
        let end = rest.find('"')?;
        rest[..end].to_string()
    } else {
        let trimmed = expanded.trim();
        let full = Path::new(trimmed);
        if full.is_absolute() && full.exists() {
            trimmed.to_string()
        } else {
            // Legacy unquoted paths with spaces: prefer an existing prefix before arguments.
            let mut existing_prefix = None;
            for (idx, ch) in trimmed.char_indices() {
                if ch.is_whitespace() {
                    let prefix = Path::new(&trimmed[..idx]);
                    if prefix.is_absolute() && prefix.exists() {
                        existing_prefix = Some(trimmed[..idx].to_string());
                        break;
                    }
                }
            }
            existing_prefix
                .unwrap_or_else(|| trimmed.split_whitespace().next().unwrap_or("").to_string())
        }
    };
    if raw.is_empty() {
        return None;
    }
    let path = PathBuf::from(raw);
    if !path.is_absolute() {
        return None;
    }
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        let lower = name.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "rundll32.exe"
                | "cmd.exe"
                | "powershell.exe"
                | "pwsh.exe"
                | "wscript.exe"
                | "cscript.exe"
                | "msiexec.exe"
        ) {
            return None;
        }
    }
    Some(path)
}

fn muicache_path_from_value_name(value_name: &str) -> Option<PathBuf> {
    const SUFFIXES: [&str; 2] = [".friendlyappname", ".applicationcompany"];
    let lower = value_name.to_ascii_lowercase();
    for suffix in SUFFIXES {
        if lower.ends_with(suffix) {
            let prefix = &value_name[..value_name.len() - suffix.len()];
            let expanded = expand_env(prefix);
            let path = PathBuf::from(expanded);
            if path.is_absolute() {
                return Some(path);
            }
        }
    }
    None
}

fn make_issue(
    rule_id: &str,
    key_path: String,
    target: RegistryTarget,
    problem: String,
) -> RegistryIssue {
    let rule = rule_by_id(rule_id);
    let id = match &target {
        RegistryTarget::Key => format!("HKCU\\{key_path}"),
        RegistryTarget::Value { name } => format!("HKCU\\{key_path}|{name}"),
    };
    RegistryIssue {
        id,
        category: rule.category,
        key_path,
        target,
        problem,
        warning: rule.warning,
        checked: rule.default_checked,
        outcome: None,
    }
}

// ---------------------------------------------------------------------------
// Scan (read-only)
// ---------------------------------------------------------------------------

struct ScanErrors(Option<String>);

impl ScanErrors {
    fn push(&mut self, msg: String) {
        if self.0.is_none() {
            self.0 = Some(msg);
        }
    }
}

fn scan_startup(
    roots: &RegistryRoots,
    cancel: &AtomicBool,
    errors: &mut ScanErrors,
) -> Vec<RegistryIssue> {
    let mut found = Vec::new();
    for suffix in [RUN_SUFFIX, RUN_ONCE_SUFFIX] {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let key_path = roots.key(suffix);
        let key = match open_key(&key_path, KEY_READ) {
            Ok(key) => key,
            Err(err) if err.0 == ERROR_FILE_NOT_FOUND.0 => continue,
            Err(err) => {
                errors.push(format!("{key_path}: {}", win32_error(err)));
                continue;
            }
        };
        let values = match enum_values(&key) {
            Ok(values) => values,
            Err(err) => {
                errors.push(format!("{key_path}: {}", win32_error(err)));
                continue;
            }
        };
        for (name, vtype) in values {
            if cancel.load(Ordering::Relaxed) {
                return found;
            }
            if name.is_empty() || (vtype != REG_SZ && vtype != REG_EXPAND_SZ) {
                continue;
            }
            let Some(raw) = read_string_value(&key, Some(&name)) else {
                continue;
            };
            let Some(exe) = parse_executable_path(&raw) else {
                continue;
            };
            if !exe.exists() {
                found.push(make_issue(
                    "startup-obsolete",
                    key_path.clone(),
                    RegistryTarget::Value { name },
                    format!("El ejecutable ya no existe: {}", exe.display()),
                ));
            }
        }
    }
    found
}

fn scan_app_paths(
    roots: &RegistryRoots,
    cancel: &AtomicBool,
    errors: &mut ScanErrors,
) -> Vec<RegistryIssue> {
    let mut found = Vec::new();
    let base = roots.key(APP_PATHS_SUFFIX);
    let key = match open_key(&base, KEY_READ) {
        Ok(key) => key,
        Err(err) if err.0 == ERROR_FILE_NOT_FOUND.0 => return found,
        Err(err) => {
            errors.push(format!("{base}: {}", win32_error(err)));
            return found;
        }
    };
    let subkeys = match enum_subkeys(&key) {
        Ok(subkeys) => subkeys,
        Err(err) => {
            errors.push(format!("{base}: {}", win32_error(err)));
            return found;
        }
    };
    for subkey in subkeys {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let key_path = format!("{base}\\{subkey}");
        let sub = match open_key(&key_path, KEY_READ) {
            Ok(sub) => sub,
            Err(err) if err.0 == ERROR_FILE_NOT_FOUND.0 => continue,
            Err(err) => {
                errors.push(format!("{key_path}: {}", win32_error(err)));
                continue;
            }
        };
        let Some(raw) = read_string_value(&sub, None) else {
            continue;
        };
        let expanded = expand_env(raw.trim());
        if expanded.is_empty() {
            continue;
        }
        let exe = PathBuf::from(expanded);
        if exe.is_absolute() && !exe.exists() {
            found.push(make_issue(
                "app-paths-invalid",
                key_path,
                RegistryTarget::Key,
                format!("El ejecutable predeterminado ya no existe: {}", exe.display()),
            ));
        }
    }
    found
}

fn scan_muicache(
    roots: &RegistryRoots,
    cancel: &AtomicBool,
    errors: &mut ScanErrors,
) -> Vec<RegistryIssue> {
    let mut found = Vec::new();
    let key_path = roots.key(MUI_SUFFIX);
    let key = match open_key(&key_path, KEY_READ) {
        Ok(key) => key,
        Err(err) if err.0 == ERROR_FILE_NOT_FOUND.0 => return found,
        Err(err) => {
            errors.push(format!("{key_path}: {}", win32_error(err)));
            return found;
        }
    };
    let values = match enum_values(&key) {
        Ok(values) => values,
        Err(err) => {
            errors.push(format!("{key_path}: {}", win32_error(err)));
            return found;
        }
    };
    for (name, vtype) in values {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if vtype != REG_SZ && vtype != REG_EXPAND_SZ {
            continue;
        }
        let Some(path) = muicache_path_from_value_name(&name) else {
            continue;
        };
        if !path.exists() {
            found.push(make_issue(
                "muicache-obsolete",
                key_path.clone(),
                RegistryTarget::Value { name },
                format!("La aplicación referenciada ya no existe: {}", path.display()),
            ));
        }
    }
    found
}

fn scan_uninstall(
    roots: &RegistryRoots,
    cancel: &AtomicBool,
    errors: &mut ScanErrors,
) -> Vec<RegistryIssue> {
    let mut found = Vec::new();
    let base = roots.key(UNINSTALL_SUFFIX);
    let key = match open_key(&base, KEY_READ) {
        Ok(key) => key,
        Err(err) if err.0 == ERROR_FILE_NOT_FOUND.0 => return found,
        Err(err) => {
            errors.push(format!("{base}: {}", win32_error(err)));
            return found;
        }
    };
    let subkeys = match enum_subkeys(&key) {
        Ok(subkeys) => subkeys,
        Err(err) => {
            errors.push(format!("{base}: {}", win32_error(err)));
            return found;
        }
    };
    for subkey in subkeys {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let key_path = format!("{base}\\{subkey}");
        let sub = match open_key(&key_path, KEY_READ) {
            Ok(sub) => sub,
            Err(err) if err.0 == ERROR_FILE_NOT_FOUND.0 => continue,
            Err(err) => {
                errors.push(format!("{key_path}: {}", win32_error(err)));
                continue;
            }
        };
        if read_dword_value(&sub, "SystemComponent") == Some(1)
            || read_dword_value(&sub, "WindowsInstaller") == Some(1)
        {
            continue;
        }
        if let Some(parent_key) = read_string_value(&sub, Some("ParentKeyName")) {
            if !parent_key.trim().is_empty() {
                continue;
            }
        }
        if let Some(uninstall_raw) = read_string_value(&sub, Some("UninstallString")) {
            if uninstall_raw.to_ascii_lowercase().contains("msiexec") {
                continue;
            }
        }
        let Some(install_raw) = read_string_value(&sub, Some("InstallLocation")) else {
            continue;
        };
        let install_trimmed = install_raw.trim();
        if install_trimmed.is_empty() {
            continue;
        }
        let install_path = PathBuf::from(expand_env(install_trimmed));
        if !install_path.is_absolute() || install_path.exists() {
            continue;
        }
        let uninstall_missing = match read_string_value(&sub, Some("UninstallString")) {
            None => true,
            Some(raw) if raw.trim().is_empty() => true,
            Some(raw) => match parse_executable_path(&raw) {
                Some(exe) => !exe.exists(),
                None => false,
            },
        };
        if uninstall_missing {
            found.push(make_issue(
                "uninstall-missing",
                key_path,
                RegistryTarget::Key,
                format!(
                    "La instalación ya no existe: {}",
                    install_path.display()
                ),
            ));
        }
    }
    found
}

pub fn scan(
    roots: &RegistryRoots,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u8),
) -> (Vec<RegistryIssue>, Option<String>) {
    let mut errors = ScanErrors(None);
    let mut issues = Vec::new();
    progress(0);
    let scanners: [fn(&RegistryRoots, &AtomicBool, &mut ScanErrors) -> Vec<RegistryIssue>; 4] = [
        scan_startup,
        scan_app_paths,
        scan_muicache,
        scan_uninstall,
    ];
    for (i, scanner) in scanners.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        issues.extend(scanner(roots, cancel, &mut errors));
        progress((((i + 1) * 100) / scanners.len()) as u8);
        if cancel.load(Ordering::Relaxed) {
            break;
        }
    }
    (issues, errors.0)
}

// ---------------------------------------------------------------------------
// Backup
// ---------------------------------------------------------------------------

fn reg_exe_path() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:\\Windows"))
        .join("System32")
        .join("reg.exe")
}

fn decode_reg_file(bytes: &[u8]) -> Result<String, String> {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let data = &bytes[2..];
        if data.len() % 2 != 0 {
            return Err("archivo .reg UTF-16 impar".to_string());
        }
        let units: Vec<u16> = data
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16(&units).map_err(|e| format!("archivo .reg inválido: {e}"))
    } else {
        String::from_utf8(bytes.to_vec()).map_err(|e| format!("archivo .reg inválido: {e}"))
    }
}

fn extract_reg_body(text: &str) -> Result<String, String> {
    let mut lines = text.lines();
    let first = lines
        .find(|line| !line.trim().is_empty())
        .ok_or_else(|| "archivo .reg vacío".to_string())?;
    if !first.starts_with("Windows Registry Editor Version 5.00") && !first.starts_with("REGEDIT4") {
        return Err(format!("cabecera .reg inesperada: {first}"));
    }
    Ok(lines.collect::<Vec<_>>().join("\r\n"))
}

fn encode_utf16le_reg(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + text.len() * 2);
    out.extend_from_slice(&[0xFF, 0xFE]);
    for unit in text.encode_utf16() {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out
}

static BACKUP_COUNTER: AtomicUsize = AtomicUsize::new(0);

fn unique_backup_path(backup_dir: &Path) -> PathBuf {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    loop {
        let n = BACKUP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = backup_dir.join(format!("registry-backup-{millis}-{n}.reg"));
        if !path.exists() {
            return path;
        }
    }
}

fn create_backup(
    roots: &RegistryRoots,
    keys: &[String],
    progress: &mut dyn FnMut(u8),
) -> Result<String, String> {
    fs::create_dir_all(&roots.backup_dir).map_err(|e| {
        format!(
            "no se pudo crear el directorio de copias {}: {e}",
            roots.backup_dir.display()
        )
    })?;
    let backup_path = unique_backup_path(&roots.backup_dir);
    let reg_exe = reg_exe_path();
    let mut temp_files = Vec::new();
    let mut bodies = Vec::new();
    let cleanup = |temps: &[PathBuf], backup: &Path| {
        for t in temps {
            let _ = fs::remove_file(t);
        }
        let _ = fs::remove_file(backup);
    };

    for (i, key_path) in keys.iter().enumerate() {
        let temp_path = roots
            .backup_dir
            .join(format!(".export-{}-{i}.reg", std::process::id()));
        let _ = fs::remove_file(&temp_path);
        let hkcu_key = format!("HKCU\\{key_path}");
        let output = match Command::new(&reg_exe)
            .arg("export")
            .arg(&hkcu_key)
            .arg(&temp_path)
            .arg("/y")
            .output()
        {
            Ok(output) => output,
            Err(e) => {
                cleanup(&temp_files, &backup_path);
                return Err(format!("no se pudo ejecutar reg.exe export: {e}"));
            }
        };
        temp_files.push(temp_path.clone());
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
            cleanup(&temp_files, &backup_path);
            return Err(format!(
                "reg.exe export falló para HKCU\\{key_path}: {} {}",
                stderr, stdout
            )
            .trim()
            .to_string());
        }
        let bytes = match fs::read(&temp_path) {
            Ok(bytes) => bytes,
            Err(e) => {
                cleanup(&temp_files, &backup_path);
                return Err(format!("no se pudo leer la exportación temporal: {e}"));
            }
        };
        if bytes.is_empty() {
            cleanup(&temp_files, &backup_path);
            return Err(format!("la exportación de HKCU\\{key_path} está vacía"));
        }
        let text = match decode_reg_file(&bytes) {
            Ok(text) => text,
            Err(e) => {
                cleanup(&temp_files, &backup_path);
                return Err(e);
            }
        };
        let body = match extract_reg_body(&text) {
            Ok(body) => body,
            Err(e) => {
                cleanup(&temp_files, &backup_path);
                return Err(format!("{e} (HKCU\\{key_path})"));
            }
        };
        bodies.push(body);
        if !keys.is_empty() {
            progress((((i + 1) * 30) / keys.len()) as u8);
        }
    }

    let mut merged = String::from("Windows Registry Editor Version 5.00\r\n\r\n");
    for body in bodies {
        let trimmed = body.trim_matches(|c| c == '\r' || c == '\n');
        if !trimmed.is_empty() {
            merged.push_str(trimmed);
            merged.push_str("\r\n\r\n");
        }
    }
    let encoded = encode_utf16le_reg(&merged);
    if let Err(e) = fs::write(&backup_path, encoded) {
        cleanup(&temp_files, &backup_path);
        return Err(format!(
            "no se pudo escribir la copia de seguridad {}: {e}",
            backup_path.display()
        ));
    }
    for temp in temp_files {
        let _ = fs::remove_file(temp);
    }
    match fs::metadata(&backup_path) {
        Ok(meta) if meta.len() > 0 => Ok(backup_path.to_string_lossy().into_owned()),
        _ => {
            cleanup(&[], &backup_path);
            Err("la copia de seguridad quedó vacía o no se creó".to_string())
        }
    }
}

// ---------------------------------------------------------------------------
// Fix (real deletion)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct FixResult {
    pub backup_path: Option<String>,
    pub outcomes: Vec<(String, RegistryOutcome)>,
    pub canceled: bool,
    pub fatal_error: Option<String>,
}

fn valid_key_path(roots: &RegistryRoots, key_path: &str) -> bool {
    let base = roots.software.trim_end_matches('\\');
    if key_path.is_empty() || key_path.contains("..") {
        return false;
    }
    key_path == base
        || key_path
            .strip_prefix(base)
            .map(|rest| rest.starts_with('\\'))
            .unwrap_or(false)
        && !key_path[base.len() + 1..].is_empty()
}

fn delete_value_target(key_path: &str, name: &str) -> Result<(), String> {
    let key = open_key(key_path, KEY_SET_VALUE).map_err(win32_error)?;
    let wide_name = wide_null(name);
    let err = unsafe { RegDeleteValueW(key.0, PCWSTR(wide_name.as_ptr())) };
    if err.0 == ERROR_SUCCESS.0 {
        Ok(())
    } else {
        Err(win32_error(err))
    }
}

fn delete_key_target(key_path: &str) -> Result<(), String> {
    let wide = wide_null(key_path);
    let tree_err = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(wide.as_ptr())) };
    if tree_err.0 != ERROR_SUCCESS.0 {
        return Err(win32_error(tree_err));
    }
    let key_err = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(wide.as_ptr())) };
    if key_err.0 == ERROR_SUCCESS.0 || key_err.0 == ERROR_FILE_NOT_FOUND.0 {
        Ok(())
    } else {
        Err(win32_error(key_err))
    }
}

fn delete_issue(roots: &RegistryRoots, issue: &RegistryIssue) -> RegistryOutcome {
    if !valid_key_path(roots, &issue.key_path) {
        return RegistryOutcome {
            fixed: false,
            error: Some(format!(
                "Ruta fuera de la raíz permitida: {}",
                issue.key_path
            )),
        };
    }
    let result = match &issue.target {
        RegistryTarget::Value { name } => delete_value_target(&issue.key_path, name),
        RegistryTarget::Key => delete_key_target(&issue.key_path),
    };
    match result {
        Ok(()) => RegistryOutcome {
            fixed: true,
            error: None,
        },
        Err(e) => RegistryOutcome {
            fixed: false,
            error: Some(e),
        },
    }
}

pub fn fix(
    roots: &RegistryRoots,
    selected: &[RegistryIssue],
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u8),
) -> FixResult {
    let mut result = FixResult::default();
    if selected.is_empty() {
        return result;
    }
    progress(0);

    let mut backup_keys: Vec<String> = Vec::new();
    for issue in selected {
        if !valid_key_path(roots, &issue.key_path) {
            result.fatal_error = Some(format!(
                "Ruta fuera de la raíz permitida: {}",
                issue.key_path
            ));
            return result;
        }
        if !backup_keys.contains(&issue.key_path) {
            backup_keys.push(issue.key_path.clone());
        }
    }

    match create_backup(roots, &backup_keys, progress) {
        Ok(path) => result.backup_path = Some(path),
        Err(e) => {
            result.fatal_error = Some(format!("Copia de seguridad fallida: {e}"));
            return result;
        }
    }

    if cancel.load(Ordering::Relaxed) {
        result.canceled = true;
        return result;
    }

    let total = selected.len();
    for (i, issue) in selected.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            result.canceled = true;
            break;
        }
        let outcome = delete_issue(roots, issue);
        result.outcomes.push((issue.id.clone(), outcome));
        if total > 0 {
            progress((30 + (((i + 1) * 70) / total)) as u8);
        }
    }
    result
}

// ---------------------------------------------------------------------------
// Tests (isolated HKCU test subtree + temp backup dir)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::{
        RegCreateKeyExW, RegSetValueExW, KEY_ALL_ACCESS, REG_CREATE_KEY_DISPOSITION,
        REG_OPTION_NON_VOLATILE,
    };

    static TEST_COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn test_key_path(sandbox: &TestSandbox, suffix: &str) -> String {
        if suffix.is_empty() {
            sandbox.software.clone()
        } else {
            format!("{}\\{suffix}", sandbox.software)
        }
    }

    fn create_test_key(sandbox: &TestSandbox, suffix: &str) -> HKEY {
        // Create intermediate components one by one so the full test subtree exists.
        let full = test_key_path(sandbox, suffix);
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

    fn close_test_key(key: HKEY) {
        unsafe {
            let _ = RegCloseKey(key);
        }
    }

    fn set_test_string(key: HKEY, name: &str, value: &str) {
        let name_wide = wide_null(name);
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

    fn set_test_dword(key: HKEY, name: &str, value: u32) {
        let name_wide = wide_null(name);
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
        let wide = wide_null(path);
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(wide.as_ptr()));
            let _ = RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(wide.as_ptr()));
        }
    }

    struct TestSandbox {
        software: String,
        backup_dir: PathBuf,
    }

    impl TestSandbox {
        fn new() -> Self {
            let n = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let software = format!(
                "Software\\CCleanerMockTests\\{}_{}_{}",
                std::process::id(),
                n,
                nanos
            );
            let backup_dir = std::env::temp_dir().join(format!(
                "ccleaner_registry_test_{}_{}_{}",
                std::process::id(),
                n,
                nanos
            ));
            fs::create_dir_all(&backup_dir).unwrap();
            let sandbox = Self {
                software,
                backup_dir,
            };
            let root_key = create_test_key(&sandbox, "");
            close_test_key(root_key);
            sandbox
        }

        fn roots(&self) -> RegistryRoots {
            RegistryRoots {
                software: self.software.clone(),
                backup_dir: self.backup_dir.clone(),
            }
        }

        fn create_key(&self, suffix: &str) -> HKEY {
            create_test_key(self, suffix)
        }

        fn existing_file(&self, name: &str) -> PathBuf {
            let path = self.backup_dir.join(name);
            fs::write(&path, b"x").unwrap();
            path
        }
    }

    impl Drop for TestSandbox {
        fn drop(&mut self) {
            remove_test_tree(&self.software);
            let _ = fs::remove_dir_all(&self.backup_dir);
        }
    }

    #[test]
    fn catalog_has_four_real_conservative_rules() {
        let rules = all_rules();
        assert_eq!(rules.len(), 4);
        let categories: std::collections::HashSet<_> = rules.iter().map(|r| r.category).collect();
        assert_eq!(categories.len(), 4);
        let uninstall = rules.iter().find(|r| r.id == "uninstall-missing").unwrap();
        assert!(!uninstall.default_checked);
        assert!(uninstall.warning.is_some());
        for id in [
            "startup-obsolete",
            "app-paths-invalid",
            "muicache-obsolete",
        ] {
            let rule = rules.iter().find(|r| r.id == id).unwrap();
            assert!(rule.default_checked);
            assert!(rule.warning.is_none());
        }
    }

    #[test]
    fn parse_executable_path_handles_quotes_and_indirect_commands() {
        let exe = std::env::temp_dir().join("ccleaner_parse_demo.exe");
        let quoted = format!("\"{}\" --flag", exe.display());
        assert_eq!(parse_executable_path(&quoted), Some(exe.clone()));
        assert_eq!(
            parse_executable_path(&format!("{} --flag", exe.display())),
            Some(exe)
        );
        assert_eq!(parse_executable_path("rundll32.exe shell32.dll,Control_RunDLL"), None);
        assert_eq!(parse_executable_path("notepad.exe"), None);
        assert_eq!(parse_executable_path(""), None);
        assert_eq!(
            muicache_path_from_value_name("not-a-path.FriendlyAppName"),
            None
        );
    }

    #[test]
    fn scan_detects_only_obsolete_entries_in_sandbox() {
        let sb = TestSandbox::new();
        let roots = sb.roots();
        let existing = sb.existing_file("existing_app.exe");
        let missing = sb.backup_dir.join("missing_app.exe");
        let missing_run_once = sb.backup_dir.join("missing_run_once.exe");

        let run = sb.create_key(RUN_SUFFIX);
        set_test_string(run, "Good", &format!("\"{}\" --arg", existing.display()));
        set_test_string(run, "Missing", &format!("\"{}\" --flag", missing.display()));
        set_test_string(run, "Indirect", "rundll32.exe shell32.dll,Control_RunDLL");
        set_test_string(run, "Relative", "notepad.exe");
        close_test_key(run);

        let run_once = sb.create_key(RUN_ONCE_SUFFIX);
        set_test_string(
            run_once,
            "MissingOnce",
            &format!("\"{}\"", missing_run_once.display()),
        );
        close_test_key(run_once);

        let app_paths = sb.create_key(APP_PATHS_SUFFIX);
        let good_app = sb.create_key(&format!("{}\\Good.exe", APP_PATHS_SUFFIX));
        set_test_string(good_app, "", &existing.display().to_string());
        close_test_key(good_app);
        let bad_app = sb.create_key(&format!("{}\\Bad.exe", APP_PATHS_SUFFIX));
        set_test_string(bad_app, "", &missing.display().to_string());
        close_test_key(bad_app);
        let empty_app = sb.create_key(&format!("{}\\Empty.exe", APP_PATHS_SUFFIX));
        close_test_key(empty_app);
        close_test_key(app_paths);

        let mui = sb.create_key(MUI_SUFFIX);
        set_test_string(
            mui,
            &format!("{}.FriendlyAppName", existing.display()),
            "Existing",
        );
        set_test_string(
            mui,
            &format!("{}.FriendlyAppName", missing.display()),
            "Missing Friendly",
        );
        set_test_string(
            mui,
            &format!("{}.ApplicationCompany", missing.display()),
            "Missing Co",
        );
        set_test_string(mui, "SomeNonPath.FriendlyAppName", "No path");
        close_test_key(mui);

        let existing_dir = sb.backup_dir.join("installed_program");
        fs::create_dir_all(&existing_dir).unwrap();
        let installed_exe = existing_dir.join("uninstall.exe");
        fs::write(&installed_exe, b"x").unwrap();
        let missing_dir = sb.backup_dir.join("missing_install");
        let missing_uninstaller = missing_dir.join("uninstall.exe");

        let uninstall_base = sb.create_key(UNINSTALL_SUFFIX);
        let ok = sb.create_key(&format!("{}\\Installed", UNINSTALL_SUFFIX));
        set_test_string(ok, "InstallLocation", &existing_dir.display().to_string());
        set_test_string(
            ok,
            "UninstallString",
            &format!("\"{}\"", installed_exe.display()),
        );
        close_test_key(ok);

        let missing_un = sb.create_key(&format!("{}\\MissingApp", UNINSTALL_SUFFIX));
        set_test_string(
            missing_un,
            "InstallLocation",
            &missing_dir.display().to_string(),
        );
        set_test_string(
            missing_un,
            "UninstallString",
            &format!("\"{}\"", missing_uninstaller.display()),
        );
        close_test_key(missing_un);

        let no_un = sb.create_key(&format!("{}\\NoUninstall", UNINSTALL_SUFFIX));
        set_test_string(
            no_un,
            "InstallLocation",
            &missing_dir.display().to_string(),
        );
        close_test_key(no_un);

        let msi = sb.create_key(&format!("{}\\MsiApp", UNINSTALL_SUFFIX));
        set_test_dword(msi, "WindowsInstaller", 1);
        set_test_string(
            msi,
            "InstallLocation",
            &missing_dir.display().to_string(),
        );
        close_test_key(msi);

        let system = sb.create_key(&format!("{}\\SystemApp", UNINSTALL_SUFFIX));
        set_test_dword(system, "SystemComponent", 1);
        set_test_string(
            system,
            "InstallLocation",
            &missing_dir.display().to_string(),
        );
        close_test_key(system);

        let parent = sb.create_key(&format!("{}\\Parented", UNINSTALL_SUFFIX));
        set_test_string(parent, "ParentKeyName", "Parent");
        set_test_string(
            parent,
            "InstallLocation",
            &missing_dir.display().to_string(),
        );
        close_test_key(parent);

        let msi_exec = sb.create_key(&format!("{}\\MsiExecApp", UNINSTALL_SUFFIX));
        set_test_string(
            msi_exec,
            "InstallLocation",
            &missing_dir.display().to_string(),
        );
        set_test_string(msi_exec, "UninstallString", "MsiExec.exe /X{1234}");
        close_test_key(msi_exec);
        close_test_key(uninstall_base);

        let cancel = AtomicBool::new(false);
        let mut progress = Vec::new();
        let (issues, error) = scan(&roots, &cancel, &mut |p| progress.push(p));
        assert_eq!(error, None);
        assert_eq!(progress.last().copied(), Some(100));

        let startup: Vec<_> = issues
            .iter()
            .filter(|i| i.category == "Entradas de inicio obsoletas")
            .collect();
        assert_eq!(startup.len(), 2);
        assert!(startup.iter().all(|i| matches!(i.target, RegistryTarget::Value { .. })));
        assert!(startup.iter().all(|i| i.checked));
        let names: Vec<_> = startup
            .iter()
            .map(|i| match &i.target {
                RegistryTarget::Value { name } => name.as_str(),
                _ => "",
            })
            .collect();
        assert!(names.contains(&"Missing"));
        assert!(names.contains(&"MissingOnce"));

        let apps: Vec<_> = issues
            .iter()
            .filter(|i| i.category == "Rutas de aplicaciones inválidas")
            .collect();
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].target, RegistryTarget::Key);
        assert!(apps[0].key_path.ends_with("\\Bad.exe"));

        let mui_issues: Vec<_> = issues
            .iter()
            .filter(|i| i.category == "Caché de MUI obsoleta")
            .collect();
        assert_eq!(mui_issues.len(), 2);
        assert!(mui_issues.iter().all(|i| matches!(i.target, RegistryTarget::Value { .. })));

        let uninstall: Vec<_> = issues
            .iter()
            .filter(|i| i.category == "Aplicaciones faltantes")
            .collect();
        assert_eq!(uninstall.len(), 2);
        assert!(uninstall.iter().all(|i| !i.checked));
        assert!(uninstall.iter().all(|i| i.warning.is_some()));
        assert!(uninstall
            .iter()
            .any(|i| i.key_path.ends_with("\\MissingApp")));
        assert!(uninstall
            .iter()
            .any(|i| i.key_path.ends_with("\\NoUninstall")));

        // Scan must be read-only.
        let run_key = open_key(&test_key_path(&sb, RUN_SUFFIX), KEY_READ).unwrap();
        assert_eq!(
            read_string_value(&run_key, Some("Missing")).as_deref(),
            Some(format!("\"{}\" --flag", missing.display()).as_str())
        );
        assert!(open_key(&test_key_path(&sb, &format!("{APP_PATHS_SUFFIX}\\Bad.exe")), KEY_READ).is_ok());
        assert!(open_key(&test_key_path(&sb, &format!("{UNINSTALL_SUFFIX}\\MissingApp")), KEY_READ).is_ok());
    }

    #[test]
    fn scan_missing_keys_is_empty_and_does_not_create_keys() {
        let sb = TestSandbox::new();
        let cancel = AtomicBool::new(false);
        let (issues, error) = scan(&sb.roots(), &cancel, &mut |_| {});
        assert!(issues.is_empty());
        assert_eq!(error, None);
        assert!(open_key(&test_key_path(&sb, RUN_SUFFIX), KEY_READ).is_err());
        assert!(open_key(&test_key_path(&sb, APP_PATHS_SUFFIX), KEY_READ).is_err());
    }

    #[test]
    fn fix_creates_merged_backup_restores_and_deletes_only_selected() {
        let sb = TestSandbox::new();
        let roots = sb.roots();
        let existing = sb.existing_file("existing_app.exe");
        let missing_a = sb.backup_dir.join("missing_a.exe");
        let missing_b = sb.backup_dir.join("missing_b.exe");
        let missing_bad_app = sb.backup_dir.join("missing_bad_app.exe");

        let run = sb.create_key(RUN_SUFFIX);
        set_test_string(run, "Good", &format!("\"{}\"", existing.display()));
        set_test_string(run, "MissingA", &format!("\"{}\"", missing_a.display()));
        set_test_string(run, "MissingB", &format!("\"{}\"", missing_b.display()));
        close_test_key(run);

        let app_paths = sb.create_key(APP_PATHS_SUFFIX);
        let keep_app = sb.create_key(&format!("{}\\Keep.exe", APP_PATHS_SUFFIX));
        set_test_string(keep_app, "", &existing.display().to_string());
        close_test_key(keep_app);
        let bad_app = sb.create_key(&format!("{}\\Bad.exe", APP_PATHS_SUFFIX));
        set_test_string(bad_app, "", &missing_bad_app.display().to_string());
        close_test_key(bad_app);
        close_test_key(app_paths);

        let cancel = AtomicBool::new(false);
        let (issues, error) = scan(&roots, &cancel, &mut |_| {});
        assert_eq!(error, None);
        assert_eq!(issues.len(), 3);
        let selected: Vec<RegistryIssue> = issues
            .iter()
            .filter(|i| match &i.target {
                RegistryTarget::Value { name } => name == "MissingA",
                RegistryTarget::Key => i.key_path.ends_with("\\Bad.exe"),
            })
            .cloned()
            .collect();
        assert_eq!(selected.len(), 2);

        let mut progress = Vec::new();
        let result = fix(&roots, &selected, &cancel, &mut |p| progress.push(p));
        assert_eq!(result.fatal_error, None);
        assert!(!result.canceled);
        assert_eq!(result.outcomes.len(), 2);
        assert!(
            result.outcomes.iter().all(|(_, o)| o.fixed),
            "unexpected errors: {:?}",
            result.outcomes
        );
        let backup = result.backup_path.expect("backup path");
        assert!(Path::new(&backup).exists());
        assert_eq!(progress.last().copied(), Some(100));

        let backup_text = decode_reg_file(&fs::read(&backup).unwrap()).unwrap();
        assert!(backup_text.starts_with("Windows Registry Editor Version 5.00"));
        assert!(backup_text.contains("MissingA"));
        assert!(backup_text.contains("Bad.exe"));
        assert!(backup_text.contains("MissingB"));

        let run_key = open_key(&test_key_path(&sb, RUN_SUFFIX), KEY_READ).unwrap();
        assert!(read_string_value(&run_key, Some("MissingA")).is_none());
        assert!(read_string_value(&run_key, Some("MissingB")).is_some());
        assert!(read_string_value(&run_key, Some("Good")).is_some());
        drop(run_key);
        assert!(open_key(&test_key_path(&sb, &format!("{APP_PATHS_SUFFIX}\\Bad.exe")), KEY_READ).is_err());
        assert!(open_key(&test_key_path(&sb, &format!("{APP_PATHS_SUFFIX}\\Keep.exe")), KEY_READ).is_ok());

        // The real .reg file must be importable and restore deleted targets.
        let reg_exe = reg_exe_path();
        let import = Command::new(&reg_exe)
            .arg("import")
            .arg(&backup)
            .output()
            .unwrap();
        assert!(
            import.status.success(),
            "reg import failed: {} {}",
            String::from_utf8_lossy(&import.stdout),
            String::from_utf8_lossy(&import.stderr)
        );
        let run_key = open_key(&test_key_path(&sb, RUN_SUFFIX), KEY_READ).unwrap();
        assert_eq!(
            read_string_value(&run_key, Some("MissingA")).as_deref(),
            Some(format!("\"{}\"", missing_a.display()).as_str())
        );
        assert!(open_key(&test_key_path(&sb, &format!("{APP_PATHS_SUFFIX}\\Bad.exe")), KEY_READ).is_ok());
    }

    #[test]
    fn backup_failure_aborts_without_deleting() {
        let sb = TestSandbox::new();
        let missing = sb.backup_dir.join("missing_backup_target.exe");
        let run = sb.create_key(RUN_SUFFIX);
        set_test_string(run, "Missing", &format!("\"{}\"", missing.display()));
        close_test_key(run);

        let mut roots = sb.roots();
        let cancel = AtomicBool::new(false);
        let (issues, error) = scan(&roots, &cancel, &mut |_| {});
        assert_eq!(error, None);
        assert_eq!(issues.len(), 1);

        // Point backup_dir at a regular file so create_dir_all fails.
        let bad_dir = sb.backup_dir.join("not_a_directory");
        fs::write(&bad_dir, b"file").unwrap();
        roots.backup_dir = bad_dir;

        let result = fix(&roots, &issues, &cancel, &mut |_| {});
        assert!(result.fatal_error.is_some());
        assert!(result.backup_path.is_none());
        assert!(result.outcomes.is_empty());
        let run_key = open_key(&test_key_path(&sb, RUN_SUFFIX), KEY_READ).unwrap();
        assert!(read_string_value(&run_key, Some("Missing")).is_some());
    }

    #[test]
    fn backup_export_failure_aborts_without_deleting() {
        let sb = TestSandbox::new();
        let roots = sb.roots();
        let missing_a = sb.backup_dir.join("missing_a_export.exe");
        let missing_b = sb.backup_dir.join("missing_b_export.exe");

        let run = sb.create_key(RUN_SUFFIX);
        set_test_string(run, "KeepA", &format!("\"{}\"", missing_a.display()));
        close_test_key(run);
        let app_paths = sb.create_key(APP_PATHS_SUFFIX);
        let bad = sb.create_key(&format!("{}\\Gone.exe", APP_PATHS_SUFFIX));
        set_test_string(bad, "", &missing_b.display().to_string());
        close_test_key(bad);
        close_test_key(app_paths);

        let cancel = AtomicBool::new(false);
        let (issues, error) = scan(&roots, &cancel, &mut |_| {});
        assert_eq!(error, None);
        assert_eq!(issues.len(), 2);

        // Remove the key target after scanning so reg.exe export must fail.
        remove_test_tree(&test_key_path(&sb, &format!("{APP_PATHS_SUFFIX}\\Gone.exe")));

        let result = fix(&roots, &issues, &cancel, &mut |_| {});
        assert!(result.fatal_error.is_some());
        assert!(result.backup_path.is_none());
        assert!(result.outcomes.is_empty());
        let run_key = open_key(&test_key_path(&sb, RUN_SUFFIX), KEY_READ).unwrap();
        assert!(read_string_value(&run_key, Some("KeepA")).is_some());
    }

    #[test]
    fn fix_reports_per_item_errors_and_continues() {
        let sb = TestSandbox::new();
        let roots = sb.roots();
        let missing_err = sb.backup_dir.join("missing_err.exe");
        let missing_ok = sb.backup_dir.join("missing_ok.exe");
        let run = sb.create_key(RUN_SUFFIX);
        set_test_string(run, "ErrorValue", &format!("\"{}\"", missing_err.display()));
        set_test_string(run, "OkValue", &format!("\"{}\"", missing_ok.display()));
        close_test_key(run);

        let cancel = AtomicBool::new(false);
        let (issues, error) = scan(&roots, &cancel, &mut |_| {});
        assert_eq!(error, None);
        assert_eq!(issues.len(), 2);

        // Delete one target after scan so its fix fails while the other succeeds.
        let run_key = open_key(
            &test_key_path(&sb, RUN_SUFFIX),
            KEY_ALL_ACCESS,
        )
        .unwrap();
        let wide_name = wide_null("ErrorValue");
        let del_err = unsafe { RegDeleteValueW(run_key.0, PCWSTR(wide_name.as_ptr())) };
        assert_eq!(del_err.0, ERROR_SUCCESS.0);
        drop(run_key);

        let result = fix(&roots, &issues, &cancel, &mut |_| {});
        assert_eq!(result.fatal_error, None);
        assert!(result.backup_path.is_some());
        assert_eq!(result.outcomes.len(), 2);
        let failed: Vec<_> = result.outcomes.iter().filter(|(_, o)| !o.fixed).collect();
        let fixed: Vec<_> = result.outcomes.iter().filter(|(_, o)| o.fixed).collect();
        assert_eq!(failed.len(), 1);
        assert!(failed[0].1.error.is_some());
        assert_eq!(fixed.len(), 1);

        let run_key = open_key(&test_key_path(&sb, RUN_SUFFIX), KEY_READ).unwrap();
        assert!(read_string_value(&run_key, Some("OkValue")).is_none());
    }

    #[test]
    fn fix_cancel_between_targets_preserves_partial_results() {
        let sb = TestSandbox::new();
        let roots = sb.roots();
        let missing_1 = sb.backup_dir.join("cancel_1.exe");
        let missing_2 = sb.backup_dir.join("cancel_2.exe");
        let run = sb.create_key(RUN_SUFFIX);
        set_test_string(run, "Cancel1", &format!("\"{}\"", missing_1.display()));
        set_test_string(run, "Cancel2", &format!("\"{}\"", missing_2.display()));
        close_test_key(run);

        let cancel = AtomicBool::new(false);
        let (issues, error) = scan(&roots, &cancel, &mut |_| {});
        assert_eq!(error, None);
        assert_eq!(issues.len(), 2);

        let result = fix(&roots, &issues, &cancel, &mut |p| {
            if p >= 60 {
                cancel.store(true, Ordering::Relaxed);
            }
        });
        assert_eq!(result.fatal_error, None);
        assert!(result.canceled);
        assert!(result.backup_path.is_some());
        assert_eq!(result.outcomes.len(), 1);
        assert!(result.outcomes[0].1.fixed);

        let run_key = open_key(&test_key_path(&sb, RUN_SUFFIX), KEY_READ).unwrap();
        let remaining = ["Cancel1", "Cancel2"]
            .iter()
            .filter(|name| read_string_value(&run_key, Some(name)).is_some())
            .count();
        assert_eq!(remaining, 1);
    }

    #[test]
    fn scan_can_be_cancelled_before_starting() {
        let sb = TestSandbox::new();
        let missing = sb.backup_dir.join("cancel_scan.exe");
        let run = sb.create_key(RUN_SUFFIX);
        set_test_string(run, "Missing", &format!("\"{}\"", missing.display()));
        close_test_key(run);

        let cancel = AtomicBool::new(false);
        let (issues, error) = scan(&sb.roots(), &cancel, &mut |p| {
            if p == 0 {
                cancel.store(true, Ordering::Relaxed);
            }
        });
        assert!(issues.is_empty());
        assert_eq!(error, None);
    }

    #[test]
    fn registry_fix_rejects_paths_outside_root() {
        let sb = TestSandbox::new();
        let outside = RegistryIssue {
            id: "bad".into(),
            category: "Entradas de inicio obsoletas",
            key_path: "Software\\SomeoneElse\\Run".into(),
            target: RegistryTarget::Key,
            problem: "x".into(),
            warning: None,
            checked: true,
            outcome: None,
        };
        let cancel = AtomicBool::new(false);
        let result = fix(&sb.roots(), &[outside], &cancel, &mut |_| {});
        assert!(result.fatal_error.is_some());
        assert!(result.backup_path.is_none());
        assert!(result.outcomes.is_empty());
    }

}
