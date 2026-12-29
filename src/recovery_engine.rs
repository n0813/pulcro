//! Real user-level file recovery from the current user's Recycle Bin.
//!
//! It only reads `<drive>:\$Recycle.Bin\<SID>` for the current user, parses the
//! `$I*` metadata files (versions 1 and 2), pairs them with their `$R*` data
//! files and restores selected entries by copying the data to the original
//! location or `%USERPROFILE%\Recuperados` and then removing the restored
//! `$I`/`$R` pair from the Recycle Bin. It never scans raw disks/sectors, never
//! touches other users' Recycle Bin and never requests administrator/UAC.
//!
//! Production discovery lives in `RecoveryRoots::production()`; tests inject
//! temporary roots with synthetic `$I`/`$R` files and never call it.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use crate::model::{
    FileKind, RecoveryDestination, RecoveryFolder, RecoveryItem, RecoveryItemStatus,
};

const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
const COPY_BUFFER_SIZE: usize = 64 * 1024;
const MAX_DESTINATION_ATTEMPTS: usize = 999;

#[derive(Clone, Default, Debug)]
pub struct KnownFolders {
    pub desktop: Option<PathBuf>,
    pub documents: Option<PathBuf>,
    pub downloads: Option<PathBuf>,
    pub pictures: Option<PathBuf>,
    pub music: Option<PathBuf>,
    pub videos: Option<PathBuf>,
}

pub struct RecoveryRoots {
    /// Existing `<drive>:\$Recycle.Bin\<SID>` directories in production, or
    /// temporary simulated Recycle Bin directories in tests.
    pub recycle_dirs: Vec<PathBuf>,
    /// `%USERPROFILE%\Recuperados` in production; temporary directory in tests.
    pub recovered_dir: Option<PathBuf>,
    pub known_folders: KnownFolders,
}

impl RecoveryRoots {
    /// Resolves the current user's SID, local fixed/removable Recycle Bins,
    /// known folders and `%USERPROFILE%\Recuperados`. Production only.
    pub fn production() -> Result<Self, String> {
        let sid = win32::current_user_sid_string()?;
        let recycle_dirs = win32::discover_user_recycle_dirs(&sid)?;
        let recovered_dir = win32::known_folder(&windows::Win32::UI::Shell::FOLDERID_Profile)
            .map(|profile| profile.join("Recuperados"));
        let known_folders = KnownFolders {
            desktop: win32::known_folder(&windows::Win32::UI::Shell::FOLDERID_Desktop),
            documents: win32::known_folder(&windows::Win32::UI::Shell::FOLDERID_Documents),
            downloads: win32::known_folder(&windows::Win32::UI::Shell::FOLDERID_Downloads),
            pictures: win32::known_folder(&windows::Win32::UI::Shell::FOLDERID_Pictures),
            music: win32::known_folder(&windows::Win32::UI::Shell::FOLDERID_Music),
            videos: win32::known_folder(&windows::Win32::UI::Shell::FOLDERID_Videos),
        };
        Ok(Self {
            recycle_dirs,
            recovered_dir,
            known_folders,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedInfo {
    pub original_path: String,
    pub original_size: u64,
    pub deleted_filetime: u64,
}

#[derive(Clone, Debug)]
pub struct ScanReport {
    pub items: Vec<RecoveryItem>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoredFile {
    pub destination: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RestoreOutcome {
    pub id: String,
    pub result: Result<RestoredFile, String>,
}

#[derive(Clone)]
struct ScannedEntry {
    item: RecoveryItem,
    deleted_filetime: u64,
    recycle_dir: PathBuf,
    info_name: String,
    data_name: String,
}

fn is_reparse(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

fn is_regular_file(metadata: &fs::Metadata) -> bool {
    metadata.file_type().is_file() && !is_reparse(metadata)
}

fn le_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let chunk: [u8; 4] = bytes.get(offset..offset + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(chunk))
}

fn le_u64(bytes: &[u8], offset: usize) -> Option<u64> {
    let chunk: [u8; 8] = bytes.get(offset..offset + 8)?.try_into().ok()?;
    Some(u64::from_le_bytes(chunk))
}

fn is_reserved_name(segment: &str) -> bool {
    let base = segment
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    if matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    let bytes = base.as_bytes();
    (base.starts_with("COM") || base.starts_with("LPT"))
        && bytes.len() == 4
        && (b'1'..=b'9').contains(&bytes[3])
}

/// Parses and validates a Windows `$I` Recycle Bin metadata file.
pub fn parse_info_bytes(bytes: &[u8]) -> Result<ParsedInfo, String> {
    const FIXED_HEADER: usize = 28;
    if bytes.len() < FIXED_HEADER {
        return Err("Archivo $I demasiado corto".to_string());
    }
    let version = le_u64(bytes, 0).ok_or_else(|| "Archivo $I sin cabecera".to_string())?;
    if version != 1 && version != 2 {
        return Err(format!("Versión de $I no soportada: {version}"));
    }
    let original_size = le_u64(bytes, 8).ok_or_else(|| "Tamaño original ausente".to_string())?;
    let deleted_filetime =
        le_u64(bytes, 16).ok_or_else(|| "Fecha de eliminación ausente".to_string())?;
    let units = le_u32(bytes, 24).ok_or_else(|| "Longitud de ruta ausente".to_string())? as usize;
    if units == 0 {
        return Err("Longitud de ruta vacía en $I".to_string());
    }
    let byte_len = units
        .checked_mul(2)
        .ok_or_else(|| "Longitud de ruta desbordada en $I".to_string())?;
    let end = FIXED_HEADER
        .checked_add(byte_len)
        .ok_or_else(|| "Longitud de ruta desbordada en $I".to_string())?;
    if end > bytes.len() {
        return Err("Ruta truncada en $I".to_string());
    }
    let mut utf16 = Vec::with_capacity(units);
    for chunk in bytes[FIXED_HEADER..end].chunks_exact(2) {
        utf16.push(u16::from_le_bytes([chunk[0], chunk[1]]));
    }
    let mut original_path =
        String::from_utf16(&utf16).map_err(|_| "Ruta UTF-16 inválida en $I".to_string())?;
    while original_path.ends_with('\0') {
        original_path.pop();
    }
    if original_path.is_empty() || original_path.contains('\0') {
        return Err("Ruta original vacía o con NUL interior".to_string());
    }
    validate_original_path(&original_path)?;
    Ok(ParsedInfo {
        original_path,
        original_size,
        deleted_filetime,
    })
}

/// Validates an original path read from `$I`: must be a local drive-absolute
/// path (`X:\...`) without `..`, UNC/device prefixes, invalid characters,
/// trailing separators or reserved device names.
pub fn validate_original_path(raw: &str) -> Result<PathBuf, String> {
    if raw.is_empty() {
        return Err("Ruta original vacía".to_string());
    }
    if raw.chars().any(|c| c.is_control()) {
        return Err("La ruta original contiene caracteres de control".to_string());
    }
    if raw.contains('/') {
        return Err("La ruta original contiene separadores no válidos".to_string());
    }
    let bytes = raw.as_bytes();
    if bytes.len() < 4
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || bytes[2] != b'\\'
    {
        return Err("La ruta original no es una ruta local absoluta X:\\...".to_string());
    }
    let rest = &raw[3..];
    if rest.is_empty() || rest.ends_with('\\') {
        return Err("La ruta original no apunta a un archivo".to_string());
    }
    for segment in rest.split('\\') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err("La ruta original contiene componentes no válidos".to_string());
        }
        if segment
            .chars()
            .any(|c| matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
        {
            return Err("La ruta original contiene caracteres no válidos".to_string());
        }
        if is_reserved_name(segment) {
            return Err("La ruta original contiene un nombre reservado".to_string());
        }
    }
    Ok(PathBuf::from(raw))
}

/// Classifies a file by its real extension (after the last dot).
pub fn classify_file_kind(name: &str) -> FileKind {
    let Some((_, ext)) = name.rsplit_once('.') else {
        return FileKind::Other;
    };
    let ext = ext.to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "tif" | "tiff" | "svg" | "ico"
        | "heic" | "heif" | "raw" | "psd" => FileKind::Image,
        "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "pdf" | "txt" | "rtf" | "odt"
        | "ods" | "odp" | "csv" | "md" | "ini" | "log" => FileKind::Document,
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "flv" | "m4v" | "mpg" | "mpeg"
        | "3gp" => FileKind::Video,
        "mp3" | "wav" | "flac" | "aac" | "ogg" | "wma" | "m4a" | "opus" | "mid" | "midi" => {
            FileKind::Audio
        }
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "iso" | "cab" | "tgz" => {
            FileKind::Archive
        }
        _ => FileKind::Other,
    }
}

/// Classifies the original path into a real known folder (longest matching
/// folder prefix, case-insensitive, respecting separator boundaries).
pub fn classify_known_folder(path: &str, folders: &KnownFolders) -> Option<RecoveryFolder> {
    let candidates: [(&Option<PathBuf>, RecoveryFolder); 6] = [
        (&folders.desktop, RecoveryFolder::Desktop),
        (&folders.documents, RecoveryFolder::Documents),
        (&folders.downloads, RecoveryFolder::Downloads),
        (&folders.pictures, RecoveryFolder::Pictures),
        (&folders.music, RecoveryFolder::Music),
        (&folders.videos, RecoveryFolder::Videos),
    ];
    let path_lower = path.replace('/', "\\").to_lowercase();
    let mut best: Option<(usize, RecoveryFolder)> = None;
    for (folder, kind) in candidates {
        let Some(folder) = folder else {
            continue;
        };
        let folder = folder.to_string_lossy().replace('/', "\\");
        let folder = folder.trim_end_matches('\\');
        if folder.is_empty() {
            continue;
        }
        let folder_lower = folder.to_lowercase();
        if !path_lower.starts_with(&folder_lower) {
            continue;
        }
        let rest = &path_lower[folder_lower.len()..];
        if !rest.starts_with('\\') || rest.len() <= 1 {
            continue;
        }
        let len = folder_lower.len();
        if best.as_ref().is_none_or(|(best_len, _)| len > *best_len) {
            best = Some((len, kind));
        }
    }
    best.map(|(_, kind)| kind)
}

/// Formats a `SYSTEMTIME` as `dd/mm/aaaa hh:mm`.
pub fn format_systemtime(st: &windows::Win32::Foundation::SYSTEMTIME) -> String {
    format!(
        "{:02}/{:02}/{:04} {:02}:{:02}",
        st.wDay, st.wMonth, st.wYear, st.wHour, st.wMinute
    )
}

fn format_filetime_local(filetime: u64) -> Option<String> {
    if filetime == 0 {
        return None;
    }
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let ft = FILETIME {
        dwLowDateTime: filetime as u32,
        dwHighDateTime: (filetime >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    unsafe {
        FileTimeToSystemTime(&ft, &mut utc).ok()?;
    }
    let mut local = SYSTEMTIME::default();
    unsafe {
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
    }
    Some(format_systemtime(&local))
}

/// Current local date/time for `scanned_at`, formatted `dd/mm/aaaa hh:mm`.
pub fn local_datetime() -> String {
    let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format_systemtime(&st)
}

fn path_within(child: &Path, base: &Path) -> bool {
    let child: Vec<String> = child
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect();
    let base: Vec<String> = base
        .components()
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect();
    !base.is_empty() && child.len() >= base.len() && child[..base.len()] == base[..]
}

fn is_inside_recycle_dirs(path: &Path, dirs: &[PathBuf]) -> bool {
    dirs.iter().any(|dir| path_within(path, dir))
}

fn safe_child_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('\\')
        && !name.contains('/')
        && !name.contains('\0')
}

fn scan_entries(roots: &RecoveryRoots) -> Result<(Vec<ScannedEntry>, Vec<String>), String> {
    let mut warnings = Vec::new();
    let mut readable_dirs = 0usize;
    let mut entries_out = Vec::new();
    let mut seen_ids = HashSet::new();

    for dir in &roots.recycle_dirs {
        match fs::symlink_metadata(dir) {
            Ok(meta) => {
                if !meta.is_dir() || is_reparse(&meta) {
                    warnings.push(format!(
                        "No se pudo leer la Papelera de reciclaje en {}: no es un directorio válido",
                        dir.display()
                    ));
                    continue;
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                warnings.push(format!(
                    "No se pudo leer la Papelera de reciclaje en {}: {error}",
                    dir.display()
                ));
                continue;
            }
        }
        let read_dir = match fs::read_dir(dir) {
            Ok(read_dir) => {
                readable_dirs += 1;
                read_dir
            }
            Err(error) => {
                warnings.push(format!(
                    "No se pudo leer la Papelera de reciclaje en {}: {error}",
                    dir.display()
                ));
                continue;
            }
        };

        for dir_entry in read_dir.flatten() {
            let name = dir_entry.file_name().to_string_lossy().to_string();
            if name.len() <= 2 {
                continue;
            }
            let upper = name.to_ascii_uppercase();
            if !upper.starts_with("$I") {
                continue;
            }
            let suffix = &name[2..];
            let info_path = dir.join(&name);
            let info_meta = match fs::symlink_metadata(&info_path) {
                Ok(meta) if is_regular_file(&meta) => meta,
                _ => continue,
            };
            if info_meta.len() < 28 {
                continue;
            }
            let bytes = match fs::read(&info_path) {
                Ok(bytes) => bytes,
                Err(_) => continue,
            };
            let parsed = match parse_info_bytes(&bytes) {
                Ok(parsed) => parsed,
                Err(_) => continue,
            };
            let original_path = match validate_original_path(&parsed.original_path) {
                Ok(path) => path,
                Err(_) => continue,
            };
            let Some(name_os) = original_path.file_name() else {
                continue;
            };
            let file_name = name_os.to_string_lossy().to_string();
            if file_name.is_empty() {
                continue;
            }
            let data_name = format!("$R{suffix}");
            let data_path = dir.join(&data_name);
            let (available, size) = match fs::symlink_metadata(&data_path) {
                Ok(meta) if is_regular_file(&meta) => (true, meta.len()),
                _ => (false, parsed.original_size),
            };
            let id = format!("{}|{}", dir.display(), name);
            if !seen_ids.insert(id.clone()) {
                continue;
            }
            let kind = classify_file_kind(&file_name);
            let folder = classify_known_folder(&parsed.original_path, &roots.known_folders);
            let deleted_at = format_filetime_local(parsed.deleted_filetime);
            let item = RecoveryItem {
                id,
                name: file_name,
                kind,
                original_path: parsed.original_path,
                size,
                deleted_at,
                folder,
                available,
                checked: false,
                status: RecoveryItemStatus::Pending,
            };
            entries_out.push(ScannedEntry {
                item,
                deleted_filetime: parsed.deleted_filetime,
                recycle_dir: dir.clone(),
                info_name: name,
                data_name,
            });
        }
    }

    if readable_dirs == 0 && !warnings.is_empty() {
        return Err(warnings.join("; "));
    }

    entries_out.sort_by(|a, b| {
        b.deleted_filetime
            .cmp(&a.deleted_filetime)
            .then_with(|| a.item.id.cmp(&b.item.id))
    });
    Ok((entries_out, warnings))
}

/// Read-only scan of the configured Recycle Bin directories.
pub fn scan_recycle_items(roots: &RecoveryRoots) -> Result<ScanReport, String> {
    let (entries, warnings) = scan_entries(roots)?;
    Ok(ScanReport {
        items: entries.into_iter().map(|entry| entry.item).collect(),
        warnings,
    })
}

fn suffix_name(file_name: &str, attempt: usize) -> String {
    let tag = if attempt <= 1 {
        " (recuperado)".to_string()
    } else {
        format!(" (recuperado {attempt})")
    };
    match file_name.rfind('.') {
        Some(idx) if idx > 0 && idx + 1 < file_name.len() => {
            format!("{}{}{}", &file_name[..idx], tag, &file_name[idx..])
        }
        _ => format!("{file_name}{tag}"),
    }
}

fn create_unique_destination(dir: &Path, file_name: &str) -> Result<(PathBuf, File), String> {
    for attempt in 0..=MAX_DESTINATION_ATTEMPTS {
        let candidate_name = if attempt == 0 {
            file_name.to_string()
        } else {
            suffix_name(file_name, attempt)
        };
        let candidate = dir.join(&candidate_name);
        match fs::symlink_metadata(&candidate) {
            Ok(_) => continue,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!("No se pudo comprobar el destino: {error}"));
            }
        }
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(format!("No se pudo crear el archivo de destino: {error}"));
            }
        }
    }
    Err("No se encontró un nombre libre en el destino".to_string())
}

fn copy_verified(source: &Path, dest_path: &Path, mut dest: File) -> Result<u64, String> {
    let mut src = File::open(source).map_err(|e| format!("No se pudo abrir el archivo a recuperar: {e}"))?;
    let expected = src
        .metadata()
        .map_err(|e| format!("No se pudo leer el tamaño del archivo a recuperar: {e}"))?
        .len();
    let mut buffer = vec![0u8; COPY_BUFFER_SIZE];
    let mut copied = 0u64;
    loop {
        let read = src
            .read(&mut buffer)
            .map_err(|e| format!("No se pudo leer el archivo a recuperar: {e}"))?;
        if read == 0 {
            break;
        }
        dest.write_all(&buffer[..read])
            .map_err(|e| format!("No se pudo escribir el archivo restaurado: {e}"))?;
        copied += read as u64;
    }
    dest.flush()
        .map_err(|e| format!("No se pudo escribir el archivo restaurado: {e}"))?;
    drop(dest);
    if copied != expected {
        let _ = fs::remove_file(dest_path);
        return Err(format!(
            "La copia restaurada está incompleta ({copied} de {expected} bytes)"
        ));
    }
    Ok(copied)
}

fn restore_one(
    roots: &RecoveryRoots,
    entry: &ScannedEntry,
    destination: RecoveryDestination,
) -> Result<RestoredFile, String> {
    if !roots.recycle_dirs.iter().any(|dir| dir == &entry.recycle_dir) {
        return Err("El origen no pertenece a una Papelera de reciclaje configurada".to_string());
    }
    if !safe_child_name(&entry.info_name) || !safe_child_name(&entry.data_name) {
        return Err("Nombre de archivo de la Papelera no válido".to_string());
    }
    let info_path = entry.recycle_dir.join(&entry.info_name);
    let data_path = entry.recycle_dir.join(&entry.data_name);
    let info_meta = fs::symlink_metadata(&info_path)
        .map_err(|_| "El archivo ya no está en la Papelera de reciclaje".to_string())?;
    if !is_regular_file(&info_meta) {
        return Err("El archivo ya no está en la Papelera de reciclaje".to_string());
    }
    let data_meta = match fs::symlink_metadata(&data_path) {
        Ok(meta) if is_regular_file(&meta) => meta,
        _ => {
            return Err(
                "No hay datos ($R) para este elemento en la Papelera de reciclaje".to_string(),
            );
        }
    };
    let bytes = fs::read(&info_path)
        .map_err(|e| format!("No se pudo leer la información del archivo en la Papelera: {e}"))?;
    let parsed = parse_info_bytes(&bytes)
        .map_err(|e| format!("La información del archivo en la Papelera no es válida: {e}"))?;
    let original_path = validate_original_path(&parsed.original_path)?;
    let Some(file_name) = original_path
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::to_string)
    else {
        return Err("La ruta original no tiene un nombre de archivo válido".to_string());
    };
    if !safe_child_name(&file_name) {
        return Err("La ruta original no tiene un nombre de archivo válido".to_string());
    }

    let (dest_dir, dest_file_name) = match destination {
        RecoveryDestination::Original => {
            let parent = original_path
                .parent()
                .ok_or_else(|| "La ruta original no tiene carpeta de destino".to_string())?;
            if is_inside_recycle_dirs(parent, &roots.recycle_dirs) {
                return Err(
                    "La ruta original apunta dentro de la Papelera de reciclaje".to_string(),
                );
            }
            fs::create_dir_all(parent)
                .map_err(|e| format!("No se pudo crear la carpeta de destino: {e}"))?;
            (parent.to_path_buf(), file_name)
        }
        RecoveryDestination::RecoveredFolder => {
            let dir = roots
                .recovered_dir
                .as_ref()
                .ok_or_else(|| "No se pudo resolver la carpeta de recuperación".to_string())?;
            if is_inside_recycle_dirs(dir, &roots.recycle_dirs) {
                return Err(
                    "La carpeta de recuperación no puede estar dentro de la Papelera de reciclaje"
                        .to_string(),
                );
            }
            (dir.clone(), file_name)
        }
    };

    let (dest_path, dest_file) = create_unique_destination(&dest_dir, &dest_file_name)?;
    let copied = match copy_verified(&data_path, &dest_path, dest_file) {
        Ok(copied) => copied,
        Err(error) => {
            let _ = fs::remove_file(&dest_path);
            return Err(error);
        }
    };
    if let Err(error) = fs::remove_file(&info_path) {
        let _ = fs::remove_file(&dest_path);
        return Err(format!(
            "No se pudo quitar el archivo de la Papelera de reciclaje: {error}"
        ));
    }
    // After removing $I the data file is an orphan that this engine does not
    // list; a failure to remove $R does not invalidate the verified copy.
    let _ = fs::remove_file(&data_path);
    let _ = data_meta;
    Ok(RestoredFile {
        destination: dest_path.to_string_lossy().to_string(),
        bytes: copied,
    })
}

/// Restores the selected Recycle Bin IDs after re-scanning and re-validating
/// every source. `Err` is only returned for fatal destination configuration
/// errors before processing any element.
pub fn restore_items(
    roots: &RecoveryRoots,
    ids: &[String],
    destination: RecoveryDestination,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Vec<RestoreOutcome>, String> {
    if destination == RecoveryDestination::RecoveredFolder {
        let dir = roots.recovered_dir.as_ref().ok_or_else(|| {
            "No se pudo resolver la carpeta de recuperación (%USERPROFILE%\\Recuperados)."
                .to_string()
        })?;
        if is_inside_recycle_dirs(dir, &roots.recycle_dirs) {
            return Err(
                "La carpeta de recuperación no puede estar dentro de la Papelera de reciclaje"
                    .to_string(),
            );
        }
        match fs::symlink_metadata(dir) {
            Ok(meta) => {
                if !meta.is_dir() || is_reparse(&meta) {
                    return Err(format!(
                        "La carpeta de recuperación no es un directorio válido: {}",
                        dir.display()
                    ));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!(
                    "No se pudo comprobar la carpeta de recuperación: {error}"
                ));
            }
        }
    }

    let (entries, _warnings) = scan_entries(roots)?;
    let map: HashMap<String, ScannedEntry> = entries
        .into_iter()
        .map(|entry| (entry.item.id.clone(), entry))
        .collect();

    if destination == RecoveryDestination::RecoveredFolder
        && ids
            .iter()
            .any(|id| map.get(id).is_some_and(|entry| entry.item.available))
    {
        let dir = roots.recovered_dir.as_ref().expect("validated above");
        if let Err(error) = fs::create_dir_all(dir) {
            return Err(format!(
                "No se pudo crear la carpeta de recuperación: {error}"
            ));
        }
    }

    let total = ids.len();
    let mut outcomes = Vec::with_capacity(total);
    for (index, id) in ids.iter().enumerate() {
        let result = match map.get(id) {
            Some(entry) if entry.item.available => restore_one(roots, entry, destination),
            Some(_) => {
                Err("No hay datos ($R) para este elemento en la Papelera de reciclaje".to_string())
            }
            None => Err("El archivo ya no está en la Papelera de reciclaje".to_string()),
        };
        outcomes.push(RestoreOutcome {
            id: id.clone(),
            result,
        });
        progress(index + 1, total);
    }
    Ok(outcomes)
}

mod win32 {
    use super::{PathBuf, is_reparse};
    use std::ffi::c_void;

    use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree};
    use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDriveStringsW};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows::core::{PCWSTR, PWSTR};

    const DRIVE_REMOVABLE: u32 = 2;
    const DRIVE_FIXED: u32 = 3;

    struct HandleGuard(HANDLE);

    impl Drop for HandleGuard {
        fn drop(&mut self) {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    fn to_wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub(super) fn current_user_sid_string() -> Result<String, String> {
        unsafe {
            let mut raw_token = HANDLE::default();
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw_token)
                .map_err(|e| format!("No se pudo abrir el token del usuario actual: {e}"))?;
            let token = HandleGuard(raw_token);

            let mut needed = 0u32;
            let _ = GetTokenInformation(token.0, TokenUser, None, 0, &mut needed);
            if needed == 0 {
                return Err("Windows no devolvió el SID del usuario actual".to_string());
            }
            let mut buffer = vec![0u8; needed as usize];
            GetTokenInformation(
                token.0,
                TokenUser,
                Some(buffer.as_mut_ptr() as *mut c_void),
                needed,
                &mut needed,
            )
            .map_err(|e| format!("No se pudo leer el SID del usuario actual: {e}"))?;
            if (needed as usize) < std::mem::size_of::<TOKEN_USER>()
                || needed as usize > buffer.len()
            {
                return Err("Respuesta de SID inválida".to_string());
            }
            let token_user = std::ptr::read_unaligned(buffer.as_ptr() as *const TOKEN_USER);
            let mut raw_sid = PWSTR::null();
            ConvertSidToStringSidW(token_user.User.Sid, &mut raw_sid)
                .map_err(|e| format!("No se pudo convertir el SID del usuario: {e}"))?;
            let sid_string = raw_sid.to_string();
            let _ = LocalFree(Some(HLOCAL(raw_sid.0 as *mut c_void)));
            sid_string.map_err(|_| "No se pudo leer el SID del usuario actual".to_string())
        }
    }

    pub(super) fn discover_user_recycle_dirs(sid: &str) -> Result<Vec<PathBuf>, String> {
        let mut roots = Vec::new();
        unsafe {
            let mut buf = vec![0u16; 512];
            let mut needed = GetLogicalDriveStringsW(Some(&mut buf)) as usize;
            if needed == 0 {
                return Err("Windows no devolvió unidades locales".to_string());
            }
            if needed >= buf.len() {
                buf = vec![0u16; needed + 1];
                needed = GetLogicalDriveStringsW(Some(&mut buf)) as usize;
                if needed == 0 {
                    return Err("Windows no devolvió unidades locales".to_string());
                }
            }
            let limit = needed.min(buf.len());
            let mut start = 0usize;
            let mut i = 0usize;
            while i < limit {
                if buf[i] == 0 {
                    if i > start {
                        roots.push(String::from_utf16_lossy(&buf[start..i]));
                    }
                    start = i + 1;
                }
                i += 1;
            }
        }

        let mut dirs = Vec::new();
        for root in roots {
            let wide_root = to_wide(&root);
            let drive_type = unsafe { GetDriveTypeW(PCWSTR(wide_root.as_ptr())) };
            if drive_type != DRIVE_FIXED && drive_type != DRIVE_REMOVABLE {
                continue;
            }
            let bin = PathBuf::from(&root)
                .join("$Recycle.Bin")
                .join(sid);
            match std::fs::symlink_metadata(&bin) {
                Ok(meta) => {
                    if meta.is_dir() && !is_reparse(&meta) {
                        dirs.push(bin);
                    }
                }
                Err(_) => continue,
            }
        }
        Ok(dirs)
    }

    pub(super) fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
        unsafe {
            use windows::Win32::System::Com::CoTaskMemFree;
            use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};
            let pw = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
            let path = pw.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(pw.0 as *const c_void));
            path
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    use windows::Win32::Foundation::SYSTEMTIME;

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TestDir {
        path: PathBuf,
    }

    impl TestDir {
        fn new(label: &str) -> Self {
            let n = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "ccleaner_recovery_test_{label}_{}_{}_{}",
                std::process::id(),
                n,
                nanos
            ));
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            clear_readonly(&self.path);
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn clear_readonly(path: &Path) {
        if let Ok(meta) = fs::symlink_metadata(path) {
            if meta.is_dir() {
                if let Ok(entries) = fs::read_dir(path) {
                    for entry in entries.flatten() {
                        clear_readonly(&entry.path());
                    }
                }
            } else {
                let mut perms = meta.permissions();
                if perms.readonly() {
                    perms.set_readonly(false);
                    let _ = fs::set_permissions(path, perms);
                }
            }
        }
    }

    fn info_bytes_with_version(
        version: u64,
        path: &str,
        size: u64,
        filetime: u64,
    ) -> Vec<u8> {
        let utf16: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let mut out = Vec::new();
        out.extend_from_slice(&version.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&filetime.to_le_bytes());
        out.extend_from_slice(&(utf16.len() as u32).to_le_bytes());
        for unit in utf16 {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        out
    }

    fn info_bytes(path: &str, size: u64, filetime: u64) -> Vec<u8> {
        info_bytes_with_version(2, path, size, filetime)
    }

    fn write_article(
        bin: &Path,
        suffix: &str,
        original_path: &str,
        content: &[u8],
        declared_size: u64,
        filetime: u64,
    ) -> String {
        let info_name = format!("$I{suffix}");
        let data_name = format!("$R{suffix}");
        fs::write(bin.join(&info_name), info_bytes(original_path, declared_size, filetime))
            .unwrap();
        fs::write(bin.join(&data_name), content).unwrap();
        format!("{}|{}", bin.display(), info_name)
    }

    fn roots_for(sandbox: &TestDir, bins: Vec<PathBuf>) -> RecoveryRoots {
        RecoveryRoots {
            recycle_dirs: bins,
            recovered_dir: Some(sandbox.path().join("Recuperados")),
            known_folders: KnownFolders::default(),
        }
    }

    fn filetime_for_seconds(seconds: u64) -> u64 {
        116_444_736_000_000_000u64 + seconds * 10_000_000
    }

    #[test]
    fn parses_info_versions_and_unicode_paths() {
        let path = "C:\\Users\\Ana\\Documentos\\informe año 2026.pdf";
        for version in [1u64, 2u64] {
            let bytes = info_bytes_with_version(version, path, 1234, 42);
            let parsed = parse_info_bytes(&bytes).unwrap();
            assert_eq!(parsed.original_path, path);
            assert_eq!(parsed.original_size, 1234);
            assert_eq!(parsed.deleted_filetime, 42);
        }
    }

    #[test]
    fn rejects_malformed_info_files() {
        let valid = info_bytes("C:\\Users\\Ana\\archivo.txt", 10, 99);
        assert!(parse_info_bytes(&valid[..27]).is_err());
        assert!(parse_info_bytes(&valid[..valid.len() - 2]).is_err());

        let bad_version = info_bytes_with_version(3, "C:\\Users\\Ana\\archivo.txt", 1, 1);
        assert!(parse_info_bytes(&bad_version).is_err());
        let zero_version = info_bytes_with_version(0, "C:\\Users\\Ana\\archivo.txt", 1, 1);
        assert!(parse_info_bytes(&zero_version).is_err());

        let mut zero_len = valid.clone();
        zero_len[24..28].copy_from_slice(&0u32.to_le_bytes());
        assert!(parse_info_bytes(&zero_len).is_err());

        let mut huge_len = valid.clone();
        huge_len[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse_info_bytes(&huge_len).is_err());

        let mut invalid_utf16 = valid.clone();
        invalid_utf16[28..30].copy_from_slice(&0xD800u16.to_le_bytes());
        assert!(parse_info_bytes(&invalid_utf16).is_err());

        let inner_nul = info_bytes("C:\\Users\\Ana\\archivo\0.txt", 1, 1);
        assert!(parse_info_bytes(&inner_nul).is_err());

        let invalid_path = info_bytes("C:\\Users\\..\\secreto.txt", 1, 1);
        assert!(parse_info_bytes(&invalid_path).is_err());
    }

    #[test]
    fn validates_original_paths() {
        for ok in [
            "C:\\Users\\Ana\\Documents\\informe.pdf",
            "d:\\Fotos\\a.b.jpg",
            "C:\\Users\\Ana\\archivo con espacios.docx",
            "C:\\Users\\Ana\\año.txt",
        ] {
            assert!(validate_original_path(ok).is_ok(), "should accept {ok}");
        }
        for bad in [
            "",
            "C:x",
            "C:",
            "\\\\.\\C:\\archivo.txt",
            "\\\\?\\C:\\archivo.txt",
            "\\\\servidor\\share\\archivo.txt",
            "C:/Users/Ana/archivo.txt",
            "C:\\Users\\..\\archivo.txt",
            "C:\\Users\\.\\archivo.txt",
            "C:\\Users\\\\archivo.txt",
            "C:\\Users\\archivo.txt\\",
            "C:\\Users\\archivo.txt:stream",
            "C:\\Users\\bad?.txt",
            "C:\\Users\\tab\ta.txt",
            "C:\\CON.txt",
            "C:\\carpeta\\LPT1",
            "C:\\carpeta\\NUL",
        ] {
            assert!(validate_original_path(bad).is_err(), "should reject {bad}");
        }
    }

    #[test]
    fn classifies_file_kinds_by_extension() {
        assert_eq!(classify_file_kind("foto.JPG"), FileKind::Image);
        assert_eq!(classify_file_kind("diseño.svg"), FileKind::Image);
        assert_eq!(classify_file_kind("informe.pdf"), FileKind::Document);
        assert_eq!(classify_file_kind("hoja.XLSX"), FileKind::Document);
        assert_eq!(classify_file_kind("video.mp4"), FileKind::Video);
        assert_eq!(classify_file_kind("cancion.MP3"), FileKind::Audio);
        assert_eq!(classify_file_kind("backup.tar.gz"), FileKind::Archive);
        assert_eq!(classify_file_kind("proyecto.rar"), FileKind::Archive);
        assert_eq!(classify_file_kind("LEEME"), FileKind::Other);
        assert_eq!(classify_file_kind("desconocido.xyz"), FileKind::Other);
        assert_eq!(classify_file_kind(".gitignore"), FileKind::Other);
        assert_eq!(classify_file_kind("archivo."), FileKind::Other);
    }

    #[test]
    fn classifies_known_folders_by_prefix_and_specificity() {
        let folders = KnownFolders {
            desktop: Some(PathBuf::from("C:\\Users\\Ana\\OneDrive\\Desktop")),
            documents: Some(PathBuf::from("C:\\Users\\Ana\\Documents")),
            downloads: Some(PathBuf::from("C:\\Users\\Ana\\Downloads")),
            pictures: Some(PathBuf::from("C:\\Users\\Ana\\Documents\\Pics")),
            music: Some(PathBuf::from("C:\\Users\\Ana\\Music")),
            videos: None,
        };
        assert_eq!(
            classify_known_folder("c:\\users\\ana\\onedrive\\desktop\\foto.jpg", &folders),
            Some(RecoveryFolder::Desktop)
        );
        assert_eq!(
            classify_known_folder("C:\\Users\\Ana\\Documents\\Pics\\a.png", &folders),
            Some(RecoveryFolder::Pictures)
        );
        assert_eq!(
            classify_known_folder("C:\\Users\\Ana\\Documents\\informe.pdf", &folders),
            Some(RecoveryFolder::Documents)
        );
        assert_eq!(
            classify_known_folder("C:\\Users\\Ana\\Documents2\\informe.pdf", &folders),
            None
        );
        assert_eq!(
            classify_known_folder("C:\\Users\\Ana\\Downloads\\setup.exe", &folders),
            Some(RecoveryFolder::Downloads)
        );
        assert_eq!(
            classify_known_folder("D:\\Vídeos\\clip.mp4", &folders),
            None
        );
    }

    #[test]
    fn formats_systemtime_and_local_datetime() {
        let st = SYSTEMTIME {
            wYear: 2026,
            wMonth: 12,
            wDayOfWeek: 6,
            wDay: 26,
            wHour: 14,
            wMinute: 5,
            wSecond: 9,
            wMilliseconds: 0,
        };
        assert_eq!(format_systemtime(&st), "26/12/2026 14:05");
        assert_eq!(format_filetime_local(0), None);
        let now = local_datetime();
        assert_eq!(now.len(), 16, "unexpected local datetime: {now}");
    }

    #[test]
    fn scans_real_recycle_layout_without_touching_host() {
        let sandbox = TestDir::new("scan");
        let bin_c = sandbox.path().join("bin_c");
        let bin_d = sandbox.path().join("bin_d");
        fs::create_dir_all(&bin_c).unwrap();
        fs::create_dir_all(&bin_d).unwrap();
        let desktop = sandbox.path().join("Desktop");
        let documents = sandbox.path().join("Documents");
        fs::create_dir_all(&desktop).unwrap();
        fs::create_dir_all(&documents).unwrap();

        // Available image, newer deletion.
        let id_img = write_article(
            &bin_c,
            "AAA.jpg",
            &desktop.join("foto.jpg").to_string_lossy(),
            b"imagen-real",
            999,
            filetime_for_seconds(2_000_000),
        );
        // Available document, older deletion.
        let id_doc = write_article(
            &bin_d,
            "BBB.pdf",
            &documents.join("informe.pdf").to_string_lossy(),
            b"documento",
            10,
            filetime_for_seconds(1_000_000),
        );
        // Metadata without data file.
        fs::write(
            bin_c.join("$ICCC.png"),
            info_bytes(
                &documents.join("sin_datos.png").to_string_lossy(),
                555,
                filetime_for_seconds(1_500_000),
            ),
        )
        .unwrap();
        // Ignored junk: desktop.ini, orphan $R, malformed $I, directory $I.
        fs::write(bin_c.join("desktop.ini"), b"junk").unwrap();
        fs::write(bin_c.join("$RORPHAN.zip"), b"orphan").unwrap();
        fs::write(bin_c.join("$IBAD.bin"), b"short").unwrap();
        fs::create_dir(bin_c.join("$IDIR.txt")).unwrap();

        let roots = RecoveryRoots {
            recycle_dirs: vec![bin_c.clone(), bin_d.clone(), bin_c.clone()],
            recovered_dir: Some(sandbox.path().join("Recuperados")),
            known_folders: KnownFolders {
                desktop: Some(desktop.clone()),
                documents: Some(documents.clone()),
                ..KnownFolders::default()
            },
        };
        let report = scan_recycle_items(&roots).unwrap();
        assert!(report.warnings.is_empty());
        assert_eq!(report.items.len(), 3);

        let img = report.items.iter().find(|i| i.id == id_img).unwrap();
        assert!(img.available);
        assert_eq!(img.name, "foto.jpg");
        assert_eq!(img.kind, FileKind::Image);
        assert_eq!(img.folder, Some(RecoveryFolder::Desktop));
        assert_eq!(img.size, b"imagen-real".len() as u64);
        assert_eq!(img.original_path, desktop.join("foto.jpg").to_string_lossy());
        assert!(img.deleted_at.is_some());
        assert!(!img.checked);
        assert_eq!(img.status, RecoveryItemStatus::Pending);
        assert!(!img.id.contains("AAA.jpg") || img.id.contains("$IAAA.jpg"));

        let doc = report.items.iter().find(|i| i.id == id_doc).unwrap();
        assert_eq!(doc.folder, Some(RecoveryFolder::Documents));
        assert_eq!(doc.kind, FileKind::Document);
        assert!(doc.available);

        let missing = report
            .items
            .iter()
            .find(|i| i.name == "sin_datos.png")
            .unwrap();
        assert!(!missing.available);
        assert_eq!(missing.size, 555);
        assert_eq!(missing.kind, FileKind::Image);

        // Sorted by raw FILETIME descending; duplicate recycle dir deduped.
        assert_eq!(report.items[0].id, id_img);
        assert_eq!(report.items[1].name, "sin_datos.png");
        assert_eq!(report.items[2].id, id_doc);
    }

    #[test]
    fn scan_handles_missing_dirs_errors_and_malformed_entries() {
        let sandbox = TestDir::new("scan_errors");
        let valid = sandbox.path().join("bin_valid");
        fs::create_dir_all(&valid).unwrap();
        let not_a_dir = sandbox.path().join("not_a_dir");
        fs::write(&not_a_dir, b"file").unwrap();

        // Missing dirs are silently omitted; empty list is a valid empty scan.
        let empty_roots = RecoveryRoots {
            recycle_dirs: vec![sandbox.path().join("does_not_exist")],
            recovered_dir: None,
            known_folders: KnownFolders::default(),
        };
        let report = scan_recycle_items(&empty_roots).unwrap();
        assert!(report.items.is_empty());
        assert!(report.warnings.is_empty());

        // A configured path that is not a directory is a warning when another
        // bin is readable, and a fatal error when none is readable.
        let only_bad = RecoveryRoots {
            recycle_dirs: vec![not_a_dir.clone()],
            recovered_dir: None,
            known_folders: KnownFolders::default(),
        };
        let err = scan_recycle_items(&only_bad).unwrap_err();
        assert!(err.contains("Papelera"), "unexpected error: {err}");

        fs::write(
            valid.join("$IGOOD.txt"),
            info_bytes("C:\\Users\\Ana\\ok.txt", 3, 5),
        )
        .unwrap();
        fs::write(valid.join("$RGOOD.txt"), b"abc").unwrap();
        fs::write(valid.join("$IBAD.txt"), b"malformed").unwrap();
        // File with a valid $I but invalid relative path is skipped.
        fs::write(
            valid.join("$IREL.txt"),
            info_bytes("relative\\file.txt", 1, 9),
        )
        .unwrap();
        fs::write(valid.join("$RREL.txt"), b"x").unwrap();
        let mixed = RecoveryRoots {
            recycle_dirs: vec![not_a_dir, valid],
            recovered_dir: None,
            known_folders: KnownFolders::default(),
        };
        let report = scan_recycle_items(&mixed).unwrap();
        assert_eq!(report.items.len(), 1);
        assert_eq!(report.items[0].name, "ok.txt");
        assert_eq!(report.warnings.len(), 1);
    }

    #[test]
    fn restores_to_original_location_and_removes_recycle_pair() {
        let sandbox = TestDir::new("restore_original");
        let bin = sandbox.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let original = sandbox.path().join("Documentos").join("foto.jpg");
        let id = write_article(
            &bin,
            "AAA.jpg",
            &original.to_string_lossy(),
            b"contenido-real",
            99,
            filetime_for_seconds(100),
        );
        let roots = roots_for(&sandbox, vec![bin.clone()]);
        let mut progress = Vec::new();
        let outcomes =
            restore_items(&roots, &[id.clone()], RecoveryDestination::Original, &mut |d, t| {
                progress.push((d, t));
            })
            .unwrap();
        assert_eq!(progress, vec![(1, 1)]);
        assert_eq!(outcomes.len(), 1);
        let restored = outcomes[0].result.clone().unwrap();
        assert_eq!(restored.bytes, b"contenido-real".len() as u64);
        assert_eq!(PathBuf::from(&restored.destination), original);
        assert_eq!(fs::read(&original).unwrap(), b"contenido-real");
        assert!(!bin.join("$IAAA.jpg").exists());
        assert!(!bin.join("$RAAA.jpg").exists());
        assert!(scan_recycle_items(&roots).unwrap().items.is_empty());
    }

    #[test]
    fn restore_never_overwrites_and_uses_deterministic_suffixes() {
        let sandbox = TestDir::new("restore_collisions");
        let bin = sandbox.path().join("bin");
        let dir = sandbox.path().join("Descargas");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(&dir).unwrap();
        let original = dir.join("foto.jpg");
        fs::write(&original, b"existente").unwrap();

        let id1 = write_article(
            &bin,
            "TWO1.jpg",
            &original.to_string_lossy(),
            b"nuevo-1",
            1,
            10,
        );
        let id2 = write_article(
            &bin,
            "TWO2.jpg",
            &original.to_string_lossy(),
            b"nuevo-2",
            1,
            20,
        );
        let multi = dir.join("informe.final.pdf");
        let id3 = write_article(
            &bin,
            "TWO3.pdf",
            &multi.to_string_lossy(),
            b"pdf",
            1,
            30,
        );
        let sin_ext = dir.join("notas");
        let id4 = write_article(
            &bin,
            "TWO4",
            &sin_ext.to_string_lossy(),
            b"notas",
            1,
            40,
        );
        fs::write(&multi, b"existente-pdf").unwrap();
        fs::write(&sin_ext, b"existente-notas").unwrap();
        let roots = roots_for(&sandbox, vec![bin.clone()]);

        let outcomes = restore_items(
            &roots,
            &[id1, id2, id3, id4],
            RecoveryDestination::Original,
            &mut |_, _| {},
        )
        .unwrap();
        let dests: Vec<String> = outcomes
            .iter()
            .map(|o| o.result.as_ref().unwrap().destination.clone())
            .collect();
        assert_eq!(PathBuf::from(&dests[0]), dir.join("foto (recuperado).jpg"));
        assert_eq!(PathBuf::from(&dests[1]), dir.join("foto (recuperado 2).jpg"));
        assert_eq!(
            PathBuf::from(&dests[2]),
            dir.join("informe.final (recuperado).pdf")
        );
        assert_eq!(PathBuf::from(&dests[3]), dir.join("notas (recuperado)"));

        assert_eq!(fs::read(&original).unwrap(), b"existente");
        assert_eq!(fs::read(dir.join("foto (recuperado).jpg")).unwrap(), b"nuevo-1");
        assert_eq!(fs::read(dir.join("foto (recuperado 2).jpg")).unwrap(), b"nuevo-2");
        assert_eq!(fs::read(dir.join("informe.final.pdf")).unwrap(), b"existente-pdf");
        assert_eq!(fs::read(&sin_ext).unwrap(), b"existente-notas");
        assert_eq!(fs::read(dir.join("notas (recuperado)")).unwrap(), b"notas");
    }

    #[test]
    fn restores_to_recovered_folder_flattening_paths() {
        let sandbox = TestDir::new("restore_folder");
        let bin = sandbox.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        // Original path deliberately points to a nonexistent folder.
        let original = sandbox.path().join("no_existe").join("sub").join("año.txt");
        let id = write_article(
            &bin,
            "FLDR.txt",
            &original.to_string_lossy(),
            b"copia",
            1,
            1,
        );
        let roots = roots_for(&sandbox, vec![bin.clone()]);
        let mut progress = Vec::new();
        let outcomes = restore_items(
            &roots,
            &[id],
            RecoveryDestination::RecoveredFolder,
            &mut |d, t| progress.push((d, t)),
        )
        .unwrap();
        assert_eq!(progress, vec![(1, 1)]);
        let restored = outcomes[0].result.clone().unwrap();
        let recovered_dir = sandbox.path().join("Recuperados");
        assert_eq!(
            PathBuf::from(&restored.destination),
            recovered_dir.join("año.txt")
        );
        assert_eq!(fs::read(recovered_dir.join("año.txt")).unwrap(), b"copia");
        assert!(!original.exists());
        assert!(!bin.join("$IFLDR.txt").exists());
        assert!(!bin.join("$RFLDR.txt").exists());
    }

    #[test]
    fn folder_destination_fatal_errors_happen_before_processing() {
        let sandbox = TestDir::new("folder_fatal");
        let bin = sandbox.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let id = write_article(
            &bin,
            "FAT1.txt",
            &sandbox.path().join("origen.txt").to_string_lossy(),
            b"x",
            1,
            1,
        );

        let no_dir = RecoveryRoots {
            recycle_dirs: vec![bin.clone()],
            recovered_dir: None,
            known_folders: KnownFolders::default(),
        };
        let mut called = false;
        let err = restore_items(
            &no_dir,
            &[id.clone()],
            RecoveryDestination::RecoveredFolder,
            &mut |_, _| called = true,
        )
        .unwrap_err();
        assert!(err.contains("carpeta de recuperación"), "unexpected error: {err}");
        assert!(!called);
        assert!(bin.join("$IFAT1.txt").exists());

        let a_file = sandbox.path().join("recovered_is_file");
        fs::write(&a_file, b"no soy carpeta").unwrap();
        let file_roots = RecoveryRoots {
            recycle_dirs: vec![bin.clone()],
            recovered_dir: Some(a_file),
            known_folders: KnownFolders::default(),
        };
        let err = restore_items(
            &file_roots,
            &[id.clone()],
            RecoveryDestination::RecoveredFolder,
            &mut |_, _| called = true,
        )
        .unwrap_err();
        assert!(err.contains("directorio válido"), "unexpected error: {err}");
        assert!(!called);

        let inside = RecoveryRoots {
            recycle_dirs: vec![bin.clone()],
            recovered_dir: Some(bin.join("Recuperados")),
            known_folders: KnownFolders::default(),
        };
        let err = restore_items(
            &inside,
            &[id.clone()],
            RecoveryDestination::RecoveredFolder,
            &mut |_, _| called = true,
        )
        .unwrap_err();
        assert!(err.contains("dentro de la Papelera"), "unexpected error: {err}");
        assert!(!called);
        assert!(bin.join("$IFAT1.txt").exists());
        assert!(bin.join("$RFAT1.txt").exists());
    }

    #[test]
    fn isolate_item_errors_and_missing_data_or_stale_ids() {
        let sandbox = TestDir::new("item_errors");
        let bin = sandbox.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        // Item whose original folder is blocked by an existing regular file.
        let blocked_root = sandbox.path().join("bloqueado");
        fs::write(&blocked_root, b"archivo que bloquea la carpeta").unwrap();
        let id_blocked = write_article(
            &bin,
            "ERR1.txt",
            &blocked_root.join("sub").join("uno.txt").to_string_lossy(),
            b"uno",
            1,
            10,
        );
        let id_ok = write_article(
            &bin,
            "ERR2.txt",
            &sandbox.path().join("bien").join("dos.txt").to_string_lossy(),
            b"dos",
            1,
            20,
        );
        // Metadata without data.
        fs::write(
            bin.join("$IERR3.txt"),
            info_bytes(
                &sandbox.path().join("sin_datos.txt").to_string_lossy(),
                4,
                30,
            ),
        )
        .unwrap();

        let roots = roots_for(&sandbox, vec![bin.clone()]);
        let report = scan_recycle_items(&roots).unwrap();
        let id_no_data = report
            .items
            .iter()
            .find(|i| i.name == "sin_datos.txt")
            .unwrap()
            .id
            .clone();

        let mut progress = Vec::new();
        let outcomes = restore_items(
            &roots,
            &[
                id_blocked.clone(),
                "id-inexistente".to_string(),
                id_no_data.clone(),
                id_ok.clone(),
            ],
            RecoveryDestination::Original,
            &mut |d, t| progress.push((d, t)),
        )
        .unwrap();
        assert_eq!(progress, vec![(1, 4), (2, 4), (3, 4), (4, 4)]);
        assert_eq!(outcomes.len(), 4);
        assert!(outcomes[0].result.is_err());
        assert!(outcomes[1].result.as_ref().unwrap_err().contains("ya no está"));
        assert!(outcomes[2].result.as_ref().unwrap_err().contains("datos"));
        assert!(outcomes[3].result.is_ok());
        assert_eq!(
            fs::read(sandbox.path().join("bien").join("dos.txt")).unwrap(),
            b"dos"
        );
        // Blocked/unavailable items stay intact in the Recycle Bin.
        assert!(bin.join("$IERR1.txt").exists());
        assert!(bin.join("$RERR1.txt").exists());
        assert!(bin.join("$IERR3.txt").exists());
        assert!(!bin.join("$RERR3.txt").exists());
        // Successfully restored pair was removed.
        assert!(!bin.join("$IERR2.txt").exists());
        assert!(!bin.join("$RERR2.txt").exists());

        // Already restored/absent items must not create the recovery folder.
        let recovered_dir = sandbox.path().join("Recuperados");
        assert!(!recovered_dir.exists());
        let outcomes = restore_items(
            &roots,
            &[id_no_data],
            RecoveryDestination::RecoveredFolder,
            &mut |_, _| {},
        )
        .unwrap();
        assert!(outcomes[0].result.is_err());
        assert!(!recovered_dir.exists());
    }

    #[test]
    fn rollback_when_info_file_cannot_be_deleted() {
        let sandbox = TestDir::new("rollback");
        let bin = sandbox.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let original = sandbox.path().join("original").join("bloqueado.txt");
        let id = write_article(
            &bin,
            "RO1.txt",
            &original.to_string_lossy(),
            b"contenido",
            1,
            1,
        );
        let info_path = bin.join("$IRO1.txt");
        // Hold the $I file open without FILE_SHARE_DELETE so removing it fails
        // after the copy, exercising the rollback path inside the sandbox.
        let wide: Vec<u16> = info_path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let locked = unsafe {
            windows::Win32::Storage::FileSystem::CreateFileW(
                windows::core::PCWSTR(wide.as_ptr()),
                windows::Win32::Storage::FileSystem::FILE_GENERIC_READ.0,
                windows::Win32::Storage::FileSystem::FILE_SHARE_READ
                    | windows::Win32::Storage::FileSystem::FILE_SHARE_WRITE,
                None,
                windows::Win32::Storage::FileSystem::OPEN_EXISTING,
                windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL,
                None,
            )
            .unwrap()
        };

        let roots = roots_for(&sandbox, vec![bin.clone()]);
        let outcomes = restore_items(
            &roots,
            &[id],
            RecoveryDestination::Original,
            &mut |_, _| {},
        )
        .unwrap();
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(locked);
        }
        let err = outcomes[0].result.as_ref().unwrap_err();
        assert!(err.contains("quitar el archivo de la Papelera"), "unexpected: {err}");
        // Rolled back: no partial/new destination file, Recycle Bin intact.
        assert!(!original.exists());
        assert!(info_path.exists());
        assert!(bin.join("$RRO1.txt").exists());
    }

    #[test]
    fn rejects_stale_id_and_empty_selection() {
        let sandbox = TestDir::new("empty");
        let bin = sandbox.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let roots = roots_for(&sandbox, vec![bin]);
        let outcomes = restore_items(
            &roots,
            &["missing".to_string()],
            RecoveryDestination::Original,
            &mut |d, t| {
                assert_eq!((d, t), (1, 1));
            },
        )
        .unwrap();
        assert!(outcomes[0].result.is_err());
        let empty = restore_items(&roots, &[], RecoveryDestination::Original, &mut |_, _| {
            panic!("progress should not be called without ids");
        })
        .unwrap();
        assert!(empty.is_empty());
    }

    #[test]
    fn copy_is_binary_exact_across_buffer_boundary() {
        let sandbox = TestDir::new("binary");
        let bin = sandbox.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let content: Vec<u8> = (0..(COPY_BUFFER_SIZE * 2 + 17))
            .map(|i| (i % 251) as u8)
            .collect();
        let original = sandbox.path().join("grande.bin");
        let id = write_article(
            &bin,
            "BIG1.bin",
            &original.to_string_lossy(),
            &content,
            content.len() as u64,
            1,
        );
        let roots = roots_for(&sandbox, vec![bin]);
        let outcomes = restore_items(
            &roots,
            &[id],
            RecoveryDestination::Original,
            &mut |_, _| {},
        )
        .unwrap();
        let restored = outcomes[0].result.clone().unwrap();
        assert_eq!(restored.bytes, content.len() as u64);
        assert_eq!(fs::read(&original).unwrap(), content);
    }
}
