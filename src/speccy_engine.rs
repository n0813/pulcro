//! Real, read-only, live system information for the Speccy page.
//!
//! Production reads Windows APIs and `HKLM` registry keys without
//! administrator/UAC, WMI or external processes. Tests use synthetic raw
//! snapshots and pure helper functions; they never call `Win32SpeccyOps`,
//! `collect_live_system` or host APIs.

use std::cmp::Ordering;

use crate::model::{
    AdapterKind, CpuInfo, FirmwareInfo, GpuInfo, MonitorInfo, NetworkAdapterInfo, OsInfo, RamInfo,
    SystemInfo, Volume,
};
use crate::storage_engine;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuTimes {
    pub idle: u64,
    pub kernel: u64,
    pub user: u64,
}

#[derive(Clone, Debug, Default)]
pub struct RawOsInfo {
    pub hostname: Option<String>,
    pub user: Option<String>,
    pub product_name: Option<String>,
    pub display_version: Option<String>,
    pub current_build: Option<String>,
    pub ubr: Option<u32>,
    pub install_unix: Option<u64>,
    pub arch_code: Option<u16>,
    pub uptime_ms: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct RawCpuInfo {
    pub name: Option<String>,
    pub vendor: Option<String>,
    pub physical_cores: Option<u32>,
    pub logical_cores: Option<u32>,
    pub nominal_mhz: Option<u32>,
    pub current_mhz_values: Vec<u32>,
    pub max_mhz_values: Vec<u32>,
    pub cache_entries: Vec<(u8, u32)>,
    pub usage_percent: Option<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct RawMemoryInfo {
    pub total_bytes: Option<u64>,
    pub available_bytes: Option<u64>,
    pub installed_kb: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct RawFirmwareInfo {
    pub system_manufacturer: Option<String>,
    pub system_model: Option<String>,
    pub board_manufacturer: Option<String>,
    pub board_product: Option<String>,
    pub bios_vendor: Option<String>,
    pub bios_version: Option<String>,
    pub bios_date: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct RawGpuInfo {
    pub name: Option<String>,
    pub provider: Option<String>,
    pub driver_version: Option<String>,
    pub driver_date: Option<String>,
    pub memory_bytes: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct RawAdapterInfo {
    pub friendly_name: Option<String>,
    pub description: Option<String>,
    pub if_type: u32,
    pub mac: Vec<u8>,
    pub ipv4: Vec<[u8; 4]>,
    pub up: bool,
    pub link_speed_bps: u64,
}

#[derive(Clone, Debug, Default)]
pub struct RawMonitorInfo {
    pub name: Option<String>,
    pub width: u32,
    pub height: u32,
    pub refresh_hz: Option<u32>,
    pub primary: bool,
}

#[derive(Clone, Debug, Default)]
pub struct RawSystemSnapshot {
    pub os: RawOsInfo,
    pub cpu: RawCpuInfo,
    pub memory: RawMemoryInfo,
    pub firmware: RawFirmwareInfo,
    pub gpus: Vec<RawGpuInfo>,
    pub adapters: Vec<RawAdapterInfo>,
    pub monitors: Vec<RawMonitorInfo>,
}

pub trait SpeccyOps: Send + Sync {
    fn read_raw_system(&self) -> Result<RawSystemSnapshot, String>;
}

/// Production backend: read-only Win32 APIs and `HKLM` reads.
pub struct Win32SpeccyOps;

impl SpeccyOps for Win32SpeccyOps {
    fn read_raw_system(&self) -> Result<RawSystemSnapshot, String> {
        win32::read_raw_system()
    }
}

/// Real production snapshot: Win32/registry plus storage_engine volumes.
pub fn collect_live_system() -> Result<SystemInfo, String> {
    let storage = storage_engine::list_volumes(&storage_engine::Win32VolumeOps);
    collect_system_with(&Win32SpeccyOps, storage)
}

/// Injectable collection used by tests with `FakeSpeccyOps`.
pub fn collect_system_with(
    ops: &dyn SpeccyOps,
    storage: Result<Vec<Volume>, String>,
) -> Result<SystemInfo, String> {
    let raw = ops.read_raw_system()?;
    Ok(normalize_system(raw, storage))
}

fn clean_opt(value: Option<&str>) -> Option<String> {
    let text = value?.trim().trim_matches('\0').trim();
    (!text.is_empty()).then(|| text.to_string())
}

pub fn normalize_system(raw: RawSystemSnapshot, storage: Result<Vec<Volume>, String>) -> SystemInfo {
    let build_number = raw
        .os
        .current_build
        .as_deref()
        .and_then(|value| value.trim().parse::<u32>().ok());
    let os_name = os_display_name(raw.os.product_name.as_deref(), build_number);
    let build = clean_opt(raw.os.current_build.as_deref()).map(|base| match raw.os.ubr {
        Some(ubr) => format!("{base}.{ubr}"),
        None => base,
    });
    let os = OsInfo {
        hostname: clean_opt(raw.os.hostname.as_deref()),
        user: clean_opt(raw.os.user.as_deref()),
        name: os_name,
        version: clean_opt(raw.os.display_version.as_deref()),
        build,
        architecture: raw.os.arch_code.and_then(architecture_label),
        installed_at: raw.os.install_unix.and_then(format_unix_local_date),
        uptime: raw.os.uptime_ms.map(format_uptime),
    };

    let current_mhz = average_mhz(&raw.cpu.current_mhz_values);
    let max_mhz = raw
        .cpu
        .max_mhz_values
        .iter()
        .copied()
        .filter(|value| *value > 0)
        .max()
        .or_else(|| raw.cpu.nominal_mhz.filter(|value| *value > 0));
    let (cache_l1_bytes, cache_l2_bytes, cache_l3_bytes) =
        summarize_caches(&raw.cpu.cache_entries);
    let cpu = CpuInfo {
        name: clean_opt(raw.cpu.name.as_deref()),
        vendor: clean_opt(raw.cpu.vendor.as_deref()),
        physical_cores: raw.cpu.physical_cores.filter(|value| *value > 0),
        logical_cores: raw.cpu.logical_cores.filter(|value| *value > 0),
        current_mhz,
        max_mhz,
        cache_l1_bytes,
        cache_l2_bytes,
        cache_l3_bytes,
        usage_percent: raw.cpu.usage_percent.map(|value| value.min(100)),
    };

    let ram = ram_metrics(
        raw.memory.total_bytes,
        raw.memory.available_bytes,
        raw.memory.installed_kb,
    );

    let firmware = FirmwareInfo {
        system_manufacturer: clean_opt(raw.firmware.system_manufacturer.as_deref()),
        system_model: clean_opt(raw.firmware.system_model.as_deref()),
        board_manufacturer: clean_opt(raw.firmware.board_manufacturer.as_deref()),
        board_product: clean_opt(raw.firmware.board_product.as_deref()),
        bios_vendor: clean_opt(raw.firmware.bios_vendor.as_deref()),
        bios_version: clean_opt(raw.firmware.bios_version.as_deref()),
        bios_date: raw
            .firmware
            .bios_date
            .as_deref()
            .and_then(normalize_registry_date),
    };

    let mut gpus = Vec::new();
    for gpu in raw.gpus {
        let Some(name) = clean_opt(gpu.name.as_deref()) else {
            continue;
        };
        gpus.push(GpuInfo {
            name,
            provider: clean_opt(gpu.provider.as_deref()),
            driver_version: clean_opt(gpu.driver_version.as_deref()),
            driver_date: gpu
                .driver_date
                .as_deref()
                .and_then(normalize_registry_date),
            memory_bytes: gpu.memory_bytes.filter(|value| *value > 0),
        });
    }

    let adapters = normalize_adapters(raw.adapters);
    let monitors = normalize_monitors(raw.monitors);
    let (volumes, storage_error) = match storage {
        Ok(volumes) => (volumes, None),
        Err(error) => (Vec::new(), Some(error)),
    };

    SystemInfo {
        os,
        cpu,
        ram,
        firmware,
        gpus,
        adapters,
        monitors,
        volumes,
        storage_error,
    }
}

pub fn os_display_name(product_name: Option<&str>, build: Option<u32>) -> Option<String> {
    let trimmed = product_name?.trim();
    if trimmed.is_empty() {
        return None;
    }
    const WIN10: &[u8] = b"windows 10";
    let bytes = trimmed.as_bytes();
    if build.is_some_and(|value| value >= 22_000)
        && bytes.len() >= WIN10.len()
        && bytes[..WIN10.len()].eq_ignore_ascii_case(WIN10)
    {
        return Some(format!("Windows 11{}", &trimmed[WIN10.len()..]));
    }
    Some(trimmed.to_string())
}

pub fn architecture_label(arch_code: u16) -> Option<String> {
    match arch_code {
        0 => Some("x86".to_string()),
        5 => Some("ARM".to_string()),
        9 => Some("x64".to_string()),
        12 => Some("ARM64".to_string()),
        _ => None,
    }
}

pub fn format_uptime(ms: u64) -> String {
    let total_minutes = ms / 60_000;
    let days = total_minutes / 1_440;
    let hours = (total_minutes % 1_440) / 60;
    let minutes = total_minutes % 60;
    if days > 0 {
        let day_label = if days == 1 { "día" } else { "días" };
        let mut text = format!("{days} {day_label}");
        if hours > 0 && minutes > 0 {
            text.push_str(&format!(", {hours} h {minutes} min"));
        } else if hours > 0 {
            text.push_str(&format!(", {hours} h"));
        } else if minutes > 0 {
            text.push_str(&format!(", {minutes} min"));
        }
        text
    } else if hours > 0 && minutes > 0 {
        format!("{hours} h {minutes} min")
    } else if hours > 0 {
        format!("{hours} h")
    } else {
        format!("{minutes} min")
    }
}

pub fn format_unix_local_date(unix_seconds: u64) -> Option<String> {
    if unix_seconds == 0 {
        return None;
    }
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    const EPOCH_DIFF_SECONDS: u128 = 11_644_473_600;
    let ticks = (unix_seconds as u128)
        .checked_add(EPOCH_DIFF_SECONDS)?
        .checked_mul(10_000_000)?;
    if ticks > u64::MAX as u128 {
        return None;
    }
    let ticks = ticks as u64;
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    unsafe {
        FileTimeToSystemTime(&ft, &mut utc).ok()?;
    }
    let mut local = SYSTEMTIME::default();
    unsafe {
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
    }
    Some(format!(
        "{:02}/{:02}/{:04}",
        local.wDay, local.wMonth, local.wYear
    ))
}

pub fn normalize_registry_date(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parts: Vec<&str> = if trimmed.contains('-') {
        trimmed.split('-').collect()
    } else if trimmed.contains('/') {
        trimmed.split('/').collect()
    } else {
        return Some(trimmed.to_string());
    };
    if parts.len() == 3 {
        let month = parts[0].parse::<u32>();
        let day = parts[1].parse::<u32>();
        let year = parts[2];
        if let (Ok(month), Ok(day)) = (month, day) {
            if (1..=12).contains(&month)
                && (1..=31).contains(&day)
                && year.len() == 4
                && year.chars().all(|ch| ch.is_ascii_digit())
            {
                return Some(format!("{day:02}/{month:02}/{year}"));
            }
        }
    }
    Some(trimmed.to_string())
}

pub fn cpu_usage_percent(prev: CpuTimes, cur: CpuTimes) -> Option<u8> {
    if cur.idle < prev.idle || cur.kernel < prev.kernel || cur.user < prev.user {
        return None;
    }
    let idle = cur.idle - prev.idle;
    let kernel = cur.kernel - prev.kernel;
    let user = cur.user - prev.user;
    let total = kernel.checked_add(user)?;
    if total == 0 || idle > total {
        return None;
    }
    let busy = total - idle;
    let percent = ((busy as f64 / total as f64) * 100.0).round();
    Some(percent.clamp(0.0, 100.0) as u8)
}

pub fn average_mhz(values: &[u32]) -> Option<u32> {
    let mut count = 0u64;
    let mut sum = 0u128;
    for &value in values {
        if value > 0 {
            count += 1;
            sum += value as u128;
        }
    }
    if count == 0 {
        return None;
    }
    let average = (sum + (count as u128) / 2) / (count as u128);
    Some(average.min(u32::MAX as u128) as u32)
}

pub fn summarize_caches(entries: &[(u8, u32)]) -> (Option<u64>, Option<u64>, Option<u64>) {
    let mut totals = [0u64; 3];
    let mut present = [false; 3];
    for &(level, size) in entries {
        if (1..=3).contains(&level) {
            let index = (level - 1) as usize;
            present[index] = true;
            totals[index] = totals[index].saturating_add(size as u64);
        }
    }
    (
        present[0].then_some(totals[0]),
        present[1].then_some(totals[1]),
        present[2].then_some(totals[2]),
    )
}

pub fn ram_metrics(
    total: Option<u64>,
    available: Option<u64>,
    installed_kb: Option<u64>,
) -> RamInfo {
    let used_bytes = match (total, available) {
        (Some(total), Some(available)) => Some(total.saturating_sub(available)),
        _ => None,
    };
    let usage_percent = match (total, used_bytes) {
        (Some(total), Some(used)) if total > 0 => {
            let percent = ((used as f64 / total as f64) * 100.0).round();
            Some(percent.clamp(0.0, 100.0) as u8)
        }
        _ => None,
    };
    let installed_bytes = installed_kb.and_then(|kb| (kb > 0).then(|| kb.saturating_mul(1024)));
    RamInfo {
        total_bytes: total,
        used_bytes,
        available_bytes: available,
        installed_bytes,
        usage_percent,
    }
}

pub fn format_mac(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }
    Some(
        bytes
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect::<Vec<_>>()
            .join(":"),
    )
}

pub fn format_link_speed(bps: u64) -> Option<String> {
    if bps == 0 {
        return None;
    }
    if bps >= 1_000_000_000 {
        Some(format!("{:.1} Gbps", bps as f64 / 1_000_000_000.0))
    } else if bps >= 1_000_000 {
        Some(format!("{} Mbps", ((bps as f64) / 1_000_000.0).round() as u64))
    } else if bps >= 1_000 {
        Some(format!("{} Kbps", ((bps as f64) / 1_000.0).round() as u64))
    } else {
        Some(format!("{bps} bps"))
    }
}

pub fn format_ipv4(bytes: [u8; 4]) -> String {
    format!("{}.{}.{}.{}", bytes[0], bytes[1], bytes[2], bytes[3])
}

pub fn adapter_kind(if_type: u32) -> AdapterKind {
    match if_type {
        6 => AdapterKind::Ethernet,
        71 => AdapterKind::Wifi,
        _ => AdapterKind::Other,
    }
}

pub fn normalize_adapters(raw: Vec<RawAdapterInfo>) -> Vec<NetworkAdapterInfo> {
    let mut out = Vec::new();
    for adapter in raw {
        if adapter.if_type == 24 || adapter.if_type == 131 {
            continue;
        }
        let Some(mac) = format_mac(&adapter.mac) else {
            continue;
        };
        let friendly = clean_opt(adapter.friendly_name.as_deref());
        let description = clean_opt(adapter.description.as_deref());
        let Some(name) = friendly.or_else(|| description.clone()) else {
            continue;
        };
        let mut ipv4: Vec<String> = adapter.ipv4.iter().map(|addr| format_ipv4(*addr)).collect();
        ipv4.sort();
        ipv4.dedup();
        out.push(NetworkAdapterInfo {
            name,
            description,
            kind: adapter_kind(adapter.if_type),
            mac: Some(mac),
            ipv4,
            up: adapter.up,
            // `u64::MAX` is NDIS_LINK_SPEED_UNKNOWN (disconnected adapters):
            // keep it as None instead of showing an invented gigantic speed.
            link_speed_bps: (adapter.link_speed_bps > 0
                && adapter.link_speed_bps != u64::MAX)
                .then_some(adapter.link_speed_bps),
        });
    }
    out.sort_by(|a, b| {
        b.up.cmp(&a.up)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out
}

pub fn normalize_monitors(raw: Vec<RawMonitorInfo>) -> Vec<MonitorInfo> {
    let mut out: Vec<MonitorInfo> = raw
        .into_iter()
        .filter(|monitor| monitor.width > 0 && monitor.height > 0)
        .map(|monitor| MonitorInfo {
            name: clean_opt(monitor.name.as_deref()),
            width: monitor.width,
            height: monitor.height,
            refresh_hz: monitor.refresh_hz.filter(|hz| *hz > 1),
            primary: monitor.primary,
        })
        .collect();
    out.sort_by(|a, b| {
        b.primary.cmp(&a.primary).then_with(|| match (&a.name, &b.name) {
            (Some(left), Some(right)) => left.to_lowercase().cmp(&right.to_lowercase()),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        })
    });
    out
}

pub fn local_datetime() -> String {
    let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!(
        "{:02}/{:02}/{:04} {:02}:{:02}",
        st.wDay, st.wMonth, st.wYear, st.wHour, st.wMinute
    )
}

mod win32 {
    use super::{
        CpuTimes, RawAdapterInfo, RawCpuInfo, RawFirmwareInfo, RawGpuInfo, RawMemoryInfo,
        RawMonitorInfo, RawOsInfo, RawSystemSnapshot, cpu_usage_percent,
    };
    use std::mem::size_of;
    use std::time::Duration;

    use windows::Win32::Foundation::{
        ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, FILETIME, LPARAM, RECT,
    };
    use windows::Win32::Graphics::Gdi::{
        DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW,
        HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
    };
    use windows::Win32::NetworkManagement::IpHelper::{
        GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST,
        GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows::Win32::Networking::WinSock::{AF_INET, AF_UNSPEC, SOCKADDR_IN};
    use windows::Win32::System::Power::{
        CallNtPowerInformation, PROCESSOR_POWER_INFORMATION, ProcessorInformation,
    };
    use windows::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY, REG_BINARY, REG_DWORD, REG_EXPAND_SZ,
        REG_QWORD, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW,
        RegQueryValueExW,
    };
    use windows::Win32::System::SystemInformation::{
        ComputerNameDnsHostname, GetComputerNameExW, GetLogicalProcessorInformationEx,
        GetNativeSystemInfo, GetPhysicallyInstalledSystemMemory, GetTickCount64, GlobalMemoryStatusEx,
        MEMORYSTATUSEX, RelationCache, RelationProcessorCore,
        SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX, SYSTEM_INFO,
    };
    use windows::Win32::System::Threading::{GetActiveProcessorCount, GetSystemTimes};
    use windows::Win32::System::WindowsProgramming::GetUserNameW;
    use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
    use windows::core::{BOOL, PCWSTR, PWSTR};

    const ALL_PROCESSOR_GROUPS: u16 = 0xFFFF;

    struct RegKey(HKEY);

    impl Drop for RegKey {
        fn drop(&mut self) {
            let _ = unsafe { RegCloseKey(self.0) };
        }
    }

    fn wide_null(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn utf16_buf_string(buf: &[u16]) -> Option<String> {
        let end = buf.iter().position(|&unit| unit == 0).unwrap_or(buf.len());
        let text = String::from_utf16_lossy(&buf[..end]).trim().to_string();
        (!text.is_empty()).then_some(text)
    }

    fn open_key(path: &str) -> Option<RegKey> {
        let wide = wide_null(path);
        let mut key = HKEY::default();
        let status = unsafe {
            RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(wide.as_ptr()),
                Some(0),
                KEY_READ | KEY_WOW64_64KEY,
                &mut key,
            )
        };
        (status == ERROR_SUCCESS).then_some(RegKey(key))
    }

    fn read_raw_value(key: HKEY, value: &str) -> Option<(REG_VALUE_TYPE, Vec<u8>)> {
        let wide = wide_null(value);
        let mut value_type = REG_VALUE_TYPE(0);
        let mut size = 0u32;
        let status = unsafe {
            RegQueryValueExW(
                key,
                PCWSTR(wide.as_ptr()),
                None,
                Some(&mut value_type),
                None,
                Some(&mut size),
            )
        };
        if status != ERROR_SUCCESS && status != ERROR_MORE_DATA {
            return None;
        }
        if size == 0 {
            return Some((value_type, Vec::new()));
        }
        for _ in 0..2 {
            let mut buffer = vec![0u8; size as usize];
            let mut read_size = size;
            let status = unsafe {
                RegQueryValueExW(
                    key,
                    PCWSTR(wide.as_ptr()),
                    None,
                    Some(&mut value_type),
                    Some(buffer.as_mut_ptr()),
                    Some(&mut read_size),
                )
            };
            if status == ERROR_SUCCESS {
                buffer.truncate(read_size as usize);
                return Some((value_type, buffer));
            }
            if status == ERROR_MORE_DATA && read_size > size {
                size = read_size;
                continue;
            }
            return None;
        }
        None
    }

    fn read_string(key: HKEY, value: &str) -> Option<String> {
        let (value_type, data) = read_raw_value(key, value)?;
        if value_type != REG_SZ && value_type != REG_EXPAND_SZ {
            return None;
        }
        let mut units = Vec::with_capacity(data.len() / 2);
        for chunk in data.chunks_exact(2) {
            units.push(u16::from_le_bytes([chunk[0], chunk[1]]));
        }
        let end = units.iter().position(|&unit| unit == 0).unwrap_or(units.len());
        let text = String::from_utf16_lossy(&units[..end]).trim().to_string();
        (!text.is_empty()).then_some(text)
    }

    fn read_dword(key: HKEY, value: &str) -> Option<u32> {
        let (value_type, data) = read_raw_value(key, value)?;
        if value_type != REG_DWORD || data.len() < 4 {
            return None;
        }
        Some(u32::from_le_bytes([data[0], data[1], data[2], data[3]]))
    }

    fn read_qword_or_dword(key: HKEY, value: &str) -> Option<u64> {
        let (value_type, data) = read_raw_value(key, value)?;
        if value_type == REG_QWORD && data.len() >= 8 {
            let mut bytes = [0u8; 8];
            bytes.copy_from_slice(&data[..8]);
            return Some(u64::from_le_bytes(bytes));
        }
        if value_type == REG_DWORD && data.len() >= 4 {
            return Some(u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as u64);
        }
        None
    }

    fn read_binary_u64(key: HKEY, value: &str) -> Option<u64> {
        let (value_type, data) = read_raw_value(key, value)?;
        if value_type == REG_QWORD && data.len() >= 8 {
            let mut bytes = [0u8; 8];
            bytes.copy_from_slice(&data[..8]);
            return Some(u64::from_le_bytes(bytes));
        }
        if value_type == REG_DWORD && data.len() >= 4 {
            return Some(u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as u64);
        }
        if value_type == REG_BINARY {
            if data.len() >= 8 {
                let mut bytes = [0u8; 8];
                bytes.copy_from_slice(&data[..8]);
                return Some(u64::from_le_bytes(bytes));
            }
            if data.len() >= 4 {
                return Some(u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as u64);
            }
        }
        None
    }

    fn subkeys(key: HKEY) -> Vec<String> {
        let mut names = Vec::new();
        for index in 0..4096u32 {
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            let status = unsafe {
                RegEnumKeyExW(
                    key,
                    index,
                    Some(PWSTR(name.as_mut_ptr())),
                    &mut len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if status == ERROR_NO_MORE_ITEMS {
                break;
            }
            if status != ERROR_SUCCESS {
                break;
            }
            let name = String::from_utf16_lossy(&name[..len as usize]);
            if !name.is_empty() {
                names.push(name);
            }
        }
        names
    }

    fn computer_name() -> Option<String> {
        let mut size = 256u32;
        let mut buffer = vec![0u16; size as usize];
        let status = unsafe {
            GetComputerNameExW(
                ComputerNameDnsHostname,
                Some(PWSTR(buffer.as_mut_ptr())),
                &mut size,
            )
        };
        if status.is_err() {
            if size as usize > buffer.len() {
                buffer = vec![0u16; size as usize];
                let mut retry_size = size;
                if unsafe {
                    GetComputerNameExW(
                        ComputerNameDnsHostname,
                        Some(PWSTR(buffer.as_mut_ptr())),
                        &mut retry_size,
                    )
                }
                .is_err()
                {
                    return None;
                }
            } else {
                return None;
            }
        }
        utf16_buf_string(&buffer)
    }

    fn user_name() -> Option<String> {
        let mut size = 256u32;
        let mut buffer = vec![0u16; size as usize];
        let result = unsafe { GetUserNameW(Some(PWSTR(buffer.as_mut_ptr())), &mut size) };
        if result.is_err() {
            if size as usize > buffer.len() {
                buffer = vec![0u16; size as usize];
                let mut retry_size = size;
                if unsafe { GetUserNameW(Some(PWSTR(buffer.as_mut_ptr())), &mut retry_size) }.is_err()
                {
                    return None;
                }
            } else {
                return None;
            }
        }
        utf16_buf_string(&buffer)
    }

    fn architecture_code() -> Option<u16> {
        let mut info = SYSTEM_INFO::default();
        unsafe { GetNativeSystemInfo(&mut info) };
        Some(unsafe { info.Anonymous.Anonymous.wProcessorArchitecture.0 })
    }

    fn read_os() -> RawOsInfo {
        let mut raw = RawOsInfo {
            hostname: computer_name(),
            user: user_name(),
            arch_code: architecture_code(),
            uptime_ms: Some(unsafe { GetTickCount64() }),
            ..RawOsInfo::default()
        };
        if let Some(key) = open_key("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion") {
            raw.product_name = read_string(key.0, "ProductName");
            raw.display_version =
                read_string(key.0, "DisplayVersion").or_else(|| read_string(key.0, "ReleaseId"));
            raw.current_build = read_string(key.0, "CurrentBuild");
            raw.ubr = read_dword(key.0, "UBR");
            raw.install_unix = read_dword(key.0, "InstallDate").map(u64::from);
        }
        raw
    }

    fn logical_processor_buffer(
        relationship: windows::Win32::System::SystemInformation::LOGICAL_PROCESSOR_RELATIONSHIP,
    ) -> Option<(Vec<u64>, usize)> {
        let mut needed = 0u32;
        let _ = unsafe {
            GetLogicalProcessorInformationEx(relationship, None, &mut needed)
        };
        if needed == 0 {
            return None;
        }
        for _ in 0..2 {
            let words = (needed as usize).div_ceil(8);
            let mut buffer = vec![0u64; words.max(1)];
            let mut returned = needed;
            let result = unsafe {
                GetLogicalProcessorInformationEx(
                    relationship,
                    Some(buffer.as_mut_ptr() as *mut SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX),
                    &mut returned,
                )
            };
            if result.is_ok() {
                return Some((buffer, returned as usize));
            }
            if returned > needed {
                needed = returned;
                continue;
            }
            return None;
        }
        None
    }

    fn physical_cores() -> Option<u32> {
        let (buffer, returned) = logical_processor_buffer(RelationProcessorCore)?;
        let base = buffer.as_ptr() as *const u8;
        let limit = (buffer.len() * size_of::<u64>()).min(returned);
        let mut offset = 0usize;
        let mut count = 0u32;
        while offset + 8 <= limit {
            let size = unsafe { std::ptr::read_unaligned(base.add(offset + 4) as *const u32) } as usize;
            if size < 8 || offset.checked_add(size).is_none_or(|end| end > limit) {
                break;
            }
            count = count.saturating_add(1);
            offset += size;
        }
        (count > 0).then_some(count)
    }

    fn cache_entries() -> Vec<(u8, u32)> {
        use windows::Win32::System::SystemInformation::CACHE_RELATIONSHIP;
        let Some((buffer, returned)) = logical_processor_buffer(RelationCache) else {
            return Vec::new();
        };
        let base = buffer.as_ptr() as *const u8;
        let limit = (buffer.len() * size_of::<u64>()).min(returned);
        let cache_size = size_of::<CACHE_RELATIONSHIP>();
        let mut entries = Vec::new();
        let mut offset = 0usize;
        while offset + 8 <= limit {
            let size = unsafe { std::ptr::read_unaligned(base.add(offset + 4) as *const u32) } as usize;
            if size < 8 || offset.checked_add(size).is_none_or(|end| end > limit) {
                break;
            }
            if size >= 8 + cache_size {
                let cache = unsafe {
                    std::ptr::read_unaligned(base.add(offset + 8) as *const CACHE_RELATIONSHIP)
                };
                if cache.CacheSize > 0 {
                    entries.push((cache.Level, cache.CacheSize));
                }
            }
            offset += size;
        }
        entries
    }

    fn processor_power() -> (Vec<u32>, Vec<u32>) {
        let processors = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) };
        if processors == 0 {
            return (Vec::new(), Vec::new());
        }
        let count = processors as usize;
        let mut buffer = vec![PROCESSOR_POWER_INFORMATION::default(); count];
        let bytes = count * size_of::<PROCESSOR_POWER_INFORMATION>();
        let status = unsafe {
            CallNtPowerInformation(
                ProcessorInformation,
                None,
                0,
                Some(buffer.as_mut_ptr() as *mut core::ffi::c_void),
                bytes as u32,
            )
        };
        if status.0 < 0 {
            return (Vec::new(), Vec::new());
        }
        let mut current = Vec::new();
        let mut maximum = Vec::new();
        for entry in buffer {
            if entry.CurrentMhz > 0 {
                current.push(entry.CurrentMhz);
            }
            for value in [entry.MhzLimit, entry.MaxMhz] {
                if value > 0 {
                    maximum.push(value);
                }
            }
        }
        (current, maximum)
    }

    fn filetime_to_u64(ft: FILETIME) -> u64 {
        ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64
    }

    fn read_system_times() -> Option<CpuTimes> {
        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
        Some(CpuTimes {
            idle: filetime_to_u64(idle),
            kernel: filetime_to_u64(kernel),
            user: filetime_to_u64(user),
        })
    }

    fn sample_cpu_usage() -> Option<u8> {
        let first = read_system_times()?;
        std::thread::sleep(Duration::from_millis(250));
        let second = read_system_times()?;
        cpu_usage_percent(first, second)
    }

    fn read_cpu() -> RawCpuInfo {
        let mut raw = RawCpuInfo::default();
        if let Some(key) = open_key("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0") {
            raw.name = read_string(key.0, "ProcessorNameString");
            raw.vendor = read_string(key.0, "VendorIdentifier");
            raw.nominal_mhz = read_dword(key.0, "~MHz");
        }
        raw.physical_cores = physical_cores();
        let logical = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) };
        raw.logical_cores = (logical > 0).then_some(logical);
        raw.cache_entries = cache_entries();
        let (current, maximum) = processor_power();
        raw.current_mhz_values = current;
        raw.max_mhz_values = maximum;
        raw.usage_percent = sample_cpu_usage();
        raw
    }

    fn read_memory() -> RawMemoryInfo {
        let mut info = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..MEMORYSTATUSEX::default()
        };
        let mut raw = RawMemoryInfo::default();
        if unsafe { GlobalMemoryStatusEx(&mut info) }.is_ok() {
            raw.total_bytes = Some(info.ullTotalPhys);
            raw.available_bytes = Some(info.ullAvailPhys);
        }
        let mut installed_kb = 0u64;
        if unsafe { GetPhysicallyInstalledSystemMemory(&mut installed_kb) }.is_ok()
            && installed_kb > 0
        {
            raw.installed_kb = Some(installed_kb);
        }
        raw
    }

    fn read_firmware() -> RawFirmwareInfo {
        let mut raw = RawFirmwareInfo::default();
        if let Some(key) = open_key("HARDWARE\\DESCRIPTION\\System\\BIOS") {
            raw.system_manufacturer = read_string(key.0, "SystemManufacturer");
            raw.system_model = read_string(key.0, "SystemProductName");
            raw.board_manufacturer = read_string(key.0, "BaseBoardManufacturer");
            raw.board_product = read_string(key.0, "BaseBoardProduct");
            raw.bios_vendor = read_string(key.0, "BIOSVendor");
            raw.bios_version = read_string(key.0, "BIOSVersion");
            raw.bios_date = read_string(key.0, "BIOSReleaseDate");
        }
        raw
    }

    fn read_gpus() -> Vec<RawGpuInfo> {
        let class_path =
            "SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}";
        let Some(class_key) = open_key(class_path) else {
            return Vec::new();
        };
        let mut names: Vec<String> = subkeys(class_key.0)
            .into_iter()
            .filter(|name| !name.is_empty() && name.chars().all(|ch| ch.is_ascii_digit()))
            .collect();
        names.sort();
        let mut out = Vec::new();
        for name in names {
            let Some(key) = open_key(&format!("{class_path}\\{name}")) else {
                continue;
            };
            let Some(desc) = read_string(key.0, "DriverDesc") else {
                continue;
            };
            let memory = read_qword_or_dword(key.0, "HardwareInformation.qwMemorySize")
                .filter(|value| *value > 0)
                .or_else(|| read_binary_u64(key.0, "HardwareInformation.MemorySize"))
                .filter(|value| *value > 0);
            out.push(RawGpuInfo {
                name: Some(desc),
                provider: read_string(key.0, "ProviderName"),
                driver_version: read_string(key.0, "DriverVersion"),
                driver_date: read_string(key.0, "DriverDate"),
                memory_bytes: memory,
            });
        }
        out
    }

    fn pwstr_string(value: PWSTR) -> Option<String> {
        if value.0.is_null() {
            return None;
        }
        unsafe { value.to_string() }.ok()
    }

    fn read_adapters() -> Vec<RawAdapterInfo> {
        let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
        let mut size = 16 * 1024u32;
        for _ in 0..3 {
            let words = (size as usize).div_ceil(8);
            let mut buffer = vec![0u64; words.max(1)];
            let result = unsafe {
                GetAdaptersAddresses(
                    AF_UNSPEC.0 as u32,
                    flags,
                    None,
                    Some(buffer.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                    &mut size,
                )
            };
            if result == 0 {
                let mut adapters = Vec::new();
                let mut current = buffer.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
                while !current.is_null() {
                    let adapter = unsafe { &*current };
                    let mac_len = (adapter.PhysicalAddressLength as usize)
                        .min(adapter.PhysicalAddress.len());
                    let mac = adapter.PhysicalAddress[..mac_len].to_vec();
                    let mut ipv4 = Vec::new();
                    let mut unicast = adapter.FirstUnicastAddress;
                    while !unicast.is_null() {
                        let entry = unsafe { &*unicast };
                        let sockaddr = entry.Address.lpSockaddr;
                        if !sockaddr.is_null()
                            && entry.Address.iSockaddrLength >= size_of::<SOCKADDR_IN>() as i32
                            && unsafe { (*sockaddr).sa_family } == AF_INET
                        {
                            let sin = unsafe { &*(sockaddr as *const SOCKADDR_IN) };
                            let bytes = unsafe { sin.sin_addr.S_un.S_addr }.to_ne_bytes();
                            ipv4.push(bytes);
                        }
                        unicast = entry.Next;
                    }
                    adapters.push(RawAdapterInfo {
                        friendly_name: pwstr_string(adapter.FriendlyName),
                        description: pwstr_string(adapter.Description),
                        if_type: adapter.IfType,
                        mac,
                        ipv4,
                        up: adapter.OperStatus.0 == 1,
                        link_speed_bps: adapter.TransmitLinkSpeed,
                    });
                    current = adapter.Next;
                }
                return adapters;
            }
            if result != 111 {
                return Vec::new();
            }
        }
        Vec::new()
    }

    unsafe extern "system" fn monitor_callback(
        monitor: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        if lparam.0 == 0 {
            return BOOL(1);
        }
        let out = unsafe { &mut *(lparam.0 as *mut Vec<RawMonitorInfo>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if unsafe {
            GetMonitorInfoW(monitor, &mut info.monitorInfo as *mut MONITORINFO)
        }
        .as_bool()
        {
            let width = (info.monitorInfo.rcMonitor.right - info.monitorInfo.rcMonitor.left)
                .max(0) as u32;
            let height = (info.monitorInfo.rcMonitor.bottom - info.monitorInfo.rcMonitor.top)
                .max(0) as u32;
            let mut mode = DEVMODEW::default();
            mode.dmSize = size_of::<DEVMODEW>() as u16;
            let mut final_width = width;
            let mut final_height = height;
            let mut refresh = None;
            if unsafe {
                EnumDisplaySettingsW(PCWSTR(info.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode)
            }
            .as_bool()
            {
                if mode.dmPelsWidth > 0 && mode.dmPelsHeight > 0 {
                    final_width = mode.dmPelsWidth;
                    final_height = mode.dmPelsHeight;
                }
                if mode.dmDisplayFrequency > 1 {
                    refresh = Some(mode.dmDisplayFrequency);
                }
            }
            let name = utf16_buf_string(&info.szDevice);
            let primary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0;
            out.push(RawMonitorInfo {
                name,
                width: final_width,
                height: final_height,
                refresh_hz: refresh,
                primary,
            });
        }
        BOOL(1)
    }

    fn read_monitors() -> Vec<RawMonitorInfo> {
        let mut monitors = Vec::new();
        unsafe {
            let _ = EnumDisplayMonitors(
                None,
                None,
                Some(monitor_callback),
                LPARAM((&mut monitors as *mut Vec<RawMonitorInfo>) as isize),
            );
        }
        monitors
    }

    pub(super) fn read_raw_system() -> Result<RawSystemSnapshot, String> {
        Ok(RawSystemSnapshot {
            os: read_os(),
            cpu: read_cpu(),
            memory: read_memory(),
            firmware: read_firmware(),
            gpus: read_gpus(),
            adapters: read_adapters(),
            monitors: read_monitors(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::VolumeKind;

    fn sample_volume(letter: &str, kind: VolumeKind, used: u64, total: u64) -> Volume {
        Volume {
            id: letter.to_string(),
            root: format!("{letter}\\"),
            letter: letter.to_string(),
            label: None,
            fs: Some("NTFS".into()),
            kind,
            bus: None,
            trim_enabled: None,
            total_bytes: total,
            free_bytes: total.saturating_sub(used),
            used_bytes: used,
        }
    }

    fn sample_raw() -> RawSystemSnapshot {
        RawSystemSnapshot {
            os: RawOsInfo {
                hostname: Some("  EQUIPO-REAL  ".into()),
                user: Some("Ana".into()),
                product_name: Some("Windows 10 Pro".into()),
                display_version: Some("26H2".into()),
                current_build: Some("26300".into()),
                ubr: Some(10251),
                install_unix: Some(1_700_000_000),
                arch_code: Some(9),
                uptime_ms: Some((3 * 86_400 + 14 * 3600 + 5 * 60) * 1000),
            },
            cpu: RawCpuInfo {
                name: Some("  AMD Ryzen 7 5800H  ".into()),
                vendor: Some("AuthenticAMD".into()),
                physical_cores: Some(8),
                logical_cores: Some(16),
                nominal_mhz: Some(3200),
                current_mhz_values: vec![3000, 3500, 0],
                max_mhz_values: vec![4400, 4200],
                cache_entries: vec![(1, 64 * 1024), (1, 64 * 1024), (2, 512 * 1024), (3, 16 * 1024 * 1024)],
                usage_percent: Some(23),
            },
            memory: RawMemoryInfo {
                total_bytes: Some(16 * 1024 * 1024 * 1024),
                available_bytes: Some(10 * 1024 * 1024 * 1024),
                installed_kb: Some(16 * 1024 * 1024),
            },
            firmware: RawFirmwareInfo {
                system_manufacturer: Some("HP".into()),
                system_model: Some("Victus".into()),
                board_manufacturer: Some("HP".into()),
                board_product: Some("8A3C".into()),
                bios_vendor: Some("AMI".into()),
                bios_version: Some("F.22".into()),
                bios_date: Some("07/23/2024".into()),
            },
            gpus: vec![
                RawGpuInfo {
                    name: Some("Radeon".into()),
                    provider: Some("AMD".into()),
                    driver_version: Some("31.0".into()),
                    driver_date: Some("5-19-2026".into()),
                    memory_bytes: Some(1024),
                },
                RawGpuInfo {
                    name: Some("   ".into()),
                    provider: None,
                    driver_version: None,
                    driver_date: None,
                    memory_bytes: None,
                },
            ],
            adapters: vec![
                RawAdapterInfo {
                    friendly_name: Some("Ethernet".into()),
                    description: Some("Realtek".into()),
                    if_type: 6,
                    mac: vec![0x84, 0x69, 0x93, 0x68, 0x2D, 0x96],
                    ipv4: vec![[192, 168, 1, 20]],
                    up: false,
                    link_speed_bps: 0,
                },
                RawAdapterInfo {
                    friendly_name: Some("Wi-Fi".into()),
                    description: Some("MediaTek".into()),
                    if_type: 71,
                    mac: vec![0x14, 0x13, 0x33, 0x8C, 0x9C, 0x49],
                    ipv4: vec![[192, 168, 1, 42], [10, 0, 0, 2], [192, 168, 1, 42]],
                    up: true,
                    link_speed_bps: 1_200_000_000,
                },
                RawAdapterInfo {
                    friendly_name: Some("Loopback".into()),
                    if_type: 24,
                    mac: vec![1, 2, 3, 4, 5, 6],
                    ..RawAdapterInfo::default()
                },
                RawAdapterInfo {
                    friendly_name: Some("Sin MAC".into()),
                    if_type: 6,
                    mac: Vec::new(),
                    ..RawAdapterInfo::default()
                },
            ],
            monitors: vec![
                RawMonitorInfo {
                    name: Some("Monitor B".into()),
                    width: 3440,
                    height: 1440,
                    refresh_hz: Some(100),
                    primary: false,
                },
                RawMonitorInfo {
                    name: Some("  Monitor A  ".into()),
                    width: 1920,
                    height: 1080,
                    refresh_hz: Some(1),
                    primary: true,
                },
                RawMonitorInfo {
                    name: Some("Cero".into()),
                    width: 0,
                    height: 1080,
                    refresh_hz: Some(60),
                    primary: false,
                },
            ],
        }
    }

    #[test]
    fn normalizes_real_snapshot_and_storage() {
        let volumes = vec![
            sample_volume("C:", VolumeKind::Ssd, 300, 1000),
            sample_volume("D:", VolumeKind::Hdd, 500, 1000),
            sample_volume("E:", VolumeKind::Removable, 10, 100),
            sample_volume("F:", VolumeKind::Optical, 1, 10),
        ];
        let info = normalize_system(sample_raw(), Ok(volumes));
        assert_eq!(info.os.hostname.as_deref(), Some("EQUIPO-REAL"));
        assert_eq!(info.os.name.as_deref(), Some("Windows 11 Pro"));
        assert_eq!(info.os.version.as_deref(), Some("26H2"));
        assert_eq!(info.os.build.as_deref(), Some("26300.10251"));
        assert_eq!(info.os.architecture.as_deref(), Some("x64"));
        assert!(info.os.installed_at.as_deref().is_some_and(|date| date.len() == 10));
        assert_eq!(info.os.uptime.as_deref(), Some("3 días, 14 h 5 min"));

        assert_eq!(info.cpu.name.as_deref(), Some("AMD Ryzen 7 5800H"));
        assert_eq!(info.cpu.physical_cores, Some(8));
        assert_eq!(info.cpu.logical_cores, Some(16));
        assert_eq!(info.cpu.current_mhz, Some(3250));
        assert_eq!(info.cpu.max_mhz, Some(4400));
        assert_eq!(info.cpu.cache_l1_bytes, Some(128 * 1024));
        assert_eq!(info.cpu.cache_l2_bytes, Some(512 * 1024));
        assert_eq!(info.cpu.cache_l3_bytes, Some(16 * 1024 * 1024));
        assert_eq!(info.cpu.usage_percent, Some(23));

        assert_eq!(info.ram.total_bytes, Some(16 * 1024 * 1024 * 1024));
        assert_eq!(info.ram.used_bytes, Some(6 * 1024 * 1024 * 1024));
        assert_eq!(info.ram.usage_percent, Some(38));
        assert_eq!(info.ram.installed_bytes, Some(16 * 1024 * 1024 * 1024));

        assert_eq!(info.firmware.system_model.as_deref(), Some("Victus"));
        assert_eq!(info.firmware.bios_date.as_deref(), Some("23/07/2024"));

        assert_eq!(info.gpus.len(), 1);
        assert_eq!(info.gpus[0].name, "Radeon");
        assert_eq!(info.gpus[0].driver_date.as_deref(), Some("19/05/2026"));

        assert_eq!(info.adapters.len(), 2);
        assert_eq!(info.adapters[0].name, "Wi-Fi");
        assert!(info.adapters[0].up);
        assert_eq!(info.adapters[0].kind, AdapterKind::Wifi);
        assert_eq!(info.adapters[0].mac.as_deref(), Some("14:13:33:8C:9C:49"));
        assert_eq!(info.adapters[0].ipv4, vec!["10.0.0.2", "192.168.1.42"]);
        assert_eq!(info.adapters[1].name, "Ethernet");
        assert!(!info.adapters[1].up);
        assert!(info.adapters[1].link_speed_bps.is_none());

        assert_eq!(info.monitors.len(), 2);
        assert_eq!(info.monitors[0].name.as_deref(), Some("Monitor A"));
        assert!(info.monitors[0].primary);
        assert!(info.monitors[0].refresh_hz.is_none());
        assert_eq!(info.monitors[1].refresh_hz, Some(100));

        assert_eq!(info.volumes.len(), 4);
        assert_eq!(info.storage_error, None);
        assert_eq!(info.fixed_storage_usage(), Some((800, 2000)));
    }

    #[test]
    fn storage_error_is_isolated_and_missing_fields_degrade() {
        let mut raw = sample_raw();
        raw.os.product_name = None;
        raw.os.display_version = None;
        raw.os.current_build = None;
        raw.os.install_unix = Some(0);
        raw.os.arch_code = Some(99);
        raw.os.uptime_ms = None;
        raw.cpu.name = Some("  ".into());
        raw.cpu.current_mhz_values = vec![0, 0];
        raw.cpu.max_mhz_values = vec![0];
        raw.cpu.nominal_mhz = Some(0);
        raw.cpu.cache_entries = Vec::new();
        raw.memory.total_bytes = Some(0);
        raw.memory.available_bytes = Some(10);
        raw.memory.installed_kb = Some(0);
        raw.firmware.bios_date = Some("   ".into());
        let info = normalize_system(raw, Err("unidades no disponibles".into()));
        assert_eq!(info.storage_error.as_deref(), Some("unidades no disponibles"));
        assert!(info.volumes.is_empty());
        assert!(info.os.name.is_none());
        assert!(info.os.version.is_none());
        assert!(info.os.build.is_none());
        assert!(info.os.installed_at.is_none());
        assert!(info.os.architecture.is_none());
        assert!(info.os.uptime.is_none());
        assert!(info.cpu.name.is_none());
        assert!(info.cpu.current_mhz.is_none());
        assert!(info.cpu.max_mhz.is_none());
        assert!(info.cpu.cache_l1_bytes.is_none());
        assert_eq!(info.ram.usage_percent, None);
        assert_eq!(info.ram.used_bytes, Some(0));
        assert!(info.ram.installed_bytes.is_none());
        assert!(info.firmware.bios_date.is_none());
        assert_eq!(info.fixed_storage_usage(), None);
    }

    struct FakeOps(Result<RawSystemSnapshot, String>);

    impl SpeccyOps for FakeOps {
        fn read_raw_system(&self) -> Result<RawSystemSnapshot, String> {
            self.0.clone()
        }
    }

    #[test]
    fn collect_with_fake_ops_propagates_ops_error_and_normalizes() {
        let ok = collect_system_with(&FakeOps(Ok(sample_raw())), Ok(Vec::new())).unwrap();
        assert_eq!(ok.os.hostname.as_deref(), Some("EQUIPO-REAL"));
        let err = collect_system_with(&FakeOps(Err("fallo global".into())), Ok(Vec::new()));
        assert_eq!(err.unwrap_err(), "fallo global");
    }

    #[test]
    fn os_name_architecture_uptime_and_dates() {
        assert_eq!(
            os_display_name(Some("Windows 10 Pro"), Some(22_000)).as_deref(),
            Some("Windows 11 Pro")
        );
        assert_eq!(
            os_display_name(Some("windows 10 home"), Some(26_300)).as_deref(),
            Some("Windows 11 home")
        );
        assert_eq!(
            os_display_name(Some("Windows 10 Pro"), Some(19_045)).as_deref(),
            Some("Windows 10 Pro")
        );
        assert_eq!(
            os_display_name(Some("Windows 11 Pro"), Some(26_100)).as_deref(),
            Some("Windows 11 Pro")
        );
        assert_eq!(os_display_name(Some("  "), Some(26_300)), None);
        assert_eq!(os_display_name(None, Some(26_300)), None);

        assert_eq!(architecture_label(0).as_deref(), Some("x86"));
        assert_eq!(architecture_label(5).as_deref(), Some("ARM"));
        assert_eq!(architecture_label(9).as_deref(), Some("x64"));
        assert_eq!(architecture_label(12).as_deref(), Some("ARM64"));
        assert_eq!(architecture_label(42), None);

        assert_eq!(format_uptime(0), "0 min");
        assert_eq!(format_uptime(45 * 60_000), "45 min");
        assert_eq!(format_uptime((3 * 3600 + 5 * 60) * 1000), "3 h 5 min");
        assert_eq!(format_uptime(86_400_000), "1 día");
        assert_eq!(
            format_uptime((3 * 86_400 + 14 * 3600 + 5 * 60) * 1000),
            "3 días, 14 h 5 min"
        );
        assert_eq!(format_uptime((2 * 86_400 + 60) * 1000), "2 días, 1 min");
        assert!(format_uptime(u64::MAX).contains("días"));

        assert_eq!(normalize_registry_date("7-29-2026").as_deref(), Some("29/07/2026"));
        assert_eq!(normalize_registry_date("07/23/2024").as_deref(), Some("23/07/2024"));
        assert_eq!(normalize_registry_date(" 2024-07-23 ").as_deref(), Some("2024-07-23"));
        assert_eq!(normalize_registry_date("13/01/2024").as_deref(), Some("13/01/2024"));
        assert_eq!(normalize_registry_date("  "), None);

        assert_eq!(format_unix_local_date(0), None);
        assert_eq!(format_unix_local_date(u64::MAX), None);
        let date = format_unix_local_date(1_700_000_000).unwrap();
        assert_eq!(date.len(), 10);
        assert_eq!(date.chars().filter(|ch| *ch == '/').count(), 2);
    }

    #[test]
    fn cpu_usage_average_cache_and_ram_edge_cases() {
        let prev = CpuTimes {
            idle: 100,
            kernel: 100,
            user: 100,
        };
        assert_eq!(
            cpu_usage_percent(
                prev,
                CpuTimes {
                    idle: 150,
                    kernel: 150,
                    user: 250
                }
            ),
            Some(75)
        );
        assert_eq!(
            cpu_usage_percent(
                prev,
                CpuTimes {
                    idle: 200,
                    kernel: 200,
                    user: 100
                }
            ),
            Some(0)
        );
        assert_eq!(
            cpu_usage_percent(
                prev,
                CpuTimes {
                    idle: 100,
                    kernel: 200,
                    user: 200
                }
            ),
            Some(100)
        );
        assert_eq!(cpu_usage_percent(prev, prev), None);
        assert_eq!(
            cpu_usage_percent(
                prev,
                CpuTimes {
                    idle: 50,
                    kernel: 150,
                    user: 150
                }
            ),
            None
        );
        assert_eq!(
            cpu_usage_percent(
                prev,
                CpuTimes {
                    idle: 250,
                    kernel: 100,
                    user: 100
                }
            ),
            None
        );

        assert_eq!(average_mhz(&[]), None);
        assert_eq!(average_mhz(&[0, 0]), None);
        assert_eq!(average_mhz(&[0, 1000, 2001]), Some(1501));
        assert_eq!(average_mhz(&[3200]), Some(3200));

        assert_eq!(summarize_caches(&[]), (None, None, None));
        assert_eq!(
            summarize_caches(&[(1, 64), (1, 64), (2, 512), (3, u32::MAX), (3, 1), (7, 99)]),
            (
                Some(128),
                Some(512),
                Some(u32::MAX as u64 + 1)
            )
        );

        let ram = ram_metrics(Some(1000), Some(250), Some(2));
        assert_eq!(ram.used_bytes, Some(750));
        assert_eq!(ram.usage_percent, Some(75));
        assert_eq!(ram.installed_bytes, Some(2048));

        let saturated = ram_metrics(Some(1000), Some(2000), Some(u64::MAX));
        assert_eq!(saturated.used_bytes, Some(0));
        assert_eq!(saturated.usage_percent, Some(0));
        assert_eq!(saturated.installed_bytes, Some(u64::MAX));

        let zero = ram_metrics(Some(0), Some(0), Some(0));
        assert_eq!(zero.usage_percent, None);
        assert_eq!(zero.installed_bytes, None);
        let missing = ram_metrics(None, None, None);
        assert!(missing.used_bytes.is_none());
        assert!(missing.usage_percent.is_none());
    }

    #[test]
    fn network_and_monitor_formatting_and_ordering() {
        assert_eq!(format_mac(&[]), None);
        assert_eq!(
            format_mac(&[0x14, 0x13, 0x33, 0x8C, 0x9C, 0x49]).as_deref(),
            Some("14:13:33:8C:9C:49")
        );
        assert_eq!(format_link_speed(0), None);
        assert_eq!(format_link_speed(1_200_000_000).as_deref(), Some("1.2 Gbps"));
        assert_eq!(format_link_speed(100_000_000).as_deref(), Some("100 Mbps"));
        assert_eq!(format_link_speed(1_500).as_deref(), Some("2 Kbps"));
        assert_eq!(format_link_speed(500).as_deref(), Some("500 bps"));
        assert_eq!(format_ipv4([192, 168, 1, 42]), "192.168.1.42");
        assert_eq!(adapter_kind(6), AdapterKind::Ethernet);
        assert_eq!(adapter_kind(71), AdapterKind::Wifi);
        assert_eq!(adapter_kind(131), AdapterKind::Other);

        let adapters = normalize_adapters(vec![
            RawAdapterInfo {
                friendly_name: Some("  ".into()),
                description: Some("  Descripción real  ".into()),
                if_type: 6,
                mac: vec![1, 2],
                ipv4: vec![[1, 2, 3, 4]],
                up: false,
                link_speed_bps: 0,
            },
            RawAdapterInfo {
                friendly_name: Some("Túnel".into()),
                if_type: 131,
                mac: vec![1, 2],
                ..RawAdapterInfo::default()
            },
            RawAdapterInfo {
                friendly_name: Some("Velocidad desconocida".into()),
                if_type: 6,
                mac: vec![1, 2],
                link_speed_bps: u64::MAX,
                ..RawAdapterInfo::default()
            },
        ]);
        assert_eq!(adapters.len(), 2);
        assert_eq!(adapters[0].name, "Descripción real");
        assert_eq!(adapters[0].description.as_deref(), Some("Descripción real"));
        assert_eq!(adapters[0].mac.as_deref(), Some("01:02"));
        assert_eq!(adapters[0].ipv4, vec!["1.2.3.4"]);
        assert!(adapters[0].link_speed_bps.is_none());
        assert_eq!(adapters[1].name, "Velocidad desconocida");
        assert!(adapters[1].link_speed_bps.is_none());

        let monitors = normalize_monitors(vec![
            RawMonitorInfo {
                name: Some("B".into()),
                width: 100,
                height: 100,
                refresh_hz: Some(60),
                primary: false,
            },
            RawMonitorInfo {
                name: None,
                width: 0,
                height: 100,
                refresh_hz: Some(60),
                primary: true,
            },
            RawMonitorInfo {
                name: Some("A".into()),
                width: 200,
                height: 100,
                refresh_hz: Some(144),
                primary: false,
            },
        ]);
        assert_eq!(monitors.len(), 2);
        assert_eq!(monitors[0].name.as_deref(), Some("A"));
        assert_eq!(monitors[1].name.as_deref(), Some("B"));
        assert_eq!(monitors[0].refresh_hz, Some(144));
    }

    #[test]
    fn local_datetime_is_real_and_formatted() {
        let now = local_datetime();
        assert_eq!(now.len(), 16);
        assert_eq!(now.chars().nth(2), Some('/'));
        assert_eq!(now.chars().nth(5), Some('/'));
        assert_eq!(now.chars().nth(10), Some(' '));
        assert_eq!(now.chars().nth(13), Some(':'));
    }
}
