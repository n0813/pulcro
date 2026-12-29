//! Real scan/clean engine for the Custom Clean page (user-level rules only).
//!
//! The engine is intentionally independent from GPUI: the UI passes `EngineRoots`,
//! a cancellation flag and progress callback. File deletion is permanent and is
//! restricted to whitelisted rules; reparse points/symlinks are never followed.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(test)]
use std::sync::Mutex;

use crate::model::{CleanOutcome, ScanResult};

// ---------------------------------------------------------------------------
// Catalog types
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RootKind {
    RoamingAppData,
    LocalAppData,
    Temp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PathPattern {
    pub root: RootKind,
    pub segments: &'static [&'static str],
    pub recursive: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CleanAction {
    Delete(&'static [PathPattern]),
    EmptyRecycleBin,
    ClearClipboard,
    FlushDnsCache,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CleanRule {
    pub id: &'static str,
    pub category: &'static str,
    pub name: &'static str,
    pub hint: &'static str,
    pub warning: Option<&'static str>,
    pub default_checked: bool,
    pub action: CleanAction,
}

#[derive(Clone, Debug)]
pub struct EngineRoots {
    pub roaming_appdata: PathBuf,
    pub local_appdata: PathBuf,
    pub temp: PathBuf,
}

impl EngineRoots {
    pub fn real() -> Self {
        Self {
            roaming_appdata: known_folder(&windows::Win32::UI::Shell::FOLDERID_RoamingAppData)
                .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
                .unwrap_or_default(),
            local_appdata: known_folder(&windows::Win32::UI::Shell::FOLDERID_LocalAppData)
                .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
                .unwrap_or_default(),
            temp: std::env::var_os("TEMP")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir),
        }
    }

    pub fn root(&self, kind: RootKind) -> &Path {
        match kind {
            RootKind::RoamingAppData => &self.roaming_appdata,
            RootKind::LocalAppData => &self.local_appdata,
            RootKind::Temp => &self.temp,
        }
    }
}

const COOKIE_WARNING: &str = "Cierra el navegador antes de limpiar. Se cerrarán las sesiones iniciadas en los sitios web.";
const BROWSER_CACHE_HINT: &str = "Caché web del navegador. Cierra el navegador para liberar archivos bloqueados.";
const APP_CACHE_HINT: &str = "Caché de la aplicación. Ciérrala para liberar archivos bloqueados.";

const EDGE_CACHE_PATTERNS: &[PathPattern] = &[
    PathPattern {
        root: RootKind::LocalAppData,
        segments: &["Microsoft", "Edge", "User Data", "*", "Cache", "Cache_Data"],
        recursive: true,
    },
    PathPattern {
        root: RootKind::LocalAppData,
        segments: &["Microsoft", "Edge", "User Data", "*", "Code Cache"],
        recursive: true,
    },
    PathPattern {
        root: RootKind::LocalAppData,
        segments: &["Microsoft", "Edge", "User Data", "*", "GPUCache"],
        recursive: true,
    },
];

const EDGE_COOKIE_PATTERNS: &[PathPattern] = &[
    PathPattern {
        root: RootKind::LocalAppData,
        segments: &["Microsoft", "Edge", "User Data", "*", "Network", "Cookies"],
        recursive: false,
    },
    PathPattern {
        root: RootKind::LocalAppData,
        segments: &["Microsoft", "Edge", "User Data", "*", "Network", "Cookies-journal"],
        recursive: false,
    },
];

const CHROME_CACHE_PATTERNS: &[PathPattern] = &[
    PathPattern {
        root: RootKind::LocalAppData,
        segments: &["Google", "Chrome", "User Data", "*", "Cache", "Cache_Data"],
        recursive: true,
    },
    PathPattern {
        root: RootKind::LocalAppData,
        segments: &["Google", "Chrome", "User Data", "*", "Code Cache"],
        recursive: true,
    },
    PathPattern {
        root: RootKind::LocalAppData,
        segments: &["Google", "Chrome", "User Data", "*", "GPUCache"],
        recursive: true,
    },
];

const CHROME_COOKIE_PATTERNS: &[PathPattern] = &[
    PathPattern {
        root: RootKind::LocalAppData,
        segments: &["Google", "Chrome", "User Data", "*", "Network", "Cookies"],
        recursive: false,
    },
    PathPattern {
        root: RootKind::LocalAppData,
        segments: &["Google", "Chrome", "User Data", "*", "Network", "Cookies-journal"],
        recursive: false,
    },
];

const FIREFOX_CACHE_PATTERNS: &[PathPattern] = &[PathPattern {
    root: RootKind::LocalAppData,
    segments: &["Mozilla", "Firefox", "Profiles", "*", "cache2"],
    recursive: true,
}];

const FIREFOX_COOKIE_PATTERNS: &[PathPattern] = &[PathPattern {
    root: RootKind::RoamingAppData,
    segments: &["Mozilla", "Firefox", "Profiles", "*", "cookies.sqlite*"],
    recursive: false,
}];

const DISCORD_CACHE_PATTERNS: &[PathPattern] = &[
    PathPattern { root: RootKind::RoamingAppData, segments: &["discord", "Cache"], recursive: true },
    PathPattern { root: RootKind::RoamingAppData, segments: &["discord", "Code Cache"], recursive: true },
    PathPattern { root: RootKind::RoamingAppData, segments: &["discord", "GPUCache"], recursive: true },
];

const TEAMS_CACHE_PATTERNS: &[PathPattern] = &[
    PathPattern { root: RootKind::RoamingAppData, segments: &["Microsoft", "Teams", "Cache"], recursive: true },
    PathPattern { root: RootKind::RoamingAppData, segments: &["Microsoft", "Teams", "Code Cache"], recursive: true },
    PathPattern { root: RootKind::RoamingAppData, segments: &["Microsoft", "Teams", "GPUCache"], recursive: true },
];

const SPOTIFY_CACHE_PATTERNS: &[PathPattern] = &[PathPattern {
    root: RootKind::LocalAppData,
    segments: &["Spotify", "Cache"],
    recursive: true,
}];

const STEAM_CACHE_PATTERNS: &[PathPattern] = &[PathPattern {
    root: RootKind::LocalAppData,
    segments: &["Steam", "htmlcache"],
    recursive: true,
}];

const VSCODE_CACHE_PATTERNS: &[PathPattern] = &[
    PathPattern { root: RootKind::RoamingAppData, segments: &["Code", "Cache"], recursive: true },
    PathPattern { root: RootKind::RoamingAppData, segments: &["Code", "Code Cache"], recursive: true },
    PathPattern { root: RootKind::RoamingAppData, segments: &["Code", "GPUCache"], recursive: true },
    PathPattern { root: RootKind::RoamingAppData, segments: &["Code", "CachedData"], recursive: true },
];

const RECENT_PATTERNS: &[PathPattern] = &[PathPattern {
    root: RootKind::RoamingAppData,
    segments: &["Microsoft", "Windows", "Recent", "*"],
    recursive: false,
}];

const THUMBNAIL_PATTERNS: &[PathPattern] = &[PathPattern {
    root: RootKind::LocalAppData,
    segments: &["Microsoft", "Windows", "Explorer", "thumbcache_*.db"],
    recursive: false,
}];

const USER_TEMP_PATTERNS: &[PathPattern] = &[PathPattern {
    root: RootKind::Temp,
    segments: &[],
    recursive: true,
}];

const CRASH_DUMP_PATTERNS: &[PathPattern] = &[PathPattern {
    root: RootKind::LocalAppData,
    segments: &["CrashDumps"],
    recursive: true,
}];

const USER_WER_PATTERNS: &[PathPattern] = &[
    PathPattern {
        root: RootKind::LocalAppData,
        segments: &["Microsoft", "Windows", "WER", "ReportArchive"],
        recursive: true,
    },
    PathPattern {
        root: RootKind::LocalAppData,
        segments: &["Microsoft", "Windows", "WER", "ReportQueue"],
        recursive: true,
    },
];

const JUMP_LIST_PATTERNS: &[PathPattern] = &[
    PathPattern {
        root: RootKind::RoamingAppData,
        segments: &["Microsoft", "Windows", "Recent", "AutomaticDestinations", "*"],
        recursive: false,
    },
    PathPattern {
        root: RootKind::RoamingAppData,
        segments: &["Microsoft", "Windows", "Recent", "CustomDestinations", "*"],
        recursive: false,
    },
];

const RULES: &[CleanRule] = &[
    // Explorador de Windows
    CleanRule {
        id: "explorer-recent",
        category: "Explorador de Windows",
        name: "Historial de documentos recientes",
        hint: "Accesos directos a archivos abiertos recientemente en la carpeta Recent.",
        warning: None,
        default_checked: true,
        action: CleanAction::Delete(RECENT_PATTERNS),
    },
    CleanRule {
        id: "explorer-thumbnails",
        category: "Explorador de Windows",
        name: "Miniaturas del Explorador",
        hint: "Caché de miniaturas de imágenes y vídeos (thumbcache_*.db).",
        warning: None,
        default_checked: true,
        action: CleanAction::Delete(THUMBNAIL_PATTERNS),
    },
    CleanRule {
        id: "explorer-recycle-bin",
        category: "Explorador de Windows",
        name: "Papelera de reciclaje",
        hint: "Consulta y vacía la Papelera de reciclaje con las APIs de Shell.",
        warning: Some("Vaciar la Papelera de reciclaje elimina su contenido de forma permanente."),
        default_checked: true,
        action: CleanAction::EmptyRecycleBin,
    },
    CleanRule {
        id: "explorer-clipboard",
        category: "Explorador de Windows",
        name: "Portapapeles",
        hint: "Contenido copiado que permanece en el Portapapeles.",
        warning: Some("Vaciar el Portapapeles descarta el contenido copiado actual."),
        default_checked: true,
        action: CleanAction::ClearClipboard,
    },
    // Sistema
    CleanRule {
        id: "system-user-temp",
        category: "Sistema",
        name: "Archivos temporales del usuario",
        hint: "Contenido de la carpeta temporal del usuario (%TEMP%).",
        warning: Some("Se omitirán los archivos en uso; algunos programas pueden necesitar reiniciarse tras limpiar TEMP."),
        default_checked: true,
        action: CleanAction::Delete(USER_TEMP_PATTERNS),
    },
    CleanRule {
        id: "system-crash-dumps",
        category: "Sistema",
        name: "Archivos de volcado de memoria",
        hint: "Volcados de errores de usuario en CrashDumps.",
        warning: None,
        default_checked: true,
        action: CleanAction::Delete(CRASH_DUMP_PATTERNS),
    },
    CleanRule {
        id: "system-user-wer",
        category: "Sistema",
        name: "Informes de errores del usuario",
        hint: "Informes de errores de Windows del usuario (ReportArchive y ReportQueue).",
        warning: None,
        default_checked: true,
        action: CleanAction::Delete(USER_WER_PATTERNS),
    },
    // Navegadores
    CleanRule {
        id: "edge-cache",
        category: "Navegadores",
        name: "Microsoft Edge · Caché de Internet",
        hint: BROWSER_CACHE_HINT,
        warning: None,
        default_checked: true,
        action: CleanAction::Delete(EDGE_CACHE_PATTERNS),
    },
    CleanRule {
        id: "edge-cookies",
        category: "Navegadores",
        name: "Microsoft Edge · Cookies",
        hint: "Cookies y datos de sesión de los perfiles de Edge.",
        warning: Some(COOKIE_WARNING),
        default_checked: false,
        action: CleanAction::Delete(EDGE_COOKIE_PATTERNS),
    },
    CleanRule {
        id: "chrome-cache",
        category: "Navegadores",
        name: "Google Chrome · Caché de Internet",
        hint: BROWSER_CACHE_HINT,
        warning: None,
        default_checked: true,
        action: CleanAction::Delete(CHROME_CACHE_PATTERNS),
    },
    CleanRule {
        id: "chrome-cookies",
        category: "Navegadores",
        name: "Google Chrome · Cookies",
        hint: "Cookies y datos de sesión de los perfiles de Chrome.",
        warning: Some(COOKIE_WARNING),
        default_checked: false,
        action: CleanAction::Delete(CHROME_COOKIE_PATTERNS),
    },
    CleanRule {
        id: "firefox-cache",
        category: "Navegadores",
        name: "Mozilla Firefox · Caché de Internet",
        hint: BROWSER_CACHE_HINT,
        warning: None,
        default_checked: true,
        action: CleanAction::Delete(FIREFOX_CACHE_PATTERNS),
    },
    CleanRule {
        id: "firefox-cookies",
        category: "Navegadores",
        name: "Mozilla Firefox · Cookies",
        hint: "Cookies y datos de sesión de los perfiles de Firefox.",
        warning: Some(COOKIE_WARNING),
        default_checked: false,
        action: CleanAction::Delete(FIREFOX_COOKIE_PATTERNS),
    },
    // Aplicaciones
    CleanRule {
        id: "app-discord-cache",
        category: "Aplicaciones",
        name: "Discord · Caché",
        hint: APP_CACHE_HINT,
        warning: None,
        default_checked: true,
        action: CleanAction::Delete(DISCORD_CACHE_PATTERNS),
    },
    CleanRule {
        id: "app-teams-cache",
        category: "Aplicaciones",
        name: "Microsoft Teams · Caché",
        hint: APP_CACHE_HINT,
        warning: None,
        default_checked: true,
        action: CleanAction::Delete(TEAMS_CACHE_PATTERNS),
    },
    CleanRule {
        id: "app-spotify-cache",
        category: "Aplicaciones",
        name: "Spotify · Caché",
        hint: APP_CACHE_HINT,
        warning: None,
        default_checked: true,
        action: CleanAction::Delete(SPOTIFY_CACHE_PATTERNS),
    },
    CleanRule {
        id: "app-steam-cache",
        category: "Aplicaciones",
        name: "Steam · Caché de navegador",
        hint: APP_CACHE_HINT,
        warning: None,
        default_checked: true,
        action: CleanAction::Delete(STEAM_CACHE_PATTERNS),
    },
    CleanRule {
        id: "app-vscode-cache",
        category: "Aplicaciones",
        name: "Visual Studio Code · Caché",
        hint: APP_CACHE_HINT,
        warning: None,
        default_checked: true,
        action: CleanAction::Delete(VSCODE_CACHE_PATTERNS),
    },
    // Red e Internet
    CleanRule {
        id: "net-dns-cache",
        category: "Red e Internet",
        name: "Caché de DNS",
        hint: "Vacía la caché de resolución de nombres de Windows.",
        warning: None,
        default_checked: true,
        action: CleanAction::FlushDnsCache,
    },
    // Avanzado
    CleanRule {
        id: "advanced-jump-lists",
        category: "Avanzado",
        name: "Historial de Jump Lists",
        hint: "Listas de archivos recientes por aplicación (AutomaticDestinations y CustomDestinations).",
        warning: None,
        default_checked: true,
        action: CleanAction::Delete(JUMP_LIST_PATTERNS),
    },
];

pub fn all_rules() -> &'static [CleanRule] {
    RULES
}

pub fn find_rule(id: &str) -> Option<&'static CleanRule> {
    RULES.iter().find(|r| r.id == id)
}

// ---------------------------------------------------------------------------
// Windows system operations (Recycle Bin, Clipboard, DNS)
// ---------------------------------------------------------------------------

pub trait SystemOps: Send + Sync {
    fn query_recycle_bin(&self) -> Result<(u64, u32), String>;
    fn empty_recycle_bin(&self) -> Result<(), String>;
    fn clipboard_has_data(&self) -> Result<bool, String>;
    fn clear_clipboard(&self) -> Result<(), String>;
    fn flush_dns_cache(&self) -> Result<(), String>;
}

pub struct Win32SystemOps;

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        use windows::Win32::System::Com::CoTaskMemFree;
        use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};
        let pw = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = pw.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(pw.0 as *const core::ffi::c_void));
        path
    }
}

impl SystemOps for Win32SystemOps {
    fn query_recycle_bin(&self) -> Result<(u64, u32), String> {
        unsafe {
            use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
            let mut info = SHQUERYRBINFO {
                cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
                i64Size: 0,
                i64NumItems: 0,
            };
            SHQueryRecycleBinW(windows::core::PCWSTR(std::ptr::null()), &mut info)
                .map_err(|e| format!("SHQueryRecycleBinW: {e}"))?;
            Ok((info.i64Size.max(0) as u64, info.i64NumItems.max(0) as u32))
        }
    }

    fn empty_recycle_bin(&self) -> Result<(), String> {
        unsafe {
            use windows::Win32::UI::Shell::{
                SHEmptyRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND,
            };
            SHEmptyRecycleBinW(
                None,
                windows::core::PCWSTR(std::ptr::null()),
                SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND,
            )
            .map_err(|e| format!("SHEmptyRecycleBinW: {e}"))
        }
    }

    fn clipboard_has_data(&self) -> Result<bool, String> {
        unsafe {
            use windows::Win32::System::DataExchange::{
                CloseClipboard, CountClipboardFormats, OpenClipboard,
            };
            OpenClipboard(None).map_err(|e| format!("OpenClipboard: {e}"))?;
            let count = CountClipboardFormats();
            let _ = CloseClipboard();
            Ok(count > 0)
        }
    }

    fn clear_clipboard(&self) -> Result<(), String> {
        unsafe {
            use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard};
            OpenClipboard(None).map_err(|e| format!("OpenClipboard: {e}"))?;
            let res = EmptyClipboard().map_err(|e| format!("EmptyClipboard: {e}"));
            let _ = CloseClipboard();
            res
        }
    }

    fn flush_dns_cache(&self) -> Result<(), String> {
        unsafe {
            use windows::Win32::Foundation::FreeLibrary;
            use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
            let dll = wide_null("dnsapi.dll");
            let module = LoadLibraryW(windows::core::PCWSTR(dll.as_ptr()))
                .map_err(|e| format!("LoadLibraryW(dnsapi.dll): {e}"))?;
            let proc = GetProcAddress(
                module,
                windows::core::PCSTR(b"DnsFlushResolverCache\0".as_ptr()),
            );
            let result = match proc {
                Some(func) => {
                    let flush: unsafe extern "system" fn() -> i32 = std::mem::transmute(func);
                    if flush() != 0 {
                        Ok(())
                    } else {
                        Err("DnsFlushResolverCache devolvió 0".to_string())
                    }
                }
                None => Err("No se encontró la función DnsFlushResolverCache".to_string()),
            };
            let _ = FreeLibrary(module);
            result
        }
    }
}

// ---------------------------------------------------------------------------
// Path pattern matching / traversal
// ---------------------------------------------------------------------------

fn is_reparse(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        meta.file_type().is_symlink() || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

fn glob_match(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let n: Vec<char> = name.to_lowercase().chars().collect();
    let (mut pi, mut ni) = (0usize, 0usize);
    let (mut star, mut mark) = (None::<usize>, 0usize);
    while ni < n.len() {
        if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            pi += 1;
            mark = ni;
        } else if pi < p.len() && p[pi] == n[ni] {
            pi += 1;
            ni += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ni = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn note_error(last_error: &mut Option<String>, path: &Path, err: &std::io::Error) {
    if last_error.is_none() {
        *last_error = Some(format!("{}: {err}", path.display()));
    }
}

fn resolve_dirs(
    root: &Path,
    segments: &[&str],
    errors: &mut u32,
    last_error: &mut Option<String>,
) -> Vec<PathBuf> {
    if root.as_os_str().is_empty() {
        return Vec::new();
    }
    let mut current = vec![root.to_path_buf()];
    for seg in segments {
        let mut next = Vec::new();
        for dir in &current {
            if seg.contains('*') {
                match fs::read_dir(dir) {
                    Ok(rd) => {
                        for entry in rd {
                            match entry {
                                Ok(entry) => {
                                    let name = entry.file_name();
                                    if !glob_match(seg, &name.to_string_lossy()) {
                                        continue;
                                    }
                                    let path = entry.path();
                                    match fs::symlink_metadata(&path) {
                                        Ok(meta) => {
                                            if meta.is_dir() && !is_reparse(&meta) {
                                                next.push(path);
                                            }
                                        }
                                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                                        Err(e) => {
                                            *errors += 1;
                                            note_error(last_error, &path, &e);
                                        }
                                    }
                                }
                                Err(e) => {
                                    *errors += 1;
                                    note_error(last_error, dir, &e);
                                }
                            }
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => {
                        *errors += 1;
                        note_error(last_error, dir, &e);
                    }
                }
            } else {
                let path = dir.join(seg);
                match fs::symlink_metadata(&path) {
                    Ok(meta) if is_reparse(&meta) => {}
                    Ok(meta) if meta.is_dir() => next.push(path),
                    Ok(_) => {
                        *errors += 1;
                        if last_error.is_none() {
                            *last_error =
                                Some(format!("{}: se esperaba un directorio", path.display()));
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => {
                        *errors += 1;
                        note_error(last_error, &path, &e);
                    }
                }
            }
        }
        current = next;
        if current.is_empty() {
            break;
        }
    }
    current
}

fn scan_dir_recursive(
    dir: &Path,
    cancel: &AtomicBool,
    result: &mut ScanResult,
    hook: &mut dyn FnMut(),
) {
    if cancel.load(Ordering::Relaxed) {
        return;
    }
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => {
            result.scan_errors += 1;
            note_error(&mut result.last_error, dir, &e);
            return;
        }
    };
    for entry in rd {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        match entry {
            Ok(entry) => {
                let path = entry.path();
                match fs::symlink_metadata(&path) {
                    Ok(meta) => {
                        if is_reparse(&meta) {
                            continue;
                        }
                        if meta.is_dir() {
                            scan_dir_recursive(&path, cancel, result, hook);
                        } else if meta.is_file() {
                            result.found_files += 1;
                            result.found_bytes += meta.len();
                            hook();
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => {
                        result.scan_errors += 1;
                        note_error(&mut result.last_error, &path, &e);
                    }
                }
            }
            Err(e) => {
                result.scan_errors += 1;
                note_error(&mut result.last_error, dir, &e);
            }
        }
    }
}

fn scan_delete_pattern(
    pattern: &PathPattern,
    roots: &EngineRoots,
    cancel: &AtomicBool,
    result: &mut ScanResult,
    hook: &mut dyn FnMut(),
) {
    let root = roots.root(pattern.root);
    if root.as_os_str().is_empty() {
        return;
    }
    if pattern.recursive {
        let dirs = resolve_dirs(
            root,
            pattern.segments,
            &mut result.scan_errors,
            &mut result.last_error,
        );
        for dir in dirs {
            scan_dir_recursive(&dir, cancel, result, hook);
            if cancel.load(Ordering::Relaxed) {
                return;
            }
        }
    } else {
        let Some((file_pat, parent_segments)) = pattern.segments.split_last() else {
            return;
        };
        let dirs = resolve_dirs(
            root,
            parent_segments,
            &mut result.scan_errors,
            &mut result.last_error,
        );
        for dir in dirs {
            let rd = match fs::read_dir(&dir) {
                Ok(rd) => rd,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => {
                    result.scan_errors += 1;
                    note_error(&mut result.last_error, &dir, &e);
                    continue;
                }
            };
            for entry in rd {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                match entry {
                    Ok(entry) => {
                        let name = entry.file_name();
                        if !glob_match(file_pat, &name.to_string_lossy()) {
                            continue;
                        }
                        let path = entry.path();
                        match fs::symlink_metadata(&path) {
                            Ok(meta) => {
                                if meta.is_file() && !is_reparse(&meta) {
                                    result.found_files += 1;
                                    result.found_bytes += meta.len();
                                    hook();
                                }
                            }
                            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                            Err(e) => {
                                result.scan_errors += 1;
                                note_error(&mut result.last_error, &path, &e);
                            }
                        }
                    }
                    Err(e) => {
                        result.scan_errors += 1;
                        note_error(&mut result.last_error, &dir, &e);
                    }
                }
            }
        }
    }
}

fn scan_rule_inner(
    rule: &CleanRule,
    roots: &EngineRoots,
    cancel: &AtomicBool,
    ops: &dyn SystemOps,
    hook: &mut dyn FnMut(),
) -> ScanResult {
    let mut result = ScanResult {
        scanned: true,
        ..Default::default()
    };
    match rule.action {
        CleanAction::Delete(patterns) => {
            for pattern in patterns {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                scan_delete_pattern(pattern, roots, cancel, &mut result, hook);
            }
        }
        CleanAction::EmptyRecycleBin => match ops.query_recycle_bin() {
            Ok((bytes, items)) => {
                result.found_bytes = bytes;
                result.found_files = items;
            }
            Err(e) => {
                result.scan_errors += 1;
                result.last_error = Some(e);
            }
        },
        CleanAction::ClearClipboard => match ops.clipboard_has_data() {
            Ok(true) => result.found_files = 1,
            Ok(false) => {}
            Err(e) => {
                result.scan_errors += 1;
                result.last_error = Some(e);
            }
        },
        CleanAction::FlushDnsCache => {
            // Logical action: one unit, zero bytes (no filesystem footprint).
            result.found_files = 1;
        }
    }
    result
}

fn scan_rule(
    rule: &CleanRule,
    roots: &EngineRoots,
    cancel: &AtomicBool,
    ops: &dyn SystemOps,
) -> ScanResult {
    scan_rule_inner(rule, roots, cancel, ops, &mut || {})
}

pub fn scan_selected(
    roots: &EngineRoots,
    selected_ids: &[String],
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u8),
    ops: &dyn SystemOps,
) -> Vec<(String, ScanResult)> {
    let total = selected_ids.len();
    let mut out = Vec::with_capacity(total);
    for (i, id) in selected_ids.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            for rest in &selected_ids[i..] {
                out.push((rest.clone(), ScanResult::default()));
            }
            break;
        }
        match find_rule(id) {
            Some(rule) => {
                let result = scan_rule(rule, roots, cancel, ops);
                out.push((id.clone(), result));
            }
            None => out.push((id.clone(), ScanResult::default())),
        }
        if total > 0 {
            progress((((i + 1) * 100) / total).min(100) as u8);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Cleaning
// ---------------------------------------------------------------------------

fn delete_file(
    path: &Path,
    allowed_root: &Path,
    outcome: &mut CleanOutcome,
    hook: &mut dyn FnMut(),
) {
    if !path.starts_with(allowed_root) {
        outcome.failed_files += 1;
        if outcome.last_error.is_none() {
            outcome.last_error = Some(format!("Ruta fuera de la raíz permitida: {}", path.display()));
        }
        return;
    }
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => {
            outcome.failed_files += 1;
            note_error(&mut outcome.last_error, path, &e);
            return;
        }
    };
    if is_reparse(&meta) || !meta.is_file() {
        return;
    }
    let len = meta.len();
    if meta.permissions().readonly() {
        let mut perms = meta.permissions();
        perms.set_readonly(false);
        let _ = fs::set_permissions(path, perms);
    }
    match fs::remove_file(path) {
        Ok(()) => {
            outcome.deleted_files += 1;
            outcome.freed_bytes += len;
            hook();
        }
        Err(e) => {
            outcome.failed_files += 1;
            note_error(&mut outcome.last_error, path, &e);
        }
    }
}

fn clean_dir_recursive(
    dir: &Path,
    allowed_root: &Path,
    cancel: &AtomicBool,
    outcome: &mut CleanOutcome,
    hook: &mut dyn FnMut(),
) {
    if cancel.load(Ordering::Relaxed) {
        return;
    }
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => {
            outcome.failed_files += 1;
            note_error(&mut outcome.last_error, dir, &e);
            return;
        }
    };
    for entry in rd {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        match entry {
            Ok(entry) => {
                let path = entry.path();
                match fs::symlink_metadata(&path) {
                    Ok(meta) => {
                        if is_reparse(&meta) {
                            continue;
                        }
                        if meta.is_dir() {
                            clean_dir_recursive(&path, allowed_root, cancel, outcome, hook);
                            if !cancel.load(Ordering::Relaxed) {
                                // Keep the target root itself; only remove empty descendants.
                                if path != allowed_root {
                                    let _ = fs::remove_dir(&path);
                                }
                            }
                        } else if meta.is_file() {
                            delete_file(&path, allowed_root, outcome, hook);
                            if cancel.load(Ordering::Relaxed) {
                                return;
                            }
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => {
                        outcome.failed_files += 1;
                        note_error(&mut outcome.last_error, &path, &e);
                    }
                }
            }
            Err(e) => {
                outcome.failed_files += 1;
                note_error(&mut outcome.last_error, dir, &e);
            }
        }
    }
}

fn clean_delete_pattern(
    pattern: &PathPattern,
    roots: &EngineRoots,
    cancel: &AtomicBool,
    outcome: &mut CleanOutcome,
    hook: &mut dyn FnMut(),
) {
    let root = roots.root(pattern.root);
    if root.as_os_str().is_empty() {
        return;
    }
    if pattern.recursive {
        let mut errors = 0u32;
        let mut last_error = None;
        let dirs = resolve_dirs(root, pattern.segments, &mut errors, &mut last_error);
        outcome.failed_files += errors;
        if outcome.last_error.is_none() {
            outcome.last_error = last_error;
        }
        for dir in dirs {
            clean_dir_recursive(&dir, &dir, cancel, outcome, hook);
            if cancel.load(Ordering::Relaxed) {
                return;
            }
        }
    } else {
        let Some((file_pat, parent_segments)) = pattern.segments.split_last() else {
            return;
        };
        let mut errors = 0u32;
        let mut last_error = None;
        let dirs = resolve_dirs(root, parent_segments, &mut errors, &mut last_error);
        outcome.failed_files += errors;
        if outcome.last_error.is_none() {
            outcome.last_error = last_error;
        }
        for dir in dirs {
            let rd = match fs::read_dir(&dir) {
                Ok(rd) => rd,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => {
                    outcome.failed_files += 1;
                    note_error(&mut outcome.last_error, &dir, &e);
                    continue;
                }
            };
            for entry in rd {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                match entry {
                    Ok(entry) => {
                        let name = entry.file_name();
                        if !glob_match(file_pat, &name.to_string_lossy()) {
                            continue;
                        }
                        let path = entry.path();
                        match fs::symlink_metadata(&path) {
                            Ok(meta) => {
                                if meta.is_file() && !is_reparse(&meta) {
                                    delete_file(&path, &dir, outcome, hook);
                                    if cancel.load(Ordering::Relaxed) {
                                        return;
                                    }
                                }
                            }
                            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                            Err(e) => {
                                outcome.failed_files += 1;
                                note_error(&mut outcome.last_error, &path, &e);
                            }
                        }
                    }
                    Err(e) => {
                        outcome.failed_files += 1;
                        note_error(&mut outcome.last_error, &dir, &e);
                    }
                }
            }
        }
    }
}

fn clean_rule_inner(
    rule: &CleanRule,
    roots: &EngineRoots,
    cancel: &AtomicBool,
    ops: &dyn SystemOps,
    hook: &mut dyn FnMut(),
) -> CleanOutcome {
    let mut outcome = CleanOutcome::default();
    match rule.action {
        CleanAction::Delete(patterns) => {
            for pattern in patterns {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                clean_delete_pattern(pattern, roots, cancel, &mut outcome, hook);
            }
        }
        CleanAction::EmptyRecycleBin => match ops.query_recycle_bin() {
            Ok((bytes, items)) => match ops.empty_recycle_bin() {
                Ok(()) => {
                    outcome.deleted_files = items;
                    outcome.freed_bytes = bytes;
                }
                Err(e) => {
                    outcome.failed_files = items.max(1);
                    outcome.last_error = Some(e);
                }
            },
            Err(e) => {
                outcome.failed_files = 1;
                outcome.last_error = Some(e);
            }
        },
        CleanAction::ClearClipboard => match ops.clipboard_has_data() {
            Ok(true) => match ops.clear_clipboard() {
                Ok(()) => outcome.deleted_files = 1,
                Err(e) => {
                    outcome.failed_files = 1;
                    outcome.last_error = Some(e);
                }
            },
            Ok(false) => {}
            Err(e) => {
                outcome.failed_files = 1;
                outcome.last_error = Some(e);
            }
        },
        CleanAction::FlushDnsCache => match ops.flush_dns_cache() {
            Ok(()) => outcome.deleted_files = 1,
            Err(e) => {
                outcome.failed_files = 1;
                outcome.last_error = Some(e);
            }
        },
    }
    outcome
}

fn clean_rule(
    rule: &CleanRule,
    roots: &EngineRoots,
    cancel: &AtomicBool,
    ops: &dyn SystemOps,
) -> CleanOutcome {
    clean_rule_inner(rule, roots, cancel, ops, &mut || {})
}

pub fn clean_selected(
    roots: &EngineRoots,
    selected_ids: &[String],
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u8),
    ops: &dyn SystemOps,
) -> Vec<(String, CleanOutcome)> {
    let total = selected_ids.len();
    let mut out = Vec::with_capacity(total);
    for (i, id) in selected_ids.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            for rest in &selected_ids[i..] {
                out.push((rest.clone(), CleanOutcome::default()));
            }
            break;
        }
        match find_rule(id) {
            Some(rule) => {
                let outcome = clean_rule(rule, roots, cancel, ops);
                out.push((id.clone(), outcome));
            }
            None => out.push((id.clone(), CleanOutcome::default())),
        }
        if total > 0 {
            progress((((i + 1) * 100) / total).min(100) as u8);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Test doubles and sandbox tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[derive(Clone, Default, Debug)]
pub struct FakeState {
    pub recycle_bytes: u64,
    pub recycle_items: u32,
    pub clipboard_has_data: bool,
    pub fail_empty: bool,
    pub fail_flush: bool,
    pub empty_recycle_calls: u32,
    pub clear_clipboard_calls: u32,
    pub flush_dns_calls: u32,
}

#[cfg(test)]
pub struct FakeSystemOps {
    state: Mutex<FakeState>,
}

#[cfg(test)]
impl FakeSystemOps {
    pub fn new(state: FakeState) -> Self {
        Self {
            state: Mutex::new(state),
        }
    }

    pub fn snapshot(&self) -> FakeState {
        self.state.lock().unwrap().clone()
    }
}

#[cfg(test)]
impl SystemOps for FakeSystemOps {
    fn query_recycle_bin(&self) -> Result<(u64, u32), String> {
        let s = self.state.lock().unwrap();
        Ok((s.recycle_bytes, s.recycle_items))
    }

    fn empty_recycle_bin(&self) -> Result<(), String> {
        let mut s = self.state.lock().unwrap();
        s.empty_recycle_calls += 1;
        if s.fail_empty {
            Err("Fake empty recycle bin failure".to_string())
        } else {
            s.recycle_bytes = 0;
            s.recycle_items = 0;
            Ok(())
        }
    }

    fn clipboard_has_data(&self) -> Result<bool, String> {
        Ok(self.state.lock().unwrap().clipboard_has_data)
    }

    fn clear_clipboard(&self) -> Result<(), String> {
        let mut s = self.state.lock().unwrap();
        s.clear_clipboard_calls += 1;
        s.clipboard_has_data = false;
        Ok(())
    }

    fn flush_dns_cache(&self) -> Result<(), String> {
        let mut s = self.state.lock().unwrap();
        s.flush_dns_calls += 1;
        if s.fail_flush {
            Err("Fake flush dns failure".to_string())
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct Sandbox {
        root: PathBuf,
        roots: EngineRoots,
    }

    impl Sandbox {
        fn new() -> Self {
            let n = COUNTER.fetch_add(1, Ordering::SeqCst);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let root = std::env::temp_dir().join(format!(
                "ccleaner_mock_engine_{}_{}_{}",
                std::process::id(),
                n,
                nanos
            ));
            let roaming = root.join("roaming");
            let local = root.join("local");
            let temp = root.join("temp");
            fs::create_dir_all(&roaming).unwrap();
            fs::create_dir_all(&local).unwrap();
            fs::create_dir_all(&temp).unwrap();
            Self {
                root,
                roots: EngineRoots {
                    roaming_appdata: roaming,
                    local_appdata: local,
                    temp,
                },
            }
        }

        fn write(&self, path: &Path, bytes: &[u8]) {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(path, bytes).unwrap();
        }

        fn ids(&self, ids: &[&str]) -> Vec<String> {
            ids.iter().map(|s| s.to_string()).collect()
        }
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn fake_ops() -> FakeSystemOps {
        FakeSystemOps::new(FakeState::default())
    }

    #[test]
    fn scan_counts_real_files_and_clean_only_selected_rule() {
        let sb = Sandbox::new();
        let cache = sb.roots.local_appdata.join("Google/Chrome/User Data/Default/Cache/Cache_Data");
        let code_cache = sb.roots.local_appdata.join("Google/Chrome/User Data/Default/Code Cache");
        let gpu_cache = sb.roots.local_appdata.join("Google/Chrome/User Data/Default/GPUCache");
        let profile2 = sb.roots.local_appdata.join("Google/Chrome/User Data/Profile 1/Cache/Cache_Data");
        let prefs = sb.roots.local_appdata.join("Google/Chrome/User Data/Default/Preferences");
        let edge_file = sb.roots.local_appdata.join("Microsoft/Edge/User Data/Default/Cache/Cache_Data/edge.bin");

        sb.write(&cache.join("a.bin"), &[1; 10]);
        sb.write(&cache.join("nested/b.bin"), &[2; 5]);
        sb.write(&code_cache.join("js.bin"), &[3; 7]);
        sb.write(&gpu_cache.join("gpu.bin"), &[4; 3]);
        sb.write(&profile2.join("p.bin"), &[5; 4]);
        sb.write(&prefs, &[9; 99]);
        sb.write(&edge_file, &[8; 11]);

        let cancel = AtomicBool::new(false);
        let ops = fake_ops();
        let ids = sb.ids(&["chrome-cache"]);

        let mut progress = Vec::new();
        let results = scan_selected(
            &sb.roots,
            &ids,
            &cancel,
            &mut |p| progress.push(p),
            &ops,
        );
        let scan = &results[0].1;
        assert_eq!(scan.found_files, 5);
        assert_eq!(scan.found_bytes, 29);
        assert_eq!(scan.scan_errors, 0);
        assert_eq!(progress.last().copied(), Some(100));

        let outcomes = clean_selected(
            &sb.roots,
            &ids,
            &cancel,
            &mut |_| {},
            &ops,
        );
        let outcome = &outcomes[0].1;
        assert_eq!(outcome.deleted_files, 5);
        assert_eq!(outcome.freed_bytes, 29);
        assert_eq!(outcome.failed_files, 0);
        assert!(!cache.join("a.bin").exists());
        assert!(!cache.join("nested/b.bin").exists());
        assert!(!code_cache.join("js.bin").exists());
        assert!(!gpu_cache.join("gpu.bin").exists());
        assert!(!profile2.join("p.bin").exists());
        // Files outside selected rule remain untouched.
        assert!(prefs.exists());
        assert!(edge_file.exists());
    }

    #[test]
    fn scan_missing_roots_is_zero_without_errors() {
        let sb = Sandbox::new();
        let cancel = AtomicBool::new(false);
        let ops = fake_ops();
        let results = scan_selected(
            &sb.roots,
            &sb.ids(&["edge-cache", "explorer-recent"]),
            &cancel,
            &mut |_| {},
            &ops,
        );
        assert_eq!(results.len(), 2);
        for (_, scan) in results {
            assert!(scan.scanned);
            assert_eq!(scan.found_files, 0);
            assert_eq!(scan.found_bytes, 0);
            assert_eq!(scan.scan_errors, 0);
        }
    }

    #[test]
    fn scan_records_access_errors_without_panicking() {
        let sb = Sandbox::new();
        let explorer = sb.roots.local_appdata.join("Microsoft/Windows/Explorer");
        sb.write(&explorer, b"not a directory");

        let cancel = AtomicBool::new(false);
        let ops = fake_ops();
        let results = scan_selected(
            &sb.roots,
            &sb.ids(&["explorer-thumbnails"]),
            &cancel,
            &mut |_| {},
            &ops,
        );
        let scan = &results[0].1;
        assert!(scan.scanned);
        assert_eq!(scan.found_files, 0);
        assert_eq!(scan.scan_errors, 1);
        assert!(scan.last_error.is_some());
    }

    #[test]
    fn cookies_are_warned_and_unchecked_by_default() {
        let cookies: Vec<_> = all_rules()
            .iter()
            .filter(|r| r.id.ends_with("-cookies"))
            .collect();
        assert_eq!(cookies.len(), 3);
        for rule in cookies {
            assert!(!rule.default_checked);
            assert!(rule.warning.is_some());
        }
        let others: Vec<_> = all_rules()
            .iter()
            .filter(|r| !r.id.ends_with("-cookies"))
            .collect();
        assert!(others.iter().all(|r| r.default_checked));
    }

    #[test]
    fn scan_and_clean_ignore_reparse_points() {
        let sb = Sandbox::new();
        let real_cache = sb.roots.local_appdata.join("Google/Chrome/User Data/Default/Cache/Cache_Data");
        let outside = sb.root.join("outside");
        sb.write(&outside.join("keep.bin"), b"keep");
        sb.write(&real_cache.join("inside.bin"), b"in");
        let link = real_cache.join("junction_to_outside");
        let created = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                link.to_str().unwrap(),
                outside.to_str().unwrap(),
            ])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if !created {
            eprintln!("skipping junction assertion: mklink /J unavailable");
            return;
        }

        let cancel = AtomicBool::new(false);
        let ops = fake_ops();
        let ids = sb.ids(&["chrome-cache"]);
        let results = scan_selected(&sb.roots, &ids, &cancel, &mut |_| {}, &ops);
        assert_eq!(results[0].1.found_files, 1);
        assert_eq!(results[0].1.found_bytes, 2);

        let outcomes = clean_selected(&sb.roots, &ids, &cancel, &mut |_| {}, &ops);
        assert_eq!(outcomes[0].1.deleted_files, 1);
        assert!(outside.join("keep.bin").exists());
        assert!(!real_cache.join("inside.bin").exists());
    }

    #[test]
    fn scan_and_clean_support_cancellation_mid_rule() {
        let sb = Sandbox::new();
        let cache = sb.roots.local_appdata.join("Google/Chrome/User Data/Default/Cache/Cache_Data");
        for i in 0..5 {
            sb.write(&cache.join(format!("f{i}.bin")), &[0u8; 4]);
        }
        let rule = find_rule("chrome-cache").unwrap();
        let ops = fake_ops();

        let cancel = AtomicBool::new(false);
        let mut seen = 0usize;
        let mut result = scan_rule_inner(rule, &sb.roots, &cancel, &ops, &mut || {
            seen += 1;
            if seen == 2 {
                cancel.store(true, Ordering::Relaxed);
            }
        });
        assert_eq!(result.found_files, 2);
        assert!(result.found_files < 5);
        result.scanned = true; // partial result still belongs to an attempted scan

        let cancel = AtomicBool::new(false);
        let mut seen = 0usize;
        let outcome = clean_rule_inner(rule, &sb.roots, &cancel, &ops, &mut || {
            seen += 1;
            if seen == 2 {
                cancel.store(true, Ordering::Relaxed);
            }
        });
        assert_eq!(outcome.deleted_files, 2);
        assert_eq!(outcome.freed_bytes, 8);
        assert_eq!(outcome.failed_files, 0);
        // Remaining files are still present.
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 3);
    }

    #[test]
    fn locked_file_is_counted_failed_and_rest_continue() {
        let sb = Sandbox::new();
        let cache = sb.roots.local_appdata.join("Google/Chrome/User Data/Default/Cache/Cache_Data");
        let locked = cache.join("a_locked.bin");
        let readonly = cache.join("b_readonly.bin");
        let ok = cache.join("c_ok.bin");
        sb.write(&locked, &[1; 6]);
        sb.write(&readonly, &[2; 3]);
        sb.write(&ok, &[3; 4]);

        let mut perms = fs::metadata(&readonly).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&readonly, perms).unwrap();

        // Open the first file with share mode 0 so deletion fails with a sharing violation.
        let wide = wide_null(locked.to_str().unwrap());
        let handle = unsafe {
            use windows::Win32::Foundation::GENERIC_READ;
            use windows::Win32::Storage::FileSystem::{
                CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_NONE, OPEN_EXISTING,
            };
            CreateFileW(
                windows::core::PCWSTR(wide.as_ptr()),
                GENERIC_READ.0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
            .expect("CreateFileW lock")
        };

        let cancel = AtomicBool::new(false);
        let ops = fake_ops();
        let ids = sb.ids(&["chrome-cache"]);
        let outcomes = clean_selected(&sb.roots, &ids, &cancel, &mut |_| {}, &ops);
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(handle);
        }

        let outcome = &outcomes[0].1;
        assert_eq!(outcome.failed_files, 1);
        assert_eq!(outcome.deleted_files, 2);
        assert_eq!(outcome.freed_bytes, 7);
        assert!(outcome.last_error.is_some());
        assert!(locked.exists());
        assert!(!readonly.exists());
        assert!(!ok.exists());
    }

    #[test]
    fn clean_reports_failure_without_aborting() {
        let sb = Sandbox::new();
        // A file path where a directory is expected in a later target is not a
        // failing operation, so use a fake SystemOps failure for API actions.
        let ops = FakeSystemOps::new(FakeState {
            recycle_bytes: 128,
            recycle_items: 3,
            clipboard_has_data: true,
            fail_flush: true,
            ..Default::default()
        });
        let cancel = AtomicBool::new(false);
        let ids = sb.ids(&[
            "explorer-recycle-bin",
            "explorer-clipboard",
            "net-dns-cache",
        ]);
        let scans = scan_selected(&sb.roots, &ids, &cancel, &mut |_| {}, &ops);
        assert_eq!(scans[0].1.found_files, 3);
        assert_eq!(scans[0].1.found_bytes, 128);
        assert_eq!(scans[1].1.found_files, 1);
        assert_eq!(scans[2].1.found_files, 1);

        let outcomes = clean_selected(&sb.roots, &ids, &cancel, &mut |_| {}, &ops);
        assert_eq!(outcomes[0].1.deleted_files, 3);
        assert_eq!(outcomes[0].1.freed_bytes, 128);
        assert_eq!(outcomes[0].1.failed_files, 0);
        assert_eq!(outcomes[1].1.deleted_files, 1);
        assert_eq!(outcomes[1].1.failed_files, 0);
        assert_eq!(outcomes[2].1.deleted_files, 0);
        assert_eq!(outcomes[2].1.failed_files, 1);
        assert!(outcomes[2].1.last_error.is_some());

        let snap = ops.snapshot();
        assert_eq!(snap.empty_recycle_calls, 1);
        assert_eq!(snap.clear_clipboard_calls, 1);
        assert_eq!(snap.flush_dns_calls, 1);
    }

    #[test]
    fn fake_ops_failures_are_counted_and_do_not_abort() {
        let sb = Sandbox::new();
        let ops = FakeSystemOps::new(FakeState {
            recycle_bytes: 10,
            recycle_items: 2,
            fail_empty: true,
            clipboard_has_data: true,
            ..Default::default()
        });
        let cancel = AtomicBool::new(false);
        let ids = sb.ids(&[
            "explorer-recycle-bin",
            "explorer-clipboard",
            "net-dns-cache",
        ]);
        let outcomes = clean_selected(&sb.roots, &ids, &cancel, &mut |_| {}, &ops);
        assert_eq!(outcomes[0].1.failed_files, 2);
        assert_eq!(outcomes[0].1.deleted_files, 0);
        assert_eq!(outcomes[1].1.deleted_files, 1);
        assert_eq!(outcomes[2].1.deleted_files, 1);
    }

    #[test]
    fn cleaning_only_selected_rule_preserves_other_rules() {
        let sb = Sandbox::new();
        let cache = sb.roots.local_appdata.join("Google/Chrome/User Data/Default/Cache/Cache_Data");
        let code_cache = sb.roots.local_appdata.join("Google/Chrome/User Data/Default/Code Cache");
        let edge = sb.roots.local_appdata.join("Microsoft/Edge/User Data/Default/Cache/Cache_Data");
        sb.write(&cache.join("chrome.bin"), &[1; 3]);
        sb.write(&code_cache.join("code.bin"), &[2; 4]);
        sb.write(&edge.join("edge.bin"), &[3; 5]);

        let cancel = AtomicBool::new(false);
        let ops = fake_ops();
        let ids = sb.ids(&["chrome-cache"]);
        let outcomes = clean_selected(&sb.roots, &ids, &cancel, &mut |_| {}, &ops);
        assert_eq!(outcomes[0].1.deleted_files, 2);
        assert_eq!(outcomes[0].1.freed_bytes, 7);
        assert!(!cache.join("chrome.bin").exists());
        assert!(!code_cache.join("code.bin").exists());
        assert!(edge.join("edge.bin").exists());
    }
}
