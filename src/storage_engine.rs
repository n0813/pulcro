//! Real read-only local storage inventory engine and «Optimizar unidades» launcher.
//!
//! Production enumerates local drive letters with Win32 APIs (read-only):
//! `GetLogicalDriveStringsW`, `GetDriveTypeW`, `GetVolumeInformationW`,
//! `GetDiskFreeSpaceExW` and `DeviceIoControl(IOCTL_STORAGE_QUERY_PROPERTY)` for
//! bus type, seek penalty (SSD/HDD) and TRIM support. The app never
//! defragments, runs TRIM, analyzes fragmentation or elevates privileges. Its
//! only side effects are writing a CSV report under
//! `%LOCALAPPDATA%\Pulcro\storage-reports` and opening Windows
//! «Optimizar unidades» (`dfrgui.exe`) through `ShellExecuteW`.
//!
//! Tests use `FakeVolumeOps`, pure normalization/classification helpers and
//! temporary report directories; they never call `Win32VolumeOps`,
//! `ShellExecuteW`, host drive APIs or production report paths.

use std::path::PathBuf;

use crate::model::{Volume, VolumeKind};

const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOTE: u32 = 4;
const DRIVE_CDROM: u32 = 5;

const MONTHS: [&str; 12] = [
    "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic",
];

// ---------------------------------------------------------------------------
// Roots, raw backend data and traits
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct StorageRoots {
    /// `%LOCALAPPDATA%\Pulcro\storage-reports` in production; temporary
    /// directory in tests. Empty when `%LOCALAPPDATA%` could not be resolved.
    pub report_dir: PathBuf,
}

impl StorageRoots {
    pub fn production() -> Self {
        let report_dir = match std::env::var_os("LOCALAPPDATA") {
            Some(v) if !v.is_empty() => PathBuf::from(v)
                .join("Pulcro")
                .join("storage-reports"),
            _ => PathBuf::new(),
        };
        Self { report_dir }
    }

    #[cfg(test)]
    pub fn new(report_dir: impl Into<PathBuf>) -> Self {
        Self {
            report_dir: report_dir.into(),
        }
    }
}

/// Raw volume as returned by a backend, before normalization.
#[derive(Clone, Debug, Default)]
pub struct RawVolume {
    pub root: String,
    pub label: Option<String>,
    pub fs: Option<String>,
    /// Real `GetDriveTypeW` code.
    pub drive_type: u32,
    /// Real `STORAGE_BUS_TYPE` code, if the query succeeded.
    pub bus_type: Option<u32>,
    /// `Some(false)` = no seek penalty (SSD), `Some(true)` = HDD.
    pub seek_penalty: Option<bool>,
    /// Real `DEVICE_TRIM_DESCRIPTOR.TrimEnabled`.
    pub trim_enabled: Option<bool>,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

pub trait VolumeOps: Send + Sync {
    /// Enumerates local volumes with their real data (read-only).
    fn list_volumes(&self) -> Result<Vec<RawVolume>, String>;
}

/// Production Win32 backend (read-only).
pub struct Win32VolumeOps;

impl VolumeOps for Win32VolumeOps {
    fn list_volumes(&self) -> Result<Vec<RawVolume>, String> {
        win32::enumerate_volumes()
    }
}

// ---------------------------------------------------------------------------
// Classification and normalization
// ---------------------------------------------------------------------------

fn clean_opt(value: Option<String>) -> Option<String> {
    value
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Classifies a drive using only the real drive type and seek-penalty data.
pub fn classify_kind(drive_type: u32, seek_penalty: Option<bool>) -> VolumeKind {
    match drive_type {
        DRIVE_REMOVABLE => VolumeKind::Removable,
        DRIVE_CDROM => VolumeKind::Optical,
        DRIVE_FIXED => match seek_penalty {
            Some(false) => VolumeKind::Ssd,
            Some(true) => VolumeKind::Hdd,
            None => VolumeKind::Unknown,
        },
        _ => VolumeKind::Unknown,
    }
}

/// Maps a real Windows `STORAGE_BUS_TYPE` code to a readable name.
pub fn bus_label(bus_type: Option<u32>) -> Option<String> {
    let label = match bus_type? {
        1 => "SCSI",
        2 => "ATAPI",
        3 => "ATA",
        4 => "FireWire (IEEE 1394)",
        5 => "SSA",
        6 => "Fibre Channel",
        7 => "USB",
        8 => "RAID",
        9 => "iSCSI",
        10 => "SAS",
        11 => "SATA",
        12 => "SD",
        13 => "MMC",
        14 => "Virtual",
        15 => "Virtual (archivo)",
        16 => "Storage Spaces",
        17 => "NVMe",
        18 => "SCM",
        19 => "UFS",
        _ => return None,
    };
    Some(label.to_string())
}

/// Derives `(letter, canonical_root)` from a raw root string, rejecting
/// invalid or empty roots.
fn parse_root(root: &str) -> Option<(String, String)> {
    let trimmed = root.trim();
    let mut chars = trimmed.chars();
    let letter = chars.next()?;
    if !letter.is_ascii_alphabetic() {
        return None;
    }
    if chars.next()? != ':' {
        return None;
    }
    let rest = chars.as_str();
    if !rest.is_empty() && rest != "\\" && rest != "/" {
        return None;
    }
    let upper = letter.to_ascii_uppercase();
    Some((format!("{upper}:"), format!("{upper}:\\")))
}

/// Normalizes raw backend rows into sorted, deduplicated real volumes.
pub fn normalize_volumes(raw: Vec<RawVolume>) -> Vec<Volume> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for r in raw {
        let Some((letter, root)) = parse_root(&r.root) else {
            continue;
        };
        if !seen.insert(letter.clone()) {
            continue;
        }
        let total_bytes = r.total_bytes;
        let free_bytes = r.free_bytes;
        let used_bytes = total_bytes.saturating_sub(free_bytes);
        out.push(Volume {
            id: letter.clone(),
            root,
            letter,
            label: clean_opt(r.label),
            fs: clean_opt(r.fs),
            kind: classify_kind(r.drive_type, r.seek_penalty),
            bus: bus_label(r.bus_type),
            trim_enabled: r.trim_enabled,
            total_bytes,
            free_bytes,
            used_bytes,
        });
    }
    out.sort_by(|a, b| a.letter.cmp(&b.letter));
    out
}

/// Enumerates and normalizes volumes through the injected backend.
pub fn list_volumes(ops: &dyn VolumeOps) -> Result<Vec<Volume>, String> {
    Ok(normalize_volumes(ops.list_volumes()?))
}

// ---------------------------------------------------------------------------
// CSV report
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

fn build_csv(volumes: &[Volume]) -> String {
    let header = [
        "unidad",
        "etiqueta",
        "sistema_archivos",
        "tipo",
        "bus",
        "capacidad_bytes",
        "usado_bytes",
        "libre_bytes",
        "porcentaje_usado",
        "trim_compatible",
    ];
    let mut lines = vec![header.join(",")];
    for v in volumes {
        let fields = vec![
            v.letter.clone(),
            v.label.clone().unwrap_or_default(),
            v.fs.clone().unwrap_or_default(),
            v.kind_label().to_string(),
            v.bus.clone().unwrap_or_default(),
            v.total_bytes.to_string(),
            v.used_bytes.to_string(),
            v.free_bytes.to_string(),
            format!("{:.1}", v.used_ratio() * 100.0),
            match v.trim_enabled {
                Some(true) => "si".to_string(),
                Some(false) => "no".to_string(),
                None => String::new(),
            },
        ];
        lines.push(csv_row(&fields));
    }
    lines.join("\r\n") + "\r\n"
}

fn export_csv_at(
    roots: &StorageRoots,
    volumes: &[Volume],
    stamp: &str,
) -> Result<PathBuf, String> {
    if roots.report_dir.as_os_str().is_empty() {
        return Err("No se pudo resolver la carpeta de informes (%LOCALAPPDATA%)".to_string());
    }
    std::fs::create_dir_all(&roots.report_dir)
        .map_err(|e| format!("No se pudo crear la carpeta de informes: {e}"))?;
    let path = roots
        .report_dir
        .join(format!("unidades-{stamp}.csv"));
    let csv = build_csv(volumes);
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
pub fn export_csv(roots: &StorageRoots, volumes: &[Volume]) -> Result<PathBuf, String> {
    let stamp = current_local_stamp()?;
    export_csv_at(roots, volumes, &stamp)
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
// Shell action: open Windows' own Optimize Drives tool (never elevate here)
// ---------------------------------------------------------------------------

/// Opens Windows «Optimizar unidades» (`dfrgui.exe`). Windows may request
/// administrator in its own window; the app never elevates or defragments.
pub fn open_optimize_drives() -> Result<(), String> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let target = "dfrgui.exe";
    let file: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    let result = unsafe {
        ShellExecuteW(
            None,
            windows::core::w!("open"),
            windows::core::PCWSTR(file.as_ptr()),
            windows::core::PCWSTR::null(),
            windows::core::PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    let code = result.0 as isize;
    if code > 32 {
        Ok(())
    } else {
        Err(format!("Windows no pudo abrir «{target}» (código {code})"))
    }
}

// ---------------------------------------------------------------------------
// Win32 backend (production only; never called from unit tests)
// ---------------------------------------------------------------------------

mod win32 {
    use super::{DRIVE_CDROM, DRIVE_FIXED, DRIVE_REMOVABLE, DRIVE_REMOTE, RawVolume};
    use std::ffi::c_void;
    use std::mem::{MaybeUninit, size_of};
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE,
        GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDriveStringsW, GetVolumeInformationW,
        OPEN_EXISTING,
    };
    use windows::Win32::System::IO::DeviceIoControl;
    use windows::Win32::System::Ioctl::{
        DEVICE_SEEK_PENALTY_DESCRIPTOR, DEVICE_TRIM_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY,
        PropertyStandardQuery, STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_QUERY,
        StorageDeviceProperty, StorageDeviceSeekPenaltyProperty, StorageDeviceTrimProperty,
    };
    use windows::core::PCWSTR;

    struct VolumeHandle(HANDLE);

    impl Drop for VolumeHandle {
        fn drop(&mut self) {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    fn to_wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn utf16_buf_string(buf: &[u16]) -> Option<String> {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        if end == 0 {
            return None;
        }
        let text = String::from_utf16_lossy(&buf[..end]).trim().to_string();
        (!text.is_empty()).then_some(text)
    }

    fn enumerate_letters() -> Result<Vec<String>, String> {
        let mut buf = vec![0u16; 512];
        let mut needed = unsafe { GetLogicalDriveStringsW(Some(&mut buf)) } as usize;
        if needed == 0 {
            return Err("Windows no devolvió unidades lógicas locales".to_string());
        }
        if needed >= buf.len() {
            buf = vec![0u16; needed + 1];
            needed = unsafe { GetLogicalDriveStringsW(Some(&mut buf)) } as usize;
            if needed == 0 {
                return Err("Windows no devolvió unidades lógicas locales".to_string());
            }
        }
        let mut roots = Vec::new();
        let mut start = 0usize;
        for i in 0..buf.len() {
            if buf[i] == 0 {
                if i > start {
                    roots.push(String::from_utf16_lossy(&buf[start..i]));
                }
                start = i + 1;
                if start >= needed.min(buf.len()) && i + 1 >= needed {
                    break;
                }
            }
        }
        Ok(roots)
    }

    fn query_descriptor(
        handle: HANDLE,
        property_id: windows::Win32::System::Ioctl::STORAGE_PROPERTY_ID,
        out: *mut c_void,
        out_size: u32,
    ) -> Option<u32> {
        let query = STORAGE_PROPERTY_QUERY {
            PropertyId: property_id,
            QueryType: PropertyStandardQuery,
            AdditionalParameters: [0],
        };
        let mut returned = 0u32;
        let ok = unsafe {
            DeviceIoControl(
                handle,
                IOCTL_STORAGE_QUERY_PROPERTY,
                Some((&query as *const STORAGE_PROPERTY_QUERY).cast()),
                size_of::<STORAGE_PROPERTY_QUERY>() as u32,
                Some(out),
                out_size,
                Some(&mut returned),
                None,
            )
        }
        .is_ok();
        ok.then_some(returned)
    }

    fn query_bus_type(handle: HANDLE) -> Option<u32> {
        let mut out = [0u64; 128];
        let returned = query_descriptor(
            handle,
            StorageDeviceProperty,
            out.as_mut_ptr().cast(),
            (out.len() * size_of::<u64>()) as u32,
        )?;
        if (returned as usize) < 32 {
            return None;
        }
        let desc = unsafe { &*(out.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR) };
        let bus = desc.BusType.0;
        (bus != 0).then_some(bus as u32)
    }

    fn query_seek_penalty(handle: HANDLE) -> Option<bool> {
        let mut out = MaybeUninit::<DEVICE_SEEK_PENALTY_DESCRIPTOR>::zeroed();
        let returned = query_descriptor(
            handle,
            StorageDeviceSeekPenaltyProperty,
            out.as_mut_ptr().cast(),
            size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() as u32,
        )?;
        if (returned as usize) < size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() {
            return None;
        }
        Some(unsafe { (&*out.as_ptr()).IncursSeekPenalty })
    }

    fn query_trim(handle: HANDLE) -> Option<bool> {
        let mut out = MaybeUninit::<DEVICE_TRIM_DESCRIPTOR>::zeroed();
        let returned = query_descriptor(
            handle,
            StorageDeviceTrimProperty,
            out.as_mut_ptr().cast(),
            size_of::<DEVICE_TRIM_DESCRIPTOR>() as u32,
        )?;
        if (returned as usize) < size_of::<DEVICE_TRIM_DESCRIPTOR>() {
            return None;
        }
        Some(unsafe { (&*out.as_ptr()).TrimEnabled })
    }

    fn open_volume(root: &str) -> Option<VolumeHandle> {
        let mut chars = root.trim().chars();
        let letter = chars.next()?;
        if chars.next()? != ':' {
            return None;
        }
        let device = format!("\\\\.\\{}:", letter.to_ascii_uppercase());
        let wide = to_wide(&device);
        let handle = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        }
        .ok()?;
        Some(VolumeHandle(handle))
    }

    /// Enumerates fixed, removable and optical (with media) local volumes.
    pub(super) fn enumerate_volumes() -> Result<Vec<RawVolume>, String> {
        let roots = enumerate_letters()?;
        let mut volumes = Vec::new();
        for root in roots {
            let root_wide = to_wide(&root);
            let drive_type = unsafe { GetDriveTypeW(PCWSTR(root_wide.as_ptr())) };
            if drive_type == DRIVE_REMOTE
                || !matches!(drive_type, DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_CDROM)
            {
                continue;
            }

            let mut label_buf = [0u16; 261];
            let mut fs_buf = [0u16; 261];
            let volume_info = unsafe {
                GetVolumeInformationW(
                    PCWSTR(root_wide.as_ptr()),
                    Some(&mut label_buf),
                    None,
                    None,
                    None,
                    Some(&mut fs_buf),
                )
            };
            let info_ok = volume_info.is_ok();
            // Removable/optical drives without media fail here: skip them.
            if !info_ok && matches!(drive_type, DRIVE_REMOVABLE | DRIVE_CDROM) {
                continue;
            }
            let label = if info_ok {
                utf16_buf_string(&label_buf)
            } else {
                None
            };
            let fs = if info_ok {
                utf16_buf_string(&fs_buf)
            } else {
                None
            };

            let mut total = 0u64;
            let mut free = 0u64;
            let free_ok = unsafe {
                GetDiskFreeSpaceExW(
                    PCWSTR(root_wide.as_ptr()),
                    None,
                    Some(&mut total as *mut u64),
                    Some(&mut free as *mut u64),
                )
            }
            .is_ok();
            if !free_ok {
                // No capacity/ready data: skip this drive without aborting the rest.
                continue;
            }

            let mut bus_type = None;
            let mut seek_penalty = None;
            let mut trim_enabled = None;
            if let Some(handle) = open_volume(&root) {
                bus_type = query_bus_type(handle.0);
                seek_penalty = query_seek_penalty(handle.0);
                trim_enabled = query_trim(handle.0);
            }

            volumes.push(RawVolume {
                root,
                label,
                fs,
                drive_type,
                bus_type,
                seek_penalty,
                trim_enabled,
                total_bytes: total,
                free_bytes: free,
            });
        }
        Ok(volumes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::VolumeKind;

    struct FakeVolumeOps {
        result: Result<Vec<RawVolume>, String>,
    }

    impl VolumeOps for FakeVolumeOps {
        fn list_volumes(&self) -> Result<Vec<RawVolume>, String> {
            self.result.clone()
        }
    }

    fn temp_report_dir(tag: &str) -> PathBuf {
        let mut dir = std::env::temp_dir();
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        dir.push(format!("ccleaner-storage-test-{tag}-{}-{nanos}", std::process::id()));
        dir
    }

    fn sample_volume(id: &str) -> Volume {
        Volume {
            id: id.to_string(),
            root: format!("{id}\\"),
            letter: id.to_string(),
            label: Some("Datos".into()),
            fs: Some("NTFS".into()),
            kind: VolumeKind::Hdd,
            bus: Some("SATA".into()),
            trim_enabled: Some(false),
            total_bytes: 1000,
            free_bytes: 400,
            used_bytes: 600,
        }
    }

    #[test]
    fn classifies_kinds_strictly_from_drive_type_and_seek_penalty() {
        assert_eq!(classify_kind(2, None), VolumeKind::Removable);
        assert_eq!(classify_kind(5, Some(false)), VolumeKind::Optical);
        assert_eq!(classify_kind(3, Some(false)), VolumeKind::Ssd);
        assert_eq!(classify_kind(3, Some(true)), VolumeKind::Hdd);
        assert_eq!(classify_kind(3, None), VolumeKind::Unknown);
        assert_eq!(classify_kind(4, Some(false)), VolumeKind::Unknown);
        assert_eq!(classify_kind(0, Some(true)), VolumeKind::Unknown);
    }

    #[test]
    fn maps_real_bus_types_and_unknown_to_honest_labels() {
        assert_eq!(bus_label(Some(17)), Some("NVMe".to_string()));
        assert_eq!(bus_label(Some(11)), Some("SATA".to_string()));
        assert_eq!(bus_label(Some(7)), Some("USB".to_string()));
        assert_eq!(bus_label(Some(3)), Some("ATA".to_string()));
        assert_eq!(bus_label(Some(2)), Some("ATAPI".to_string()));
        assert_eq!(bus_label(Some(1)), Some("SCSI".to_string()));
        assert_eq!(bus_label(Some(10)), Some("SAS".to_string()));
        assert_eq!(bus_label(Some(8)), Some("RAID".to_string()));
        assert_eq!(bus_label(Some(12)), Some("SD".to_string()));
        assert_eq!(bus_label(Some(13)), Some("MMC".to_string()));
        assert_eq!(bus_label(Some(19)), Some("UFS".to_string()));
        assert_eq!(bus_label(Some(14)), Some("Virtual".to_string()));
        assert_eq!(bus_label(Some(16)), Some("Storage Spaces".to_string()));
        assert_eq!(bus_label(Some(0)), None);
        assert_eq!(bus_label(Some(99)), None);
        assert_eq!(bus_label(None), None);
    }

    #[test]
    fn normalizes_volumes_sorts_dedupes_and_cleans_optional_fields() {
        let raw = vec![
            RawVolume {
                root: "D:\\".into(),
                label: Some("  ".into()),
                fs: Some("".into()),
                drive_type: 3,
                bus_type: Some(11),
                seek_penalty: Some(true),
                trim_enabled: Some(false),
                total_bytes: 1000,
                free_bytes: 400,
            },
            RawVolume {
                root: "c:/".into(),
                label: Some("Windows".into()),
                fs: Some("NTFS".into()),
                drive_type: 3,
                bus_type: Some(17),
                seek_penalty: Some(false),
                trim_enabled: Some(true),
                total_bytes: 500,
                free_bytes: 900, // inconsistent: used saturates to 0
            },
            RawVolume {
                root: "C:\\".into(),
                label: Some("Duplicado".into()),
                drive_type: 3,
                seek_penalty: Some(true),
                total_bytes: 1,
                free_bytes: 0,
                ..Default::default()
            },
            RawVolume {
                root: "E:\\".into(),
                label: None,
                fs: None,
                drive_type: 2,
                bus_type: Some(7),
                seek_penalty: Some(false),
                trim_enabled: None,
                total_bytes: 0,
                free_bytes: 0,
            },
            RawVolume {
                root: "F:\\".into(),
                drive_type: 5,
                total_bytes: 700,
                free_bytes: 0,
                ..Default::default()
            },
            RawVolume {
                root: "".into(),
                drive_type: 3,
                ..Default::default()
            },
            RawVolume {
                root: "ZZ".into(),
                drive_type: 3,
                ..Default::default()
            },
            RawVolume {
                root: "G:\\sub\\".into(),
                drive_type: 3,
                ..Default::default()
            },
            RawVolume {
                root: "H:\\".into(),
                drive_type: 3,
                seek_penalty: None,
                bus_type: Some(99),
                total_bytes: 100,
                free_bytes: 50,
                ..Default::default()
            },
        ];
        let ops = FakeVolumeOps { result: Ok(raw) };
        let volumes = list_volumes(&ops).unwrap();
        let ids: Vec<_> = volumes.iter().map(|v| v.id.as_str()).collect();
        assert_eq!(ids, vec!["C:", "D:", "E:", "F:", "H:"]);

        let c = &volumes[0];
        assert_eq!(c.root, "C:\\");
        assert_eq!(c.letter, "C:");
        assert_eq!(c.label.as_deref(), Some("Windows"));
        assert_eq!(c.fs.as_deref(), Some("NTFS"));
        assert_eq!(c.kind, VolumeKind::Ssd);
        assert_eq!(c.bus.as_deref(), Some("NVMe"));
        assert_eq!(c.trim_enabled, Some(true));
        assert_eq!(c.used_bytes, 0);
        assert_eq!(c.used_ratio(), 0.0);

        let d = &volumes[1];
        assert_eq!(d.label, None);
        assert_eq!(d.fs, None);
        assert_eq!(d.kind, VolumeKind::Hdd);
        assert_eq!(d.bus.as_deref(), Some("SATA"));
        assert_eq!(d.used_bytes, 600);
        assert_eq!(d.used_ratio(), 0.6);

        let e = &volumes[2];
        assert_eq!(e.kind, VolumeKind::Removable);
        assert_eq!(e.bus.as_deref(), Some("USB"));
        assert_eq!(e.used_ratio(), 0.0);

        let f = &volumes[3];
        assert_eq!(f.kind, VolumeKind::Optical);
        assert_eq!(f.label, None);

        let h = &volumes[4];
        assert_eq!(h.kind, VolumeKind::Unknown);
        assert_eq!(h.bus, None);
        assert_eq!(h.kind_label(), "Tipo desconocido");
    }

    #[test]
    fn fake_backend_errors_propagate_without_inventing_volumes() {
        let ops = FakeVolumeOps {
            result: Err("fallo de enumeración".into()),
        };
        let err = list_volumes(&ops).unwrap_err();
        assert!(err.contains("fallo de enumeración"));
    }

    #[test]
    fn csv_export_uses_bom_header_escaping_and_trim_values() {
        let mut vol = sample_volume("C:");
        vol.label = Some("Datos, \"críticos\"\nlinea 2".into());
        vol.fs = Some("NTFS".into());
        vol.kind = VolumeKind::Ssd;
        vol.bus = Some("NVMe".into());
        vol.trim_enabled = Some(true);
        vol.total_bytes = 1000;
        vol.used_bytes = 600;
        vol.free_bytes = 400;
        let mut other = sample_volume("D:");
        other.label = None;
        other.fs = None;
        other.kind = VolumeKind::Removable;
        other.bus = None;
        other.trim_enabled = None;
        other.total_bytes = 0;
        other.used_bytes = 0;
        other.free_bytes = 0;

        let roots = StorageRoots::new(temp_report_dir("csv"));
        let path = export_csv_at(&roots, &[vol, other], "20261226-143005").unwrap();
        assert_eq!(path.file_name().unwrap(), "unidades-20261226-143005.csv");
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[..3], &[0xEF, 0xBB, 0xBF]);
        let text = String::from_utf8(bytes[3..].to_vec()).unwrap();
        assert!(text.starts_with(
            "unidad,etiqueta,sistema_archivos,tipo,bus,capacidad_bytes,usado_bytes,libre_bytes,porcentaje_usado,trim_compatible\r\n"
        ));
        assert!(text.contains("C:,\"Datos, \"\"críticos\"\"\nlinea 2\",NTFS,SSD,NVMe,1000,600,400,60.0,si\r\n"));
        assert!(text.contains("D:,,,Unidad extraíble,,0,0,0,0.0,\r\n"));
        let _ = std::fs::remove_dir_all(&roots.report_dir);
    }

    #[test]
    fn csv_export_reports_errors_without_faking_success() {
        let empty = StorageRoots::new("");
        assert!(export_csv_at(&empty, &[], "20261226-143005").is_err());

        let file = temp_report_dir("not-a-dir");
        std::fs::write(&file, b"x").unwrap();
        let roots = StorageRoots::new(&file);
        assert!(export_csv_at(&roots, &[], "20261226-143005").is_err());
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn local_datetime_is_real_and_formatted() {
        let text = local_datetime();
        let parts: Vec<_> = text.split(", ").collect();
        assert_eq!(parts.len(), 2, "unexpected datetime: {text}");
        let hm = parts[1];
        assert_eq!(hm.len(), 5, "unexpected time: {text}");
        assert_eq!(&hm[2..3], ":");
        let current = current_local_stamp().unwrap();
        assert_eq!(current.len(), 15);
        assert_eq!(&current[8..9], "-");
        assert!(current.chars().filter(|c| *c != '-').all(|c| c.is_ascii_digit()));
    }
}
