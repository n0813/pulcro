//! Real read-only driver inventory and Windows Update detection engine.
//!
//! Production uses SetupAPI to enumerate present devices and their drivers, and
//! Windows Update Agent (WUA) to list driver updates available online. It never
//! downloads, installs, removes or modifies drivers. The only side effects are
//! writing a CSV report under `%LOCALAPPDATA%` and opening Windows' own tools
//! through `ShellExecuteW`.
//!
//! Tests use `FakeDeviceOps`/`FakeUpdateOps` and temporary directories; they
//! never call SetupAPI, WUA or `ShellExecuteW`.

use std::path::PathBuf;

use crate::model::{DriverDevice, DriverUpdate};

const MONTHS: [&str; 12] = [
    "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic",
];

// ---------------------------------------------------------------------------
// Roots and raw backend types
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct DriverRoots {
    /// `%LOCALAPPDATA%\Pulcro\driver-reports` in production; a temporary
    /// directory in tests. Empty when `%LOCALAPPDATA%` could not be resolved.
    pub report_dir: PathBuf,
}

impl DriverRoots {
    pub fn production() -> Self {
        let report_dir = match std::env::var_os("LOCALAPPDATA") {
            Some (v) if !v.is_empty() => PathBuf::from(v)
                .join("Pulcro")
                .join("driver-reports"),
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

/// Raw device data as returned by a backend, before normalization.
#[derive(Clone, Debug, Default)]
pub struct RawDevice {
    pub instance_id: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub manufacturer: Option<String>,
    pub class_name: Option<String>,
    pub version: Option<String>,
    pub date_filetime: Option<u64>,
    pub driver_provider: Option<String>,
    pub inf: Option<String>,
    pub problem_code: Option<u32>,
    pub hardware_ids: Vec<String>,
}

/// Raw Windows Update driver entry as returned by a backend.
#[derive(Clone, Debug, Default)]
pub struct RawUpdate {
    pub id: Option<String>,
    pub title: String,
    pub provider: Option<String>,
    pub driver_class: Option<String>,
    pub hardware_id: Option<String>,
    pub model: Option<String>,
    pub size_bytes: Option<u64>,
    pub date_ole: Option<f64>,
}

pub trait DeviceOps: Send + Sync {
    /// Enumerates present devices and their real driver data (read-only).
    fn list_devices(&self) -> Result<Vec<RawDevice>, String>;
}

pub trait UpdateOps: Send + Sync {
    /// Queries WUA for available driver updates. Never downloads or installs.
    fn search_driver_updates(&self) -> Result<Vec<RawUpdate>, String>;
}

/// Production SetupAPI backend (read-only).
pub struct Win32DeviceOps;

/// Production Windows Update Agent backend (query only).
pub struct Win32UpdateOps;

impl DeviceOps for Win32DeviceOps {
    fn list_devices(&self) -> Result<Vec<RawDevice>, String> {
        win32::enumerate_devices()
    }
}

impl UpdateOps for Win32UpdateOps {
    fn search_driver_updates(&self) -> Result<Vec<RawUpdate>, String> {
        win32::search_driver_updates()
    }
}

// ---------------------------------------------------------------------------
// Normalization, correlation and ordering
// ---------------------------------------------------------------------------

fn clean_opt(value: Option<String>) -> Option<String> {
    value
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Maps a real Windows device class to a Spanish display category.
pub fn category_for_class(class_name: &str) -> &'static str {
    let class = class_name.trim();
    match class {
        "Display" => "Gráficos",
        "Net" | "Network" => "Red",
        "MEDIA" | "AudioEndpoint" | "Sound" => "Audio",
        "Bluetooth" => "Bluetooth",
        "HIDClass" | "Keyboard" | "Mouse" | "HID" => "Entrada",
        "USB" => "USB",
        "SCSIAdapter" | "DiskDrive" | "HDC" | "Volume" | "StorageVolume" | "Storage" => {
            "Almacenamiento"
        }
        "System" => "Sistema",
        "Monitor" => "Monitor",
        "Printer" | "PrintQueue" | "Image" | "Camera" => {
            if matches!(class, "Printer" | "PrintQueue") {
                "Impresión"
            } else {
                "Cámara"
            }
        }
        "Battery" | "Power" => "Energía",
        "Processor" => "Procesador",
        "Firmware" => "Firmware",
        _ => "Otros",
    }
}

/// Converts days since 1970-01-01 to a civil date.
fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y as i32, m as u32, d as u32)
}

fn format_days(days: i64) -> Option<String> {
    let (y, m, d) = civil_from_days(days);
    if !(1900..=2200).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some(format!(
        "{:02} {} {:04}",
        d,
        MONTHS[(m - 1) as usize],
        y
    ))
}

/// Converts a Windows FILETIME (100 ns ticks since 1601-01-01 UTC) to
/// `dd mmm aaaa`. Returns `None` for zero/invalid values.
pub fn format_filetime(filetime: u64) -> Option<String> {
    if filetime == 0 {
        return None;
    }
    let secs = (filetime as i128) / 10_000_000 - 11_644_473_600i128;
    let days = secs.div_euclid(86_400);
    let days = i64::try_from(days).ok()?;
    format_days(days)
}

/// Converts an OLE Automation DATE (days since 1899-12-30, f64) to `dd mmm aaaa`.
pub fn format_ole_date(value: f64) -> Option<String> {
    if !value.is_finite() || value < 2.0 || value > 100_000.0 {
        return None;
    }
    let days = value.floor() as i64 - 25_569;
    format_days(days)
}

fn normalize_devices(raw: Vec<RawDevice>) -> Vec<DriverDevice> {
    let mut out = Vec::new();
    for d in raw {
        let id = d.instance_id.trim().to_string();
        if id.is_empty() {
            continue;
        }
        let name = clean_opt(d.name)
            .or_else(|| clean_opt(d.description))
            .unwrap_or_else(|| id.clone());
        let class_name = clean_opt(d.class_name).unwrap_or_else(|| "Desconocida".to_string());
        let category = category_for_class(&class_name);
        let hardware_ids: Vec<String> = d
            .hardware_ids
            .into_iter()
            .map(|h| h.trim().to_string())
            .filter(|h| !h.is_empty())
            .collect();
        out.push(DriverDevice {
            id,
            name,
            manufacturer: clean_opt(d.manufacturer),
            category,
            class_name,
            version: clean_opt(d.version),
            date: d.date_filetime.and_then(format_filetime),
            driver_provider: clean_opt(d.driver_provider),
            inf: clean_opt(d.inf),
            problem_code: d.problem_code.filter(|c| *c != 0),
            hardware_ids,
            update_available: false,
        });
    }
    out
}

fn normalize_updates(raw: Vec<RawUpdate>) -> Vec<DriverUpdate> {
    let mut out = Vec::new();
    for u in raw {
        let title = u.title.trim().to_string();
        if title.is_empty() {
            continue;
        }
        let id = clean_opt(u.id).unwrap_or_else(|| title.clone());
        out.push(DriverUpdate {
            id,
            title,
            provider: clean_opt(u.provider),
            driver_class: clean_opt(u.driver_class),
            hardware_id: clean_opt(u.hardware_id),
            model: clean_opt(u.model),
            size_bytes: u.size_bytes.filter(|s| *s > 0),
            date: u.date_ole.and_then(format_ole_date),
            matched_device: None,
        });
    }
    out
}

fn normalize_hw_id(value: &str) -> String {
    value
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_uppercase()
}

/// True when two normalized hardware IDs refer to the same device ID at a
/// segment boundary (equal, or one is a prefix of the other followed by `&` or
/// `\`). This lets `PCI\VEN_10DE&DEV_2484` match
/// `PCI\VEN_10DE&DEV_2484&SUBSYS_...` without matching unrelated IDs.
fn hw_ids_match(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let prefix_at_boundary = |short: &str, long: &str| {
        long == short
            || long
                .strip_prefix(short)
                .is_some_and(|rest| rest.starts_with('&') || rest.starts_with('\\'))
    };
    prefix_at_boundary(a, b) || prefix_at_boundary(b, a)
}

fn update_matches_device(update: &DriverUpdate, device: &DriverDevice) -> bool {
    let class = update
        .driver_class
        .as_deref()
        .map(|c| c.trim().to_ascii_lowercase());
    if class.as_deref() == Some("firmware") {
        return false;
    }
    let Some(update_hw) = update.hardware_id.as_deref().map(normalize_hw_id) else {
        return false;
    };
    if update_hw.starts_with("UEFI\\") {
        return false;
    }
    device
        .hardware_ids
        .iter()
        .map(|h| normalize_hw_id(h))
        .any(|device_hw| hw_ids_match(&update_hw, &device_hw))
}

/// Clears previous matches, correlates real updates with devices by hardware
/// ID and leaves devices ordered by severity and name.
pub fn match_updates(devices: &mut [DriverDevice], updates: &mut [DriverUpdate]) {
    for device in devices.iter_mut() {
        device.update_available = false;
    }
    for update in updates.iter_mut() {
        update.matched_device = None;
    }
    for update in updates.iter_mut() {
        for device in devices.iter_mut() {
            if update_matches_device(update, device) {
                device.update_available = true;
                update.matched_device = Some(device.id.clone());
                break;
            }
        }
    }
    sort_devices(devices);
}

/// Orders devices by gravity: problems first, then available updates, then name.
pub fn sort_devices(devices: &mut [DriverDevice]) {
    devices.sort_by(|a, b| {
        let a_key = (a.problem_code.is_none(), !a.update_available);
        let b_key = (b.problem_code.is_none(), !b.update_available);
        a_key
            .cmp(&b_key)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// Production scan via SetupAPI + normalization.
pub fn scan_win32_devices() -> Result<Vec<DriverDevice>, String> {
    list_devices(&Win32DeviceOps)
}

/// Production WUA search + normalization.
pub fn search_windows_update() -> Result<Vec<DriverUpdate>, String> {
    search_updates(&Win32UpdateOps)
}

pub fn list_devices(ops: &dyn DeviceOps) -> Result<Vec<DriverDevice>, String> {
    Ok(normalize_devices(ops.list_devices()?))
}

pub fn search_updates(ops: &dyn UpdateOps) -> Result<Vec<DriverUpdate>, String> {
    Ok(normalize_updates(ops.search_driver_updates()?))
}

// ---------------------------------------------------------------------------
// Report export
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

fn build_csv(devices: &[DriverDevice], updates: &[DriverUpdate]) -> String {
    let header = [
        "tipo",
        "nombre",
        "fabricante",
        "categoria",
        "clase",
        "version",
        "fecha",
        "proveedor_driver",
        "inf",
        "estado",
        "codigo_problema",
        "id_instancia",
        "ids_hardware",
        "actualizacion_disponible",
        "titulo_actualizacion",
        "tamano_actualizacion_bytes",
    ];
    let mut lines = vec![header.join(",")];
    for d in devices {
        let matched_update = updates
            .iter()
            .find(|u| u.matched_device.as_deref() == Some(d.id.as_str()));
        let estado = match d.problem_code {
            Some(code) => format!("Problema (código {code})"),
            None => "Correcto".to_string(),
        };
        let fields = vec![
            "dispositivo".to_string(),
            d.name.clone(),
            d.manufacturer.clone().unwrap_or_default(),
            d.category.to_string(),
            d.class_name.clone(),
            d.version.clone().unwrap_or_default(),
            d.date.clone().unwrap_or_default(),
            d.driver_provider.clone().unwrap_or_default(),
            d.inf.clone().unwrap_or_default(),
            estado,
            d.problem_code
                .map(|c| c.to_string())
                .unwrap_or_default(),
            d.id.clone(),
            d.hardware_ids.join("; "),
            if d.update_available { "si" } else { "no" }.to_string(),
            matched_update
                .map(|u| u.title.clone())
                .unwrap_or_default(),
            matched_update
                .and_then(|u| u.size_bytes)
                .map(|s| s.to_string())
                .unwrap_or_default(),
        ];
        lines.push(csv_row(&fields));
    }
    for u in updates.iter().filter(|u| u.matched_device.is_none()) {
        let fields = vec![
            "actualizacion".to_string(),
            u.title.clone(),
            u.provider.clone().unwrap_or_default(),
            "Actualización Windows Update".to_string(),
            u.driver_class.clone().unwrap_or_default(),
            String::new(),
            u.date.clone().unwrap_or_default(),
            u.provider.clone().unwrap_or_default(),
            String::new(),
            "Sin dispositivo asociado".to_string(),
            String::new(),
            String::new(),
            u.hardware_id.clone().unwrap_or_default(),
            "si".to_string(),
            u.title.clone(),
            u.size_bytes.map(|s| s.to_string()).unwrap_or_default(),
        ];
        lines.push(csv_row(&fields));
    }
    lines.join("\r\n") + "\r\n"
}

fn export_csv_at(
    roots: &DriverRoots,
    devices: &[DriverDevice],
    updates: &[DriverUpdate],
    stamp: &str,
) -> Result<PathBuf, String> {
    if roots.report_dir.as_os_str().is_empty() {
        return Err("No se pudo resolver la carpeta de informes (%LOCALAPPDATA%)".to_string());
    }
    std::fs::create_dir_all(&roots.report_dir)
        .map_err(|e| format!("No se pudo crear la carpeta de informes: {e}"))?;
    let path = roots
        .report_dir
        .join(format!("controladores-{stamp}.csv"));
    let csv = build_csv(devices, updates);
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
    roots: &DriverRoots,
    devices: &[DriverDevice],
    updates: &[DriverUpdate],
) -> Result<PathBuf, String> {
    let stamp = current_local_stamp()?;
    export_csv_at(roots, devices, updates, &stamp)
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
// Shell actions (open Windows' own tools; never elevate or install)
// ---------------------------------------------------------------------------

fn shell_open(target: &str) -> Result<(), String> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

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
        Err(format!(
            "Windows no pudo abrir «{target}» (código {code})"
        ))
    }
}

/// Opens Windows Update settings (`ms-settings:windowsupdate`).
pub fn open_windows_update() -> Result<(), String> {
    shell_open("ms-settings:windowsupdate")
}

/// Opens Device Manager (`devmgmt.msc`).
pub fn open_device_manager() -> Result<(), String> {
    shell_open("devmgmt.msc")
}

// ---------------------------------------------------------------------------
// Win32 backends (production only; never called from unit tests)
// ---------------------------------------------------------------------------

mod win32 {
    use super::{RawDevice, RawUpdate, decimal_parts_to_u64};
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        DIGCF_ALLCLASSES, DIGCF_PRESENT, HDEVINFO, SP_DEVINFO_DATA, SPDRP_HARDWAREID,
        SETUP_DI_REGISTRY_PROPERTY, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo,
        SetupDiGetClassDevsW, SetupDiGetDeviceInstanceIdW, SetupDiGetDevicePropertyW,
        SetupDiGetDeviceRegistryPropertyW,
    };
    use windows::Win32::Devices::Properties::{
        DEVPROP_TYPE_FILETIME, DEVPROP_TYPE_STRING, DEVPROP_TYPE_UINT32, DEVPROPTYPE,
        DEVPKEY_Device_Class, DEVPKEY_Device_DeviceDesc, DEVPKEY_Device_DriverDate,
        DEVPKEY_Device_DriverInfPath, DEVPKEY_Device_DriverProvider,
        DEVPKEY_Device_DriverVersion, DEVPKEY_Device_FriendlyName,
        DEVPKEY_Device_Manufacturer, DEVPKEY_Device_ProblemCode,
    };
    use windows::Win32::Foundation::{DEVPROPKEY, VARIANT_TRUE};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    };
    use windows::Win32::System::UpdateAgent::{
        IUpdate, IUpdateSession, IUpdateSearcher3, IWindowsDriverUpdate, UpdateSession,
        orcSucceeded, searchScopeMachineOnly,
    };
    use windows::core::{BSTR, Interface, PCWSTR};

    const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
    const ERROR_NO_MORE_ITEMS: u32 = 259;

    fn win32_hresult(code: u32) -> u32 {
        0x8007_0000 | (code & 0xFFFF)
    }

    fn is_error_code(err: &windows::core::Error, code: u32) -> bool {
        err.code().0 as u32 == win32_hresult(code)
    }

    /// RAII guard: always releases the SetupAPI device info set.
    struct DeviceInfoSet(HDEVINFO);

    impl Drop for DeviceInfoSet {
        fn drop(&mut self) {
            unsafe {
                let _ = SetupDiDestroyDeviceInfoList(self.0);
            }
        }
    }

    fn utf16_to_string(bytes: &[u8]) -> Option<String> {
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let end = units.iter().position(|&c| c == 0).unwrap_or(units.len());
        let text = String::from_utf16_lossy(&units[..end])
            .trim()
            .to_string();
        (!text.is_empty()).then_some(text)
    }

    fn utf16_multi_to_vec(bytes: &[u8]) -> Vec<String> {
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let mut out = Vec::new();
        for part in units.split(|&c| c == 0) {
            if part.is_empty() {
                continue;
            }
            let text = String::from_utf16_lossy(part).trim().to_string();
            if !text.is_empty() {
                out.push(text);
            }
        }
        out
    }

    unsafe fn prop_raw(
        hdev: HDEVINFO,
        data: &SP_DEVINFO_DATA,
        key: &DEVPROPKEY,
    ) -> Option<(Vec<u8>, DEVPROPTYPE)> {
        let mut needed = 0u32;
        let mut ptype = DEVPROPTYPE::default();
        let first = unsafe {
            SetupDiGetDevicePropertyW(hdev, data, key, &mut ptype, None, Some(&mut needed), 0)
        };
        if let Err(e) = first {
            if !is_error_code(&e, ERROR_INSUFFICIENT_BUFFER) {
                return None;
            }
        }
        if needed == 0 {
            return None;
        }
        let mut buf = vec![0u8; needed as usize];
        let mut ptype = DEVPROPTYPE::default();
        let mut written = 0u32;
        match unsafe {
            SetupDiGetDevicePropertyW(
                hdev,
                data,
                key,
                &mut ptype,
                Some(&mut buf),
                Some(&mut written),
                0,
            )
        } {
            Ok(()) => {
                let len = (written as usize).min(buf.len());
                buf.truncate(len);
                Some((buf, ptype))
            }
            Err(_) => None,
        }
    }

    fn prop_string(hdev: HDEVINFO, data: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<String> {
        let (buf, ptype) = unsafe { prop_raw(hdev, data, key) }?;
        if ptype != DEVPROP_TYPE_STRING {
            return None;
        }
        utf16_to_string(&buf)
    }

    fn prop_u32(hdev: HDEVINFO, data: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<u32> {
        let (buf, ptype) = unsafe { prop_raw(hdev, data, key) }?;
        if ptype != DEVPROP_TYPE_UINT32 || buf.len() < 4 {
            return None;
        }
        Some(u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]))
    }

    fn prop_filetime(hdev: HDEVINFO, data: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<u64> {
        let (buf, ptype) = unsafe { prop_raw(hdev, data, key) }?;
        if ptype != DEVPROP_TYPE_FILETIME || buf.len() < 8 {
            return None;
        }
        let mut raw = [0u8; 8];
        raw.copy_from_slice(&buf[..8]);
        let value = u64::from_le_bytes(raw);
        (value != 0).then_some(value)
    }

    fn registry_prop(
        hdev: HDEVINFO,
        data: &SP_DEVINFO_DATA,
        prop: SETUP_DI_REGISTRY_PROPERTY,
    ) -> Option<Vec<u8>> {
        let mut needed = 0u32;
        let _ = unsafe {
            SetupDiGetDeviceRegistryPropertyW(hdev, data, prop, None, None, Some(&mut needed))
        };
        if needed == 0 {
            return None;
        }
        let mut buf = vec![0u8; needed as usize];
        let mut regtype = 0u32;
        let mut written = 0u32;
        match unsafe {
            SetupDiGetDeviceRegistryPropertyW(
                hdev,
                data,
                prop,
                Some(&mut regtype),
                Some(&mut buf),
                Some(&mut written),
            )
        } {
            Ok(()) => {
                let len = (written as usize).min(buf.len());
                buf.truncate(len);
                Some(buf)
            }
            Err(_) => None,
        }
    }

    fn instance_id(hdev: HDEVINFO, data: &SP_DEVINFO_DATA) -> Option<String> {
        let mut needed = 0u32;
        let first = unsafe {
            SetupDiGetDeviceInstanceIdW(hdev, data, None, Some(&mut needed))
        };
        if needed == 0 {
            let _ = first;
            return None;
        }
        let mut buf = vec![0u16; needed as usize];
        match unsafe { SetupDiGetDeviceInstanceIdW(hdev, data, Some(&mut buf), Some(&mut needed)) } {
            Ok(()) => {
                let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                let text = String::from_utf16_lossy(&buf[..end]).trim().to_string();
                (!text.is_empty()).then_some(text)
            }
            Err(_) => None,
        }
    }

    pub(super) fn enumerate_devices() -> Result<Vec<RawDevice>, String> {
        let hdev = unsafe {
            SetupDiGetClassDevsW(
                None,
                PCWSTR::null(),
                None,
                DIGCF_PRESENT | DIGCF_ALLCLASSES,
            )
        }
        .map_err(|e| format!("No se pudieron enumerar los dispositivos: {e}"))?;
        let guard = DeviceInfoSet(hdev);

        let mut out = Vec::new();
        let mut index = 0u32;
        loop {
            let mut data = SP_DEVINFO_DATA {
                cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };
            match unsafe { SetupDiEnumDeviceInfo(guard.0, index, &mut data) } {
                Ok(()) => {
                    index += 1;
                    let Some(instance) = instance_id(guard.0, &data) else {
                        continue;
                    };
                    let name = prop_string(guard.0, &data, &DEVPKEY_Device_FriendlyName);
                    let description = prop_string(guard.0, &data, &DEVPKEY_Device_DeviceDesc);
                    let manufacturer = prop_string(guard.0, &data, &DEVPKEY_Device_Manufacturer);
                    let class_name = prop_string(guard.0, &data, &DEVPKEY_Device_Class);
                    let version = prop_string(guard.0, &data, &DEVPKEY_Device_DriverVersion);
                    let date_filetime = prop_filetime(guard.0, &data, &DEVPKEY_Device_DriverDate);
                    let driver_provider =
                        prop_string(guard.0, &data, &DEVPKEY_Device_DriverProvider);
                    let inf = prop_string(guard.0, &data, &DEVPKEY_Device_DriverInfPath);
                    let problem_code = prop_u32(guard.0, &data, &DEVPKEY_Device_ProblemCode);
                    let hardware_ids = registry_prop(guard.0, &data, SPDRP_HARDWAREID)
                        .map(|b| utf16_multi_to_vec(&b))
                        .unwrap_or_default();
                    out.push(RawDevice {
                        instance_id: instance,
                        name,
                        description,
                        manufacturer,
                        class_name,
                        version,
                        date_filetime,
                        driver_provider,
                        inf,
                        problem_code,
                        hardware_ids,
                    });
                }
                Err(e) if is_error_code(&e, ERROR_NO_MORE_ITEMS) => break,
                Err(e) => {
                    return Err(format!("Error al enumerar los dispositivos: {e}"));
                }
            }
        }
        Ok(out)
    }

    struct ComGuard {
        initialized: bool,
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.initialized {
                unsafe { CoUninitialize() };
            }
        }
    }

    fn bstr_string(value: BSTR) -> String {
        value.to_string().trim().to_string()
    }

    fn decimal_to_u64(dec: &windows::Win32::Foundation::DECIMAL) -> Option<u64> {
        let (scale, sign, lo, hi) = unsafe {
            (
                dec.Anonymous1.Anonymous.scale,
                dec.Anonymous1.Anonymous.sign,
                dec.Anonymous2.Lo64,
                dec.Hi32,
            )
        };
        decimal_parts_to_u64(lo, hi, scale, sign)
    }

    /// Real WUA driver search. Only reads update metadata: never downloads or
    /// installs anything and never creates a downloader/installer.
    pub(super) fn search_driver_updates() -> Result<Vec<RawUpdate>, String> {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_err() {
            return Err(format!(
                "No se pudo inicializar COM para consultar Windows Update: {hr:?}"
            ));
        }
        let _com = ComGuard {
            initialized: true,
        };

        let session: IUpdateSession =
            unsafe { CoCreateInstance(&UpdateSession, None, CLSCTX_INPROC_SERVER) }
                .map_err(|e| format!("No se pudo abrir Windows Update: {e}"))?;
        let searcher = unsafe { session.CreateUpdateSearcher() }
            .map_err(|e| format!("No se pudo crear el buscador de Windows Update: {e}"))?;
        unsafe {
            searcher
                .SetOnline(VARIANT_TRUE)
                .map_err(|e| format!("No se pudo activar la búsqueda en línea: {e}"))?;
        }
        // IUpdateSearcher3 exposes SearchScope; modern WUA implements it.
        let scoped: IUpdateSearcher3 = searcher
            .cast()
            .map_err(|e| format!("Windows Update no permite fijar el ámbito de búsqueda: {e}"))?;
        unsafe {
            scoped
                .SetSearchScope(searchScopeMachineOnly)
                .map_err(|e| format!("No se pudo fijar el ámbito de Windows Update: {e}"))?;
        }
        let criteria = BSTR::from("IsInstalled=0 and Type='Driver'");
        let result = unsafe { searcher.Search(&criteria) }
            .map_err(|e| format!("Error al consultar Windows Update: {e}"))?;
        let code = unsafe { result.ResultCode() }
            .map_err(|e| format!("Windows Update no devolvió un resultado legible: {e}"))?;
        if code != orcSucceeded {
            return Err(format!(
                "Windows Update devolvió un resultado no exitoso (código {})",
                code.0
            ));
        }
        let collection = unsafe { result.Updates() }
            .map_err(|e| format!("No se pudieron leer las actualizaciones: {e}"))?;
        let count = unsafe { collection.Count() }
            .map_err(|e| format!("No se pudo contar las actualizaciones: {e}"))?;

        let mut out = Vec::new();
        for i in 0..count {
            let Ok(update) = (unsafe { collection.get_Item(i) }) else {
                continue;
            };
            let title = match unsafe { update.Title() } {
                Ok(t) => bstr_string(t),
                Err(_) => continue,
            };
            if title.is_empty() {
                continue;
            }
            let id = update_id(&update, &title);
            let driver: Option<IWindowsDriverUpdate> = update.cast().ok();
            let driver_class = driver
                .as_ref()
                .and_then(|d| unsafe { d.DriverClass() }.ok())
                .map(bstr_string)
                .filter(|s| !s.is_empty());
            let hardware_id = driver
                .as_ref()
                .and_then(|d| unsafe { d.DriverHardwareID() }.ok())
                .map(bstr_string)
                .filter(|s| !s.is_empty());
            let model = driver
                .as_ref()
                .and_then(|d| unsafe { d.DriverModel() }.ok())
                .map(bstr_string)
                .filter(|s| !s.is_empty());
            let provider = driver
                .as_ref()
                .and_then(|d| unsafe { d.DriverProvider() }.ok())
                .map(bstr_string)
                .filter(|s| !s.is_empty());
            let date_ole = driver
                .as_ref()
                .and_then(|d| unsafe { d.DriverVerDate() }.ok())
                .filter(|v| v.is_finite() && *v > 0.0);
            let size_bytes = unsafe { update.MaxDownloadSize() }
                .ok()
                .and_then(|d| decimal_to_u64(&d));
            out.push(RawUpdate {
                id: Some(id),
                title,
                provider,
                driver_class,
                hardware_id,
                model,
                size_bytes,
                date_ole,
            });
        }
        Ok(out)
    }

    fn update_id(update: &IUpdate, fallback_title: &str) -> String {
        let ident = unsafe { update.Identity() }.ok();
        let uid = ident
            .as_ref()
            .and_then(|id| unsafe { id.UpdateID() }.ok())
            .map(bstr_string)
            .filter(|s| !s.is_empty());
        let rev = ident
            .as_ref()
            .and_then(|id| unsafe { id.RevisionNumber() }.ok());
        match uid {
            Some(uid) => format!("{uid}:{}", rev.unwrap_or(0)),
            None => fallback_title.to_string(),
        }
    }
}

// ---------------------------------------------------------------------------
// Pure helpers kept outside the Win32 module for unit tests
// ---------------------------------------------------------------------------

fn decimal_parts_to_u64(lo: u64, hi: u32, scale: u8, sign: u8) -> Option<u64> {
    if sign != 0 || hi != 0 {
        return None;
    }
    if scale > 18 {
        return None;
    }
    let divisor = 10u64.checked_pow(scale as u32)?;
    let value = lo / divisor;
    (value > 0).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct FakeDeviceOps(Result<Vec<RawDevice>, String>);

    impl DeviceOps for FakeDeviceOps {
        fn list_devices(&self) -> Result<Vec<RawDevice>, String> {
            self.0.clone()
        }
    }

    struct FakeUpdateOps(Result<Vec<RawUpdate>, String>);

    impl UpdateOps for FakeUpdateOps {
        fn search_driver_updates(&self) -> Result<Vec<RawUpdate>, String> {
            self.0.clone()
        }
    }

    fn device(id: &str, name: &str, hw: &[&str], problem: Option<u32>) -> DriverDevice {
        DriverDevice {
            id: id.into(),
            name: name.into(),
            manufacturer: Some("Fabricante".into()),
            category: "Otros",
            class_name: "System".into(),
            version: Some("1.0.0.0".into()),
            date: Some("01 ene 2025".into()),
            driver_provider: Some("Proveedor".into()),
            inf: Some("oem.inf".into()),
            problem_code: problem,
            hardware_ids: hw.iter().map(|s| s.to_string()).collect(),
            update_available: false,
        }
    }

    fn temp_report_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "ccleaner_driver_test_{}_{}_{}",
            std::process::id(),
            tag,
            nanos
        ))
    }

    #[test]
    fn categories_come_from_real_windows_classes() {
        assert_eq!(category_for_class("Display"), "Gráficos");
        assert_eq!(category_for_class("Net"), "Red");
        assert_eq!(category_for_class("MEDIA"), "Audio");
        assert_eq!(category_for_class("AudioEndpoint"), "Audio");
        assert_eq!(category_for_class("Bluetooth"), "Bluetooth");
        assert_eq!(category_for_class("HIDClass"), "Entrada");
        assert_eq!(category_for_class("Keyboard"), "Entrada");
        assert_eq!(category_for_class("Mouse"), "Entrada");
        assert_eq!(category_for_class("USB"), "USB");
        assert_eq!(category_for_class("SCSIAdapter"), "Almacenamiento");
        assert_eq!(category_for_class("DiskDrive"), "Almacenamiento");
        assert_eq!(category_for_class("System"), "Sistema");
        assert_eq!(category_for_class("Monitor"), "Monitor");
        assert_eq!(category_for_class("Printer"), "Impresión");
        assert_eq!(category_for_class("Camera"), "Cámara");
        assert_eq!(category_for_class("Battery"), "Energía");
        assert_eq!(category_for_class("Processor"), "Procesador");
        assert_eq!(category_for_class("Firmware"), "Firmware");
        assert_eq!(category_for_class("ClaseInventada"), "Otros");
        assert_eq!(category_for_class(""), "Otros");
    }

    #[test]
    fn formats_real_filetime_and_ole_dates() {
        let ft_2025 = (1_735_689_600u64 + 11_644_473_600) * 10_000_000;
        assert_eq!(format_filetime(ft_2025), Some("01 ene 2025".into()));
        let ft_1970 = 11_644_473_600u64 * 10_000_000;
        assert_eq!(format_filetime(ft_1970), Some("01 ene 1970".into()));
        assert_eq!(format_filetime(0), None);
        assert_eq!(format_filetime(u64::MAX), None);
        assert_eq!(format_ole_date(45_658.0), Some("01 ene 2025".into()));
        assert_eq!(format_ole_date(25_569.0), Some("01 ene 1970".into()));
        // Fractional part is time of day and must not shift the date.
        assert_eq!(format_ole_date(45_658.75), Some("01 ene 2025".into()));
        assert_eq!(format_ole_date(0.0), None);
        assert_eq!(format_ole_date(f64::NAN), None);
        assert_eq!(format_ole_date(-5.0), None);
        assert_eq!(format_ole_date(1e12), None);
    }

    #[test]
    fn normalizes_devices_with_name_fallbacks_and_optional_data() {
        let ops = FakeDeviceOps(Ok(vec![
            RawDevice {
                instance_id: "PCI\\VEN_1234&DEV_5678\\0001".into(),
                name: None,
                description: Some("  Controlador de ejemplo  ".into()),
                manufacturer: Some("  ".into()),
                class_name: Some("Display".into()),
                version: Some("31.0.1".into()),
                date_filetime: Some((1_735_689_600u64 + 11_644_473_600) * 10_000_000),
                driver_provider: Some("NVIDIA".into()),
                inf: Some("nv.inf".into()),
                problem_code: Some(0),
                hardware_ids: vec![
                    "  PCI\\VEN_1234&DEV_5678  ".into(),
                    "".into(),
                ],
            },
            RawDevice {
                instance_id: "ROOT\\SIN_NOMBRE\\0002".into(),
                name: Some("".into()),
                description: None,
                class_name: None,
                ..Default::default()
            },
            RawDevice {
                instance_id: "   ".into(),
                name: Some("Descartado".into()),
                ..Default::default()
            },
        ]));
        let devices = list_devices(&ops).unwrap();
        assert_eq!(devices.len(), 2);
        let first = devices
            .iter()
            .find(|d| d.id == "PCI\\VEN_1234&DEV_5678\\0001")
            .unwrap();
        assert_eq!(first.name, "Controlador de ejemplo");
        assert_eq!(first.category, "Gráficos");
        assert_eq!(first.manufacturer, None);
        assert_eq!(first.date.as_deref(), Some("01 ene 2025"));
        assert_eq!(first.problem_code, None);
        assert_eq!(first.hardware_ids, vec!["PCI\\VEN_1234&DEV_5678"]);
        let fallback = devices
            .iter()
            .find(|d| d.id == "ROOT\\SIN_NOMBRE\\0002")
            .unwrap();
        assert_eq!(fallback.name, "ROOT\\SIN_NOMBRE\\0002");
        assert_eq!(fallback.class_name, "Desconocida");
        assert_eq!(fallback.category, "Otros");
        let name = fallback.name.clone();
        assert_eq!(devices.last().unwrap().name, name);

        let err = FakeDeviceOps(Err("fallo de prueba".into()));
        assert_eq!(list_devices(&err).unwrap_err(), "fallo de prueba");
    }

    #[test]
    fn normalizes_updates_and_parses_decimal_bytes() {
        let ops = FakeUpdateOps(Ok(vec![
            RawUpdate {
                id: None,
                title: "  Controlador de prueba  ".into(),
                provider: Some("  Fabricante  ".into()),
                driver_class: Some("Display".into()),
                hardware_id: Some("  PCI\\VEN_1234&DEV_5678  ".into()),
                model: Some("Modelo".into()),
                size_bytes: Some(0),
                date_ole: Some(45_658.0),
            },
            RawUpdate {
                title: "   ".into(),
                ..Default::default()
            },
        ]));
        let updates = search_updates(&ops).unwrap();
        assert_eq!(updates.len(), 1);
        let u = &updates[0];
        assert_eq!(u.title, "Controlador de prueba");
        assert_eq!(u.id, "Controlador de prueba");
        assert_eq!(u.provider.as_deref(), Some("Fabricante"));
        assert_eq!(u.hardware_id.as_deref(), Some("PCI\\VEN_1234&DEV_5678"));
        assert_eq!(u.size_bytes, None);
        assert_eq!(u.date.as_deref(), Some("01 ene 2025"));
        assert!(u.matched_device.is_none());

        let err = FakeUpdateOps(Err("sin red".into()));
        assert_eq!(search_updates(&err).unwrap_err(), "sin red");

        assert_eq!(decimal_parts_to_u64(1024, 0, 0, 0), Some(1024));
        assert_eq!(decimal_parts_to_u64(12_345, 0, 2, 0), Some(123));
        assert_eq!(decimal_parts_to_u64(0, 0, 0, 0), None);
        assert_eq!(decimal_parts_to_u64(1024, 1, 0, 0), None);
        assert_eq!(decimal_parts_to_u64(1024, 0, 0, 1), None);
        assert_eq!(decimal_parts_to_u64(1024, 0, 19, 0), None);
    }

    #[test]
    fn correlates_updates_by_normalized_hardware_id_without_name_guessing() {
        let mut devices = vec![
            device(
                "PCI\\VEN_10DE&DEV_2484\\0001",
                "Tarjeta gráfica",
                &["PCI\\VEN_10DE&DEV_2484&SUBSYS_12345678&REV_A1"],
                Some(10),
            ),
            device(
                "USB\\VID_0E8D&PID_2000\\0002",
                "Adaptador USB",
                &["USB\\VID_0E8D&PID_2000&REV_0100"],
                None,
            ),
            device(
                "ROOT\\SIN_MATCH\\0003",
                "Controlador de prueba",
                &["ROOT\\SIN_MATCH"],
                None,
            ),
        ];
        let mut updates = vec![
            DriverUpdate {
                id: "u-gpu".into(),
                title: "Fabricante - Display - 2.0".into(),
                provider: Some("Fabricante".into()),
                driver_class: Some("Display".into()),
                hardware_id: Some("pci\\ven_10de&dev_2484".into()),
                model: None,
                size_bytes: Some(1024),
                date: None,
                matched_device: None,
            },
            DriverUpdate {
                id: "u-usb".into(),
                title: "Fabricante - USB - 3.0".into(),
                provider: Some("Fabricante".into()),
                driver_class: Some("USB".into()),
                hardware_id: Some("usb\\vid_0e8d&pid_2000".into()),
                model: None,
                size_bytes: None,
                date: None,
                matched_device: None,
            },
            DriverUpdate {
                id: "u-firmware".into(),
                title: "Firmware UEFI".into(),
                provider: Some("HP".into()),
                driver_class: Some("Firmware".into()),
                hardware_id: Some("UEFI\\RES_ABC".into()),
                model: None,
                size_bytes: None,
                date: None,
                matched_device: None,
            },
            DriverUpdate {
                id: "u-other".into(),
                title: "Otro dispositivo".into(),
                provider: None,
                driver_class: Some("Net".into()),
                hardware_id: Some("PCI\\VEN_10DE&DEV_9999".into()),
                model: None,
                size_bytes: None,
                date: None,
                matched_device: None,
            },
        ];
        match_updates(&mut devices, &mut updates);

        let gpu = devices
            .iter()
            .find(|d| d.id == "PCI\\VEN_10DE&DEV_2484\\0001")
            .unwrap();
        let usb = devices
            .iter()
            .find(|d| d.id == "USB\\VID_0E8D&PID_2000\\0002")
            .unwrap();
        let other = devices
            .iter()
            .find(|d| d.id == "ROOT\\SIN_MATCH\\0003")
            .unwrap();
        assert!(gpu.update_available);
        assert!(usb.update_available);
        assert!(!other.update_available);
        assert_eq!(updates[0].matched_device.as_deref(), Some(gpu.id.as_str()));
        assert_eq!(updates[1].matched_device.as_deref(), Some(usb.id.as_str()));
        assert!(updates[2].matched_device.is_none());
        assert!(updates[3].matched_device.is_none());

        // Empty hardware IDs never match.
        assert!(!hw_ids_match("", ""));
        assert!(!hw_ids_match("USB\\VID_0E8D&PID_20", "USB\\VID_0E8D&PID_2000"));
        assert!(hw_ids_match(
            "USB\\VID_0E8D&PID_2000",
            "USB\\VID_0E8D&PID_2000&REV_0100"
        ));

        // Order: problem first, then update, then by name.
        assert_eq!(devices[0].id, "PCI\\VEN_10DE&DEV_2484\\0001");
        assert_eq!(devices[1].id, "USB\\VID_0E8D&PID_2000\\0002");
        assert_eq!(devices[2].id, "ROOT\\SIN_MATCH\\0003");

        // Re-running clears previous matches when updates disappear.
        updates.clear();
        match_updates(&mut devices, &mut updates);
        assert!(devices.iter().all(|d| !d.update_available));
        assert_eq!(devices[0].id, "PCI\\VEN_10DE&DEV_2484\\0001");
        assert_eq!(devices[1].id, "USB\\VID_0E8D&PID_2000\\0002");
        assert_eq!(devices[2].id, "ROOT\\SIN_MATCH\\0003");
    }

    #[test]
    fn csv_export_writes_bom_escapes_fields_and_unmatched_updates() {
        let dir = temp_report_dir("csv");
        let roots = DriverRoots::new(&dir);
        let mut devices = vec![
            device(
                "PCI\\VEN_10DE&DEV_2484\\0001",
                "Monitor \"4K\", curvo",
                &["PCI\\VEN_10DE&DEV_2484"],
                Some(10),
            ),
            device(
                "USB\\VID_0E8D&PID_2000\\0002",
                "Adaptador USB",
                &["USB\\VID_0E8D&PID_2000"],
                None,
            ),
        ];
        devices[0].manufacturer = Some("ACME, Inc.".into());
        devices[0].date = Some("01 ene 2025".into());
        let mut updates = vec![
            DriverUpdate {
                id: "u-1".into(),
                title: "Fabricante - Monitor - 2.0".into(),
                provider: Some("Fabricante".into()),
                driver_class: Some("Monitor".into()),
                hardware_id: Some("PCI\\VEN_10DE&DEV_2484".into()),
                model: None,
                size_bytes: Some(2048),
                date: Some("01 ene 2025".into()),
                matched_device: None,
            },
            DriverUpdate {
                id: "u-2".into(),
                title: "HP Inc. Firmware Update \"15.27\"".into(),
                provider: Some("HP Inc.".into()),
                driver_class: Some("Firmware".into()),
                hardware_id: Some("UEFI\\RES_ABC".into()),
                model: None,
                size_bytes: Some(4096),
                date: None,
                matched_device: None,
            },
        ];
        match_updates(&mut devices, &mut updates);

        let path = export_csv_at(&roots, &devices, &updates, "20261226-143005").unwrap();
        assert_eq!(
            path.file_name().unwrap().to_string_lossy(),
            "controladores-20261226-143005.csv"
        );
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.starts_with(&[0xEF, 0xBB, 0xBF]));
        let text = String::from_utf8(bytes[3..].to_vec()).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 4, "header + 2 device rows + 1 unmatched update");
        assert!(lines[0].starts_with("tipo,nombre,fabricante,categoria,clase,version,fecha,proveedor_driver,inf,estado,codigo_problema,id_instancia,ids_hardware,actualizacion_disponible,titulo_actualizacion,tamano_actualizacion_bytes"));
        assert!(lines[1].contains("\"Monitor \"\"4K\"\", curvo\""));
        assert!(lines[1].contains("\"ACME, Inc.\""));
        assert!(lines[1].contains("Problema (código 10)"));
        assert!(lines[1].contains("Fabricante - Monitor - 2.0"));
        assert!(lines[2].contains("Adaptador USB"));
        assert!(lines[3].starts_with("actualizacion,\"HP Inc."));
        assert!(lines[3].contains("Firmware Update \"\"15.27\"\""));
        assert!(lines[3].contains("Sin dispositivo asociado"));
        assert!(!text.contains("actualizacion,Fabricante - Monitor"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn csv_export_reports_errors_without_panicking() {
        let empty = DriverRoots::new("");
        assert!(export_csv_at(&empty, &[], &[], "20261226-143005").is_err());

        // Pointing report_dir at an existing file must fail cleanly.
        let file = temp_report_dir("not_a_dir");
        std::fs::write(&file, b"x").unwrap();
        let roots = DriverRoots::new(&file);
        let err = export_csv_at(&roots, &[], &[], "20261226-143005").unwrap_err();
        assert!(err.contains("carpeta de informes"));
        std::fs::remove_file(&file).unwrap();

        if let Some(base) = std::env::var_os("LOCALAPPDATA") {
            assert_eq!(
                DriverRoots::production().report_dir,
                PathBuf::from(base).join("Pulcro").join("driver-reports")
            );
        }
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
    }
}
