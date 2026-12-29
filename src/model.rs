//! State and real engine state for Limpieza personalizada, Registro (HKCU),
//! Rendimiento (usuario), Controladores (solo lectura + detección WUA),
//! Software (solo lectura + detección winget), Desfragmentador (inventario
//! real de unidades locales), Recuperación (Papelera de reciclaje del usuario),
//! Speccy (información real del sistema en vivo y en solo lectura) y
//! Configuración persistente local de Pulcro.

use crate::clean_engine;
use crate::theme as t;

pub const KB: u64 = 1024;
pub const MB: u64 = 1024 * KB;
pub const GB: u64 = 1024 * MB;

#[cfg(test)]
pub fn mb(n: u64) -> u64 {
    n * MB
}

/// Formats a byte amount as B / KB / MB / GB.
pub fn fmt_bytes(bytes: u64) -> String {
    if bytes >= GB {
        format!("{:.2} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.0} KB", bytes as f64 / KB as f64)
    } else {
        format!("{bytes} B")
    }
}

/// Formats an integer with Spanish thousands separators (1.234.567).
pub fn fmt_num(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(ch);
    }
    out
}

// ---------------------------------------------------------------------------
// Navigation
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Dashboard,
    Clean,
    Registry,
    Performance,
    Drivers,
    Software,
    Defrag,
    Recovery,
    Speccy,
    Settings,
}

impl Page {
    pub fn nav_label(self) -> &'static str {
        match self {
            Page::Dashboard => "Panel de salud",
            Page::Clean => "Limpieza personalizada",
            Page::Registry => "Registro",
            Page::Performance => "Rendimiento",
            Page::Drivers => "Controladores",
            Page::Software => "Software",
            Page::Defrag => "Desfragmentador",
            Page::Recovery => "Recuperación",
            Page::Speccy => "Sistema",
            Page::Settings => "Configuración",
        }
    }

    pub fn nav_icon(self) -> &'static str {
        match self {
            Page::Dashboard => "◈",
            Page::Clean => "✦",
            Page::Registry => "▤",
            Page::Performance => "⚡",
            Page::Drivers => "⚙",
            Page::Software => "↻",
            Page::Defrag => "▦",
            Page::Recovery => "⟲",
            Page::Speccy => "▣",
            Page::Settings => "⚙",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Page::Dashboard => "Panel de salud",
            Page::Clean => "Limpieza personalizada",
            Page::Registry => "Limpiador de registro",
            Page::Performance => "Optimizador de rendimiento",
            Page::Drivers => "Controladores del sistema",
            Page::Software => "Software instalado",
            Page::Defrag => "Desfragmentador de discos",
            Page::Recovery => "Recuperación de archivos",
            Page::Speccy => "Información del sistema",
            Page::Settings => "Configuración",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Page::Dashboard => "Vista general del estado y la optimización de tu equipo",
            Page::Clean => "Elige qué archivos basura y rastros de actividad deseas eliminar",
            Page::Registry => {
                "Detecta y corrige entradas obsoletas o inválidas en el registro de Windows"
            }
            Page::Performance => {
                "Controla el arranque, las aplicaciones en segundo plano y la energía"
            }
            Page::Drivers => {
                "Inventario real de dispositivos y detección de actualizaciones (solo lectura)"
            }
            Page::Software => {
                "Inventario real de programas y detección de actualizaciones con winget (solo lectura)"
            }
            Page::Defrag => {
                "Inventario real de unidades locales en solo lectura y acceso a Optimizar unidades de Windows"
            }
            Page::Recovery => {
                "Restaura archivos eliminados desde la Papelera de reciclaje de tu usuario"
            }
            Page::Speccy => {
                "Información real del sistema en vivo y en solo lectura (SO, CPU, memoria, gráficos, red y pantallas)"
            }
            Page::Settings => "Preferencias, panel de salud y datos de la aplicación",
        }
    }
}

// ---------------------------------------------------------------------------
// Activity log
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActivityKind {
    Clean,
    Registry,
    Performance,
    Drivers,
    Software,
    Defrag,
    Recovery,
    Speccy,
}

#[derive(Clone)]
pub struct ActivityEntry {
    pub text: String,
    pub when: &'static str,
    pub kind: ActivityKind,
}

// ---------------------------------------------------------------------------
// Cleaner (Custom Clean)
// ---------------------------------------------------------------------------

#[derive(Clone, Default)]
pub struct ScanResult {
    pub scanned: bool,
    pub found_files: u32,
    pub found_bytes: u64,
    pub scan_errors: u32,
    pub last_error: Option<String>,
}

#[derive(Clone, Default)]
pub struct CleanOutcome {
    pub deleted_files: u32,
    pub freed_bytes: u64,
    pub failed_files: u32,
    pub last_error: Option<String>,
}

#[derive(Clone)]
pub struct CleanItem {
    pub id: &'static str,
    pub name: &'static str,
    pub hint: &'static str,
    pub warning: Option<&'static str>,
    #[allow(dead_code)]
    pub default_checked: bool,
    pub checked: bool,
    pub scan: ScanResult,
    pub outcome: Option<CleanOutcome>,
}

impl CleanItem {
    pub fn remaining_files(&self) -> u32 {
        if !self.scan.scanned {
            return 0;
        }
        let deleted = self
            .outcome
            .as_ref()
            .map(|o| o.deleted_files)
            .unwrap_or(0);
        self.scan.found_files.saturating_sub(deleted)
    }

    pub fn remaining_bytes(&self) -> u64 {
        if !self.scan.scanned {
            return 0;
        }
        let freed = self.outcome.as_ref().map(|o| o.freed_bytes).unwrap_or(0);
        self.scan.found_bytes.saturating_sub(freed)
    }

    pub fn is_pending(&self) -> bool {
        self.remaining_files() > 0 || self.remaining_bytes() > 0
    }

    pub fn is_cleaned(&self) -> bool {
        self.outcome
            .as_ref()
            .map(|o| o.failed_files == 0 && !self.is_pending())
            .unwrap_or(false)
    }
}

#[derive(Clone)]
pub struct CleanCategory {
    pub name: &'static str,
    pub icon: &'static str,
    pub description: &'static str,
    pub items: Vec<CleanItem>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CleanPhase {
    Idle,
    Analyzing,
    Ready,
    Cleaning,
    Done,
}

#[derive(Clone)]
pub struct CleanState {
    pub categories: Vec<CleanCategory>,
    pub selected: usize,
    pub phase: CleanPhase,
    pub progress: u8,
    /// Modal de confirmación de limpieza abierto.
    pub confirm_open: bool,
    /// Identificador de la tarea de análisis/limpieza actual; invalida workers antiguos.
    pub task_seq: u64,
    pub last_freed: u64,
    pub last_files: u32,
    pub last_items: usize,
}

impl CleanState {
    /// (selected items with pending results, pending files, pending bytes).
    pub fn selected(&self) -> (usize, u32, u64) {
        let mut items = 0;
        let mut files = 0;
        let mut bytes = 0;
        for cat in &self.categories {
            for it in &cat.items {
                if it.checked && it.is_pending() {
                    items += 1;
                    files += it.remaining_files();
                    bytes += it.remaining_bytes();
                }
            }
        }
        (items, files, bytes)
    }

    pub fn checked_count(&self) -> usize {
        self.categories
            .iter()
            .flat_map(|c| c.items.iter())
            .filter(|i| i.checked)
            .count()
    }

    pub fn checked_rule_ids(&self) -> Vec<String> {
        self.categories
            .iter()
            .flat_map(|c| c.items.iter())
            .filter(|i| i.checked)
            .map(|i| i.id.to_string())
            .collect()
    }

    pub fn selected_rule_ids(&self) -> Vec<String> {
        self.categories
            .iter()
            .flat_map(|c| c.items.iter())
            .filter(|i| i.checked && i.is_pending())
            .map(|i| i.id.to_string())
            .collect()
    }

    pub fn has_scanned(&self) -> bool {
        self.categories
            .iter()
            .flat_map(|c| c.items.iter())
            .any(|i| i.scan.scanned)
    }

    pub fn category_remaining(&self, ci: usize) -> u64 {
        self.categories
            .get(ci)
            .map(|c| c.items.iter().map(|i| i.remaining_bytes()).sum())
            .unwrap_or(0)
    }

    pub fn category_remaining_items(&self, ci: usize) -> usize {
        self.categories
            .get(ci)
            .map(|c| c.items.iter().filter(|i| i.is_pending()).count())
            .unwrap_or(0)
    }

    pub fn category_checked_bytes(&self, ci: usize) -> u64 {
        self.categories
            .get(ci)
            .map(|c| {
                c.items
                    .iter()
                    .filter(|i| i.checked)
                    .map(|i| i.remaining_bytes())
                    .sum()
            })
            .unwrap_or(0)
    }

    pub fn category_all_checked(&self, ci: usize) -> bool {
        self.categories
            .get(ci)
            .map(|c| !c.items.is_empty() && c.items.iter().all(|i| i.checked))
            .unwrap_or(false)
    }

    pub fn total_failed_files(&self) -> u32 {
        self.categories
            .iter()
            .flat_map(|c| c.items.iter())
            .filter_map(|i| i.outcome.as_ref())
            .map(|o| o.failed_files)
            .sum()
    }

    pub fn remaining_bytes(&self) -> u64 {
        self.categories
            .iter()
            .flat_map(|c| c.items.iter())
            .map(|i| i.remaining_bytes())
            .sum()
    }

    pub fn remaining_items(&self) -> usize {
        self.categories
            .iter()
            .flat_map(|c| c.items.iter())
            .filter(|i| i.is_pending())
            .count()
    }
}

fn clean_categories() -> Vec<CleanCategory> {
    const META: [(&str, &str, &str); 6] = [
        (
            "Explorador de Windows",
            "▣",
            "Rastros reales del Explorador: documentos recientes, miniaturas, Papelera y Portapapeles.",
        ),
        (
            "Sistema",
            "▤",
            "Archivos temporales y volcados de errores del usuario.",
        ),
        (
            "Navegadores",
            "◎",
            "Cachés y cookies reales de los navegadores instalados. Ciérralos para liberar archivos bloqueados.",
        ),
        (
            "Aplicaciones",
            "✦",
            "Cachés reales de aplicaciones de escritorio. Ciérralas para liberar archivos bloqueados.",
        ),
        (
            "Red e Internet",
            "◈",
            "Caché de resolución de nombres de Windows.",
        ),
        (
            "Avanzado",
            "⚙",
            "Historial de Jump Lists de aplicaciones.",
        ),
    ];

    META.iter()
        .map(|&(name, icon, description)| CleanCategory {
            name,
            icon,
            description,
            items: clean_engine::all_rules()
                .iter()
                .filter(|r| r.category == name)
                .map(|r| CleanItem {
                    id: r.id,
                    name: r.name,
                    hint: r.hint,
                    warning: r.warning,
                    default_checked: r.default_checked,
                    checked: r.default_checked,
                    scan: ScanResult::default(),
                    outcome: None,
                })
                .collect(),
        })
        .collect()
}
// ---------------------------------------------------------------------------
// Registry
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegistryTarget {
    Key,
    Value { name: String },
}

#[derive(Clone, Default, Debug)]
pub struct RegistryOutcome {
    pub fixed: bool,
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct RegistryIssue {
    pub id: String,
    pub category: &'static str,
    pub key_path: String,
    pub target: RegistryTarget,
    pub problem: String,
    pub warning: Option<&'static str>,
    pub checked: bool,
    pub outcome: Option<RegistryOutcome>,
}

impl RegistryIssue {
    pub fn is_fixed(&self) -> bool {
        self.outcome.as_ref().map(|o| o.fixed).unwrap_or(false)
    }

    pub fn error(&self) -> Option<&str> {
        self.outcome.as_ref().and_then(|o| o.error.as_deref())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RegistryPhase {
    Idle,
    Scanning,
    Ready,
    Fixing,
    Done,
}

#[derive(Clone)]
pub struct RegistryState {
    pub phase: RegistryPhase,
    pub progress: u8,
    pub issues: Vec<RegistryIssue>,
    pub confirm_open: bool,
    pub task_seq: u64,
    pub last_fixed: usize,
    pub total_found: usize,
    pub backup_path: Option<String>,
    pub last_error: Option<String>,
}

impl RegistryState {
    pub fn selected_count(&self) -> usize {
        self.issues
            .iter()
            .filter(|i| i.checked && !i.is_fixed())
            .count()
    }

    pub fn all_checked(&self) -> bool {
        let mut any = false;
        for issue in &self.issues {
            if issue.is_fixed() {
                continue;
            }
            any = true;
            if !issue.checked {
                return false;
            }
        }
        any
    }

    pub fn pending_count(&self) -> usize {
        self.issues.iter().filter(|i| !i.is_fixed()).count()
    }
}
// ---------------------------------------------------------------------------
// Performance (real startup, UWP background apps and power schemes)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StartupScope {
    User,
    /// Solo lectura en fase 1 (HKLM / Startup común).
    Machine,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StartupSource {
    RegistryRun,
    StartupFolder,
}

#[derive(Clone)]
pub struct StartupItem {
    pub id: String,
    pub name: String,
    pub command: String,
    pub scope: StartupScope,
    pub source: StartupSource,
    pub enabled: bool,
    /// true solo para entradas de usuario (HKCU Run / Startup folder usuario).
    pub editable: bool,
    pub warning: Option<String>,
}

#[derive(Clone)]
pub struct BackgroundApp {
    pub package_family: String,
    pub display_name: String,
    /// true = permitido en segundo plano; false = bloqueado.
    pub allowed: bool,
}

#[derive(Clone, Debug)]
pub struct PowerScheme {
    pub guid: String,
    pub name: String,
    pub active: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PerfTab {
    Startup,
    Background,
    Power,
}

#[derive(Clone)]
pub struct PerfState {
    pub startup: Vec<StartupItem>,
    pub background: Vec<BackgroundApp>,
    pub background_global_allowed: bool,
    pub modern_standby: Option<bool>,
    pub power_schemes: Vec<PowerScheme>,
    pub tab: PerfTab,
    pub loaded: bool,
    pub loading: bool,
    pub task_seq: u64,
    pub last_error: Option<String>,
}

impl PerfState {
    pub fn enabled_startup(&self) -> usize {
        self.startup.iter().filter(|s| s.enabled).count()
    }

    pub fn allowed_background(&self) -> usize {
        self.background.iter().filter(|b| b.allowed).count()
    }

    pub fn active_power(&self) -> Option<&PowerScheme> {
        self.power_schemes.iter().find(|p| p.active)
    }
}
// ---------------------------------------------------------------------------
// Controladores (real, read-only inventory + Windows Update detection)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DriversPhase {
    Idle,
    Loading,
    Ready,
    SearchingUpdates,
}

#[derive(Clone, Debug)]
pub struct DriverDevice {
    /// Real device instance ID (stable across rescans).
    pub id: String,
    pub name: String,
    pub manufacturer: Option<String>,
    /// Spanish category derived from the real Windows class.
    pub category: &'static str,
    pub class_name: String,
    pub version: Option<String>,
    /// Real driver date formatted as `dd mmm aaaa`; `None` if unavailable.
    pub date: Option<String>,
    pub driver_provider: Option<String>,
    pub inf: Option<String>,
    /// Real problem code; `None` when 0 or absent.
    pub problem_code: Option<u32>,
    pub hardware_ids: Vec<String>,
    pub update_available: bool,
}

#[derive(Clone, Debug)]
pub struct DriverUpdate {
    pub id: String,
    pub title: String,
    pub provider: Option<String>,
    pub driver_class: Option<String>,
    pub hardware_id: Option<String>,
    pub model: Option<String>,
    /// Real maximum download size in bytes; `None` if WUA does not report it.
    pub size_bytes: Option<u64>,
    pub date: Option<String>,
    /// Instance ID of the correlated device; `None` when there is no match.
    pub matched_device: Option<String>,
}

#[derive(Clone)]
pub struct DriversState {
    pub phase: DriversPhase,
    pub devices: Vec<DriverDevice>,
    pub updates: Vec<DriverUpdate>,
    pub loaded: bool,
    pub scanned_at: Option<String>,
    pub checked_at: Option<String>,
    pub last_error: Option<String>,
    pub update_error: Option<String>,
    pub report_path: Option<String>,
    pub task_seq: u64,
}

impl DriversState {
    pub fn problem_count(&self) -> usize {
        self.devices
            .iter()
            .filter(|d| d.problem_code.is_some())
            .count()
    }

    pub fn update_count(&self) -> usize {
        self.updates.len()
    }

    pub fn issue_count(&self) -> usize {
        self.problem_count() + self.update_count()
    }
}

// ---------------------------------------------------------------------------
// Software (real, read-only inventory + winget query-only detection)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SoftwarePhase {
    Idle,
    Loading,
    Ready,
    SearchingUpdates,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SoftwareScope {
    User,
    Machine,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SoftwareSource {
    Registry64,
    Registry32,
    User,
}

#[derive(Clone, Debug)]
pub struct InstalledApp {
    /// Stable ID: source + Uninstall subkey name.
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub publisher: Option<String>,
    /// Real install date formatted as `dd mmm aaaa`; `None` if absent/invalid.
    pub install_date: Option<String>,
    /// Real estimated size converted from KB to bytes; `None` if 0/absent.
    pub size_bytes: Option<u64>,
    pub install_location: Option<String>,
    pub scope: SoftwareScope,
    pub source: SoftwareSource,
    pub update_available: bool,
}

#[derive(Clone, Debug)]
pub struct SoftwareUpdate {
    /// winget package ID.
    pub id: String,
    pub name: String,
    pub installed_version: Option<String>,
    pub available_version: Option<String>,
    /// Real source returned by winget (winget, msstore, ...).
    pub source: Option<String>,
    /// Correlated inventory app ID; `None` when there is no match.
    pub matched_app: Option<String>,
}

#[derive(Clone)]
pub struct SoftwareState {
    pub phase: SoftwarePhase,
    pub apps: Vec<InstalledApp>,
    pub updates: Vec<SoftwareUpdate>,
    pub loaded: bool,
    pub scanned_at: Option<String>,
    pub checked_at: Option<String>,
    pub last_error: Option<String>,
    pub update_error: Option<String>,
    pub report_path: Option<String>,
    pub task_seq: u64,
}

impl SoftwareState {
    pub fn update_count(&self) -> usize {
        self.updates.len()
    }

    pub fn issue_count(&self) -> usize {
        self.update_count()
    }
}

// ---------------------------------------------------------------------------
// Desfragmentador (inventario real de unidades locales, solo lectura)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StoragePhase {
    Idle,
    Loading,
    Ready,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VolumeKind {
    Ssd,
    Hdd,
    Removable,
    Optical,
    Unknown,
}

#[derive(Clone, Debug)]
pub struct Volume {
    /// Letra estable, p. ej. "C:".
    pub id: String,
    /// Raíz real, p. ej. "C:\\".
    pub root: String,
    pub letter: String,
    pub label: Option<String>,
    pub fs: Option<String>,
    pub kind: VolumeKind,
    /// Bus legible (NVMe, SATA, USB, ...); None si Windows no lo informa.
    pub bus: Option<String>,
    /// Compatibilidad TRIM real; None si no se puede consultar.
    pub trim_enabled: Option<bool>,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub used_bytes: u64,
}

impl Volume {
    pub fn used_ratio(&self) -> f32 {
        if self.total_bytes == 0 {
            0.0
        } else {
            (self.used_bytes as f64 / self.total_bytes as f64).min(1.0) as f32
        }
    }

    pub fn kind_label(&self) -> &'static str {
        match self.kind {
            VolumeKind::Ssd => "SSD",
            VolumeKind::Hdd => "HDD",
            VolumeKind::Removable => "Unidad extraíble",
            VolumeKind::Optical => "Unidad óptica",
            VolumeKind::Unknown => "Tipo desconocido",
        }
    }
}

#[derive(Clone)]
pub struct DefragState {
    pub phase: StoragePhase,
    pub volumes: Vec<Volume>,
    pub selected: usize,
    pub loaded: bool,
    pub scanned_at: Option<String>,
    pub last_error: Option<String>,
    pub report_path: Option<String>,
    pub task_seq: u64,
}

// ---------------------------------------------------------------------------
// Recovery (Recuva-like)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileKind {
    Image,
    Document,
    Video,
    Audio,
    Archive,
    Other,
}

impl FileKind {
    pub fn color(self) -> u32 {
        match self {
            FileKind::Image => t::VIOLET,
            FileKind::Document => t::BLUE,
            FileKind::Video => t::PINK,
            FileKind::Audio => t::TEAL,
            FileKind::Archive => t::AMBER,
            FileKind::Other => t::TEXT_MUTED,
        }
    }

    pub fn soft_color(self) -> u32 {
        match self {
            FileKind::Image => t::VIOLET_SOFT,
            FileKind::Document => t::BLUE_SOFT,
            FileKind::Video => t::PINK_SOFT,
            FileKind::Audio => t::TEAL_SOFT,
            FileKind::Archive => t::AMBER_SOFT,
            FileKind::Other => 0xEEF1F4,
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            FileKind::Image => "▣",
            FileKind::Document => "≡",
            FileKind::Video => "▶",
            FileKind::Audio => "♪",
            FileKind::Archive => "▤",
            FileKind::Other => "◆",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RecoveryFolder {
    Desktop,
    Documents,
    Downloads,
    Pictures,
    Music,
    Videos,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RecoveryLocation {
    All,
    Folder(RecoveryFolder),
}

impl RecoveryLocation {
    pub const ALL: [RecoveryLocation; 7] = [
        RecoveryLocation::All,
        RecoveryLocation::Folder(RecoveryFolder::Desktop),
        RecoveryLocation::Folder(RecoveryFolder::Documents),
        RecoveryLocation::Folder(RecoveryFolder::Downloads),
        RecoveryLocation::Folder(RecoveryFolder::Pictures),
        RecoveryLocation::Folder(RecoveryFolder::Music),
        RecoveryLocation::Folder(RecoveryFolder::Videos),
    ];

    pub fn label(self) -> &'static str {
        match self {
            RecoveryLocation::All => "Papelera de reciclaje",
            RecoveryLocation::Folder(RecoveryFolder::Desktop) => "Escritorio",
            RecoveryLocation::Folder(RecoveryFolder::Documents) => "Documentos",
            RecoveryLocation::Folder(RecoveryFolder::Downloads) => "Descargas",
            RecoveryLocation::Folder(RecoveryFolder::Pictures) => "Imágenes",
            RecoveryLocation::Folder(RecoveryFolder::Music) => "Música",
            RecoveryLocation::Folder(RecoveryFolder::Videos) => "Vídeos",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            RecoveryLocation::All => "⟲",
            RecoveryLocation::Folder(RecoveryFolder::Desktop) => "▣",
            RecoveryLocation::Folder(RecoveryFolder::Documents) => "≡",
            RecoveryLocation::Folder(RecoveryFolder::Downloads) => "▤",
            RecoveryLocation::Folder(RecoveryFolder::Pictures) => "▣",
            RecoveryLocation::Folder(RecoveryFolder::Music) => "♪",
            RecoveryLocation::Folder(RecoveryFolder::Videos) => "▶",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RecoveryDestination {
    Original,
    RecoveredFolder,
}

impl RecoveryDestination {
    pub fn label(self) -> &'static str {
        match self {
            RecoveryDestination::Original => "Ubicación original",
            RecoveryDestination::RecoveredFolder => "Carpeta de recuperación",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            RecoveryDestination::Original => {
                "Restaura en la carpeta de origen; si el nombre ya existe se guarda como «nombre (recuperado).ext»."
            }
            RecoveryDestination::RecoveredFolder => {
                "Guarda los archivos restaurados en %USERPROFILE%\\Recuperados."
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RecoveryPhase {
    Idle,
    Scanning,
    Results,
    Restoring,
    Done,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum RecoveryItemStatus {
    Pending,
    Restored { destination: String },
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct RecoveryItem {
    /// ID estable: "<recycle_dir>|<nombre $I>".
    pub id: String,
    pub name: String,
    pub kind: FileKind,
    pub original_path: String,
    pub size: u64,
    /// Fecha local real "dd/mm/aaaa hh:mm" o None si el FILETIME no es válido.
    pub deleted_at: Option<String>,
    /// Carpeta conocida real que contiene la ruta original, si se resolvió.
    pub folder: Option<RecoveryFolder>,
    /// true solo si el archivo de datos $R real está presente y es válido.
    pub available: bool,
    pub checked: bool,
    pub status: RecoveryItemStatus,
}

#[derive(Clone, Debug)]
pub struct RecoveryState {
    pub phase: RecoveryPhase,
    pub location: RecoveryLocation,
    pub filter: Option<FileKind>,
    pub destination: RecoveryDestination,
    pub items: Vec<RecoveryItem>,
    pub loaded: bool,
    pub scanned_at: Option<String>,
    pub scan_warning: Option<String>,
    pub last_error: Option<String>,
    /// Progreso real de restauración: (elementos procesados, total).
    pub restore_progress: (usize, usize),
    pub last_restored: usize,
    pub last_failed: usize,
    pub last_bytes: u64,
    pub task_seq: u64,
}

impl RecoveryState {
    pub fn matches_location(item: &RecoveryItem, location: RecoveryLocation) -> bool {
        match location {
            RecoveryLocation::All => true,
            RecoveryLocation::Folder(folder) => item.folder == Some(folder),
        }
    }

    pub fn matches_filter(item: &RecoveryItem, filter: Option<FileKind>) -> bool {
        match filter {
            None => true,
            Some(kind) => item.kind == kind,
        }
    }

    pub fn is_visible(&self, item: &RecoveryItem) -> bool {
        Self::matches_location(item, self.location)
            && Self::matches_filter(item, self.filter)
    }

    pub fn is_selectable(item: &RecoveryItem) -> bool {
        item.available && item.status == RecoveryItemStatus::Pending
    }

    /// (count, bytes) of visible, checked and selectable items.
    pub fn selected_totals(&self) -> (usize, u64) {
        let mut count = 0;
        let mut bytes = 0;
        for item in &self.items {
            if self.is_visible(item) && item.checked && Self::is_selectable(item) {
                count += 1;
                bytes += item.size;
            }
        }
        (count, bytes)
    }

    pub fn visible_pending_count(&self) -> usize {
        self.items
            .iter()
            .filter(|item| self.is_visible(item) && item.available && item.status == RecoveryItemStatus::Pending)
            .count()
    }

    pub fn visible_pending_bytes(&self) -> u64 {
        self.items
            .iter()
            .filter(|item| self.is_visible(item) && item.available && item.status == RecoveryItemStatus::Pending)
            .map(|item| item.size)
            .sum()
    }

    pub fn visible_unavailable_count(&self) -> usize {
        self.items
            .iter()
            .filter(|item| {
                self.is_visible(item) && !item.available && item.status == RecoveryItemStatus::Pending
            })
            .count()
    }

    pub fn is_busy(&self) -> bool {
        matches!(self.phase, RecoveryPhase::Scanning | RecoveryPhase::Restoring)
    }
}

// ---------------------------------------------------------------------------
// Speccy (información real del sistema en vivo)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SpeccyPhase {
    Idle,
    Loading,
    Ready,
}

#[derive(Clone, Debug)]
pub struct OsInfo {
    pub hostname: Option<String>,
    pub user: Option<String>,
    /// Nombre visible, p. ej. "Windows 11 Pro".
    pub name: Option<String>,
    /// Versión real, p. ej. "26H2".
    pub version: Option<String>,
    /// "CurrentBuild.UBR", p. ej. "26300.10251".
    pub build: Option<String>,
    /// "x64", "ARM64", "x86", "ARM".
    pub architecture: Option<String>,
    /// Fecha local "dd/mm/aaaa".
    pub installed_at: Option<String>,
    /// Texto español legible, p. ej. "3 días, 14 h 5 min".
    pub uptime: Option<String>,
}

#[derive(Clone, Debug)]
pub struct CpuInfo {
    pub name: Option<String>,
    pub vendor: Option<String>,
    pub physical_cores: Option<u32>,
    pub logical_cores: Option<u32>,
    pub current_mhz: Option<u32>,
    pub max_mhz: Option<u32>,
    pub cache_l1_bytes: Option<u64>,
    pub cache_l2_bytes: Option<u64>,
    pub cache_l3_bytes: Option<u64>,
    pub usage_percent: Option<u8>,
}

#[derive(Clone, Debug)]
pub struct RamInfo {
    pub total_bytes: Option<u64>,
    pub used_bytes: Option<u64>,
    pub available_bytes: Option<u64>,
    pub installed_bytes: Option<u64>,
    pub usage_percent: Option<u8>,
}

#[derive(Clone, Debug, Default)]
pub struct FirmwareInfo {
    pub system_manufacturer: Option<String>,
    pub system_model: Option<String>,
    pub board_manufacturer: Option<String>,
    pub board_product: Option<String>,
    pub bios_vendor: Option<String>,
    pub bios_version: Option<String>,
    pub bios_date: Option<String>,
}

#[derive(Clone, Debug)]
pub struct GpuInfo {
    pub name: String,
    pub provider: Option<String>,
    pub driver_version: Option<String>,
    pub driver_date: Option<String>,
    pub memory_bytes: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AdapterKind {
    Ethernet,
    Wifi,
    Other,
}

impl AdapterKind {
    pub fn label(self) -> &'static str {
        match self {
            AdapterKind::Ethernet => "Ethernet",
            AdapterKind::Wifi => "Wi-Fi",
            AdapterKind::Other => "Otro",
        }
    }
}

#[derive(Clone, Debug)]
pub struct NetworkAdapterInfo {
    pub name: String,
    pub description: Option<String>,
    pub kind: AdapterKind,
    pub mac: Option<String>,
    pub ipv4: Vec<String>,
    pub up: bool,
    pub link_speed_bps: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct MonitorInfo {
    pub name: Option<String>,
    pub width: u32,
    pub height: u32,
    pub refresh_hz: Option<u32>,
    pub primary: bool,
}

#[derive(Clone, Debug)]
pub struct SystemInfo {
    pub os: OsInfo,
    pub cpu: CpuInfo,
    pub ram: RamInfo,
    pub firmware: FirmwareInfo,
    pub gpus: Vec<GpuInfo>,
    pub adapters: Vec<NetworkAdapterInfo>,
    pub monitors: Vec<MonitorInfo>,
    pub volumes: Vec<Volume>,
    pub storage_error: Option<String>,
}

impl SystemInfo {
    /// (usado, total) de volúmenes fijos (Ssd/Hdd/Unknown); None si total == 0.
    pub fn fixed_storage_usage(&self) -> Option<(u64, u64)> {
        let mut used = 0u64;
        let mut total = 0u64;
        for volume in &self.volumes {
            if matches!(
                volume.kind,
                VolumeKind::Ssd | VolumeKind::Hdd | VolumeKind::Unknown
            ) {
                used = used.saturating_add(volume.used_bytes);
                total = total.saturating_add(volume.total_bytes);
            }
        }
        (total > 0).then_some((used, total))
    }
}

#[derive(Clone, Debug)]
pub struct SpeccyState {
    pub phase: SpeccyPhase,
    pub info: Option<SystemInfo>,
    /// Última actualización real "dd/mm/aaaa hh:mm".
    pub refreshed_at: Option<String>,
    pub last_error: Option<String>,
    pub task_seq: u64,
}

impl SpeccyState {
    pub fn is_busy(&self) -> bool {
        self.phase == SpeccyPhase::Loading
    }
}

// ---------------------------------------------------------------------------
// Settings (persistent local preferences)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsState {
    pub registry_backup: bool,
    pub auto_analyze_on_start: bool,
    pub show_splash: bool,
    pub dashboard_show_advice: bool,
    pub dashboard_show_activity: bool,
}

impl Default for SettingsState {
    fn default() -> Self {
        Self {
            registry_backup: true,
            auto_analyze_on_start: false,
            show_splash: true,
            dashboard_show_advice: true,
            dashboard_show_activity: true,
        }
    }
}

impl SettingsState {
    pub fn from_values(values: &crate::settings_engine::SettingsValues) -> Self {
        Self {
            registry_backup: values.registry_backup,
            auto_analyze_on_start: values.auto_analyze_on_start,
            show_splash: values.show_splash,
            dashboard_show_advice: values.dashboard_show_advice,
            dashboard_show_activity: values.dashboard_show_activity,
        }
    }

    pub fn to_values(&self) -> crate::settings_engine::SettingsValues {
        crate::settings_engine::SettingsValues {
            registry_backup: self.registry_backup,
            auto_analyze_on_start: self.auto_analyze_on_start,
            show_splash: self.show_splash,
            dashboard_show_advice: self.dashboard_show_advice,
            dashboard_show_activity: self.dashboard_show_activity,
        }
    }
}

// ---------------------------------------------------------------------------
// Aggregate application data
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct AppData {
    pub clean: CleanState,
    pub registry: RegistryState,
    pub perf: PerfState,
    pub drivers: DriversState,
    pub software: SoftwareState,
    pub defrag: DefragState,
    pub recovery: RecoveryState,
    pub speccy: SpeccyState,
    pub settings: SettingsState,
    pub activity: Vec<ActivityEntry>,
}

impl AppData {
    pub fn initial() -> Self {
        Self {
            clean: CleanState {
                categories: clean_categories(),
                selected: 0,
                phase: CleanPhase::Idle,
                progress: 0,
                confirm_open: false,
                task_seq: 0,
                last_freed: 0,
                last_files: 0,
                last_items: 0,
            },
            registry: RegistryState {
                phase: RegistryPhase::Idle,
                issues: Vec::new(),
                progress: 0,
                confirm_open: false,
                task_seq: 0,
                last_fixed: 0,
                total_found: 0,
                backup_path: None,
                last_error: None,
            },
            perf: PerfState {
                startup: Vec::new(),
                background: Vec::new(),
                background_global_allowed: true,
                modern_standby: None,
                power_schemes: Vec::new(),
                tab: PerfTab::Startup,
                loaded: false,
                loading: false,
                task_seq: 0,
                last_error: None,
            },
            drivers: DriversState {
                phase: DriversPhase::Idle,
                devices: Vec::new(),
                updates: Vec::new(),
                loaded: false,
                scanned_at: None,
                checked_at: None,
                last_error: None,
                update_error: None,
                report_path: None,
                task_seq: 0,
            },
            software: SoftwareState {
                phase: SoftwarePhase::Idle,
                apps: Vec::new(),
                updates: Vec::new(),
                loaded: false,
                scanned_at: None,
                checked_at: None,
                last_error: None,
                update_error: None,
                report_path: None,
                task_seq: 0,
            },
            defrag: DefragState {
                phase: StoragePhase::Idle,
                volumes: Vec::new(),
                selected: 0,
                loaded: false,
                scanned_at: None,
                last_error: None,
                report_path: None,
                task_seq: 0,
            },
            recovery: RecoveryState {
                phase: RecoveryPhase::Idle,
                location: RecoveryLocation::All,
                filter: None,
                destination: RecoveryDestination::Original,
                items: Vec::new(),
                loaded: false,
                scanned_at: None,
                scan_warning: None,
                last_error: None,
                restore_progress: (0, 0),
                last_restored: 0,
                last_failed: 0,
                last_bytes: 0,
                task_seq: 0,
            },
            speccy: SpeccyState {
                phase: SpeccyPhase::Idle,
                info: None,
                refreshed_at: None,
                last_error: None,
                task_seq: 0,
            },
            settings: SettingsState::default(),
            activity: Vec::new(),
        }
    }

    pub fn push_activity(&mut self, kind: ActivityKind, text: impl Into<String>) {
        self.activity.insert(
            0,
            ActivityEntry {
                text: text.into(),
                when: "Hace un momento",
                kind,
            },
        );
        self.activity.truncate(6);
    }

    // ---- dashboard helpers -------------------------------------------------

    pub fn registry_remaining(&self) -> usize {
        self.registry.pending_count()
    }

    pub fn junk_bytes(&self) -> u64 {
        self.clean.remaining_bytes()
    }

    /// Health score from 0 to 100 derived from everything still pending.
    pub fn health_score(&self) -> u8 {
        let mut score = 100.0_f32;
        score -= ((self.junk_bytes() as f32 / GB as f32) * 4.0).min(8.5);
        score -= (self.registry_remaining() as f32 * 0.08).min(6.5);
        score -= (self.drivers.problem_count() as f32 * 0.8
            + self.drivers.update_count() as f32 * 0.4)
            .min(4.0);
        score -= (self.software.update_count() as f32 * 0.6).min(3.6);
        score.clamp(10.0, 100.0).round() as u8
    }

    pub fn health_label(score: u8) -> &'static str {
        if score >= 85 {
            "Excelente"
        } else if score >= 60 {
            "Bueno"
        } else if score >= 40 {
            "Regular"
        } else {
            "Crítico"
        }
    }

    pub fn health_color(score: u8) -> u32 {
        if score >= 85 {
            t::GREEN
        } else if score >= 60 {
            t::AMBER
        } else {
            t::RED
        }
    }

    /// Pending recommendations shown on the dashboard (text, page to open).
    pub fn pending_advice(&self) -> Vec<(String, Page)> {
        let mut out = Vec::new();
        if self.junk_bytes() > 0 {
            out.push((
                format!(
                    "{} de archivos basura por eliminar",
                    fmt_bytes(self.junk_bytes())
                ),
                Page::Clean,
            ));
        }
        if self.registry_remaining() > 0 {
            out.push((
                format!(
                    "{} problemas en el registro",
                    fmt_num(self.registry_remaining())
                ),
                Page::Registry,
            ));
        }
        let driver_problems = self.drivers.problem_count();
        if driver_problems > 0 {
            out.push((
                format!("{driver_problems} dispositivos con problemas"),
                Page::Drivers,
            ));
        }
        let driver_updates = self.drivers.update_count();
        if driver_updates > 0 {
            out.push((
                format!(
                    "{driver_updates} actualizaciones de controladores en Windows Update"
                ),
                Page::Drivers,
            ));
        }
        let software_updates = self.software.update_count();
        if software_updates > 0 {
            out.push((
                format!("{software_updates} actualizaciones de software detectadas por winget"),
                Page::Software,
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_mock_data_is_consistent() {
        let data = AppData::initial();
        assert_eq!(data.registry.issues.len(), 0);
        assert_eq!(data.registry.phase, RegistryPhase::Idle);
        assert!(data.drivers.devices.is_empty());
        assert!(data.drivers.updates.is_empty());
        assert_eq!(data.drivers.phase, DriversPhase::Idle);
        assert!(!data.drivers.loaded);
        assert_eq!(data.drivers.problem_count(), 0);
        assert_eq!(data.drivers.update_count(), 0);
        assert_eq!(data.drivers.issue_count(), 0);
        assert!(data.activity.is_empty());
        assert!(data.software.apps.is_empty());
        assert!(data.software.updates.is_empty());
        assert_eq!(data.software.phase, SoftwarePhase::Idle);
        assert!(!data.software.loaded);
        assert_eq!(data.software.update_count(), 0);
        assert_eq!(data.software.issue_count(), 0);
        assert_eq!(data.recovery.phase, RecoveryPhase::Idle);
        assert_eq!(data.recovery.location, RecoveryLocation::All);
        assert_eq!(data.recovery.destination, RecoveryDestination::Original);
        assert!(data.recovery.items.is_empty());
        assert!(!data.recovery.loaded);
        assert!(data.recovery.scanned_at.is_none());
        assert!(data.recovery.scan_warning.is_none());
        assert!(data.recovery.last_error.is_none());
        assert_eq!(data.recovery.restore_progress, (0, 0));
        assert_eq!(data.recovery.last_restored, 0);
        assert_eq!(data.recovery.last_failed, 0);
        assert_eq!(data.recovery.last_bytes, 0);
        assert_eq!(data.recovery.task_seq, 0);
        assert_eq!(data.speccy.phase, SpeccyPhase::Idle);
        assert!(data.speccy.info.is_none());
        assert!(data.speccy.refreshed_at.is_none());
        assert!(data.speccy.last_error.is_none());
        assert_eq!(data.speccy.task_seq, 0);
        assert!(!data.speccy.is_busy());
        assert_eq!(data.clean.categories.len(), 6);
        let clean_items: usize = data.clean.categories.iter().map(|c| c.items.len()).sum();
        assert_eq!(clean_items, 20);
        assert_eq!(data.clean.remaining_items(), 0);
        assert_eq!(data.clean.remaining_bytes(), 0);
        assert_eq!(data.clean.checked_count(), 17);
        assert_eq!(data.clean.phase, CleanPhase::Idle);
        assert!(!data.clean.has_scanned());
        assert!(data.perf.startup.is_empty());
        assert!(data.perf.background.is_empty());
        assert!(!data.perf.loaded);
        assert!(!data.perf.loading);
        assert!(data.perf.background_global_allowed);
        assert!(data.perf.modern_standby.is_none());
        assert!(data.perf.power_schemes.is_empty());
        assert!(data.defrag.volumes.is_empty());
        assert_eq!(data.defrag.phase, StoragePhase::Idle);
        assert!(!data.defrag.loaded);
        assert_eq!(data.defrag.selected, 0);
        assert!(data.defrag.scanned_at.is_none());
        assert!(data.defrag.last_error.is_none());
        assert!(data.defrag.report_path.is_none());
        assert_eq!(data.defrag.task_seq, 0);

        let score = data.health_score();
        assert_eq!(score, 100, "unexpected initial score: {score}");
        assert!(data.pending_advice().is_empty());
    }

    #[test]
    fn recovery_state_filters_and_selection_use_real_items() {
        fn item(
            name: &str,
            kind: FileKind,
            folder: Option<RecoveryFolder>,
            available: bool,
            checked: bool,
            status: RecoveryItemStatus,
            size: u64,
        ) -> RecoveryItem {
            RecoveryItem {
                id: name.to_string(),
                name: name.to_string(),
                kind,
                original_path: format!("C:\\Users\\Ana\\{name}"),
                size,
                deleted_at: Some("26/12/2026 12:00".to_string()),
                folder,
                available,
                checked,
                status,
            }
        }

        let mut state = RecoveryState {
            phase: RecoveryPhase::Results,
            location: RecoveryLocation::All,
            filter: None,
            destination: RecoveryDestination::Original,
            items: vec![
                item(
                    "foto.jpg",
                    FileKind::Image,
                    Some(RecoveryFolder::Desktop),
                    true,
                    true,
                    RecoveryItemStatus::Pending,
                    100,
                ),
                item(
                    "sin_datos.pdf",
                    FileKind::Document,
                    Some(RecoveryFolder::Documents),
                    false,
                    false,
                    RecoveryItemStatus::Pending,
                    200,
                ),
                item(
                    "restaurado.png",
                    FileKind::Image,
                    Some(RecoveryFolder::Desktop),
                    false,
                    false,
                    RecoveryItemStatus::Restored {
                        destination: "C:\\Users\\Ana\\restaurado.png".into(),
                    },
                    300,
                ),
                item(
                    "error.txt",
                    FileKind::Document,
                    Some(RecoveryFolder::Documents),
                    true,
                    false,
                    RecoveryItemStatus::Failed("sin permisos".into()),
                    400,
                ),
                item(
                    "video.mp4",
                    FileKind::Video,
                    Some(RecoveryFolder::Downloads),
                    true,
                    false,
                    RecoveryItemStatus::Pending,
                    500,
                ),
            ],
            loaded: true,
            scanned_at: Some("26/12/2026 12:00".into()),
            scan_warning: None,
            last_error: None,
            restore_progress: (0, 0),
            last_restored: 0,
            last_failed: 0,
            last_bytes: 0,
            task_seq: 1,
        };

        assert_eq!(state.selected_totals(), (1, 100));
        assert_eq!(state.visible_pending_count(), 2);
        assert_eq!(state.visible_pending_bytes(), 600);
        assert_eq!(state.visible_unavailable_count(), 1);

        state.location = RecoveryLocation::Folder(RecoveryFolder::Desktop);
        assert_eq!(state.selected_totals(), (1, 100));
        assert_eq!(state.visible_pending_count(), 1);
        assert_eq!(state.visible_pending_bytes(), 100);
        // Unavailable item is excluded by the Desktop location filter.
        assert_eq!(state.visible_unavailable_count(), 0);

        state.location = RecoveryLocation::All;
        state.filter = Some(FileKind::Document);
        assert_eq!(state.selected_totals(), (0, 0));
        assert_eq!(state.visible_pending_count(), 0);
        assert_eq!(state.visible_unavailable_count(), 1);

        state.filter = Some(FileKind::Video);
        assert_eq!(state.selected_totals(), (0, 0));
        assert_eq!(state.visible_pending_count(), 1);
        assert_eq!(state.visible_pending_bytes(), 500);
        assert!(!RecoveryState::is_selectable(&state.items[2]));
        assert!(!RecoveryState::is_selectable(&state.items[3]));

        state.phase = RecoveryPhase::Scanning;
        assert!(state.is_busy());
        state.phase = RecoveryPhase::Restoring;
        assert!(state.is_busy());
        state.phase = RecoveryPhase::Done;
        assert!(!state.is_busy());

        // Recovery does not alter health score or pending advice.
        let data = AppData::initial();
        assert_eq!(data.health_score(), 100);
        assert!(data.pending_advice().is_empty());
    }

    #[test]
    fn settings_and_page_labels_use_free_pulcro_identity() {
        let data = AppData::initial();
        let settings = &data.settings;
        assert!(settings.registry_backup);
        assert!(!settings.auto_analyze_on_start);
        assert!(settings.show_splash);
        assert!(settings.dashboard_show_advice);
        assert!(settings.dashboard_show_activity);
        assert_eq!(*settings, SettingsState::default());

        let values = settings.to_values();
        assert_eq!(SettingsState::from_values(&values), *settings);
        let other = crate::settings_engine::SettingsValues {
            registry_backup: false,
            auto_analyze_on_start: true,
            show_splash: false,
            dashboard_show_advice: false,
            dashboard_show_activity: false,
        };
        assert_eq!(SettingsState::from_values(&other).to_values(), other);

        assert_eq!(Page::Speccy.nav_label(), "Sistema");
        assert_eq!(Page::Speccy.title(), "Información del sistema");
        assert_eq!(Page::Settings.nav_label(), "Configuración");
        assert_eq!(Page::Settings.title(), "Configuración");
        assert_eq!(
            Page::Settings.subtitle(),
            "Preferencias, panel de salud y datos de la aplicación"
        );
        for label in [
            Page::Speccy.nav_label(),
            Page::Speccy.title(),
            Page::Speccy.subtitle(),
            Page::Settings.nav_label(),
            Page::Settings.title(),
            Page::Settings.subtitle(),
        ] {
            let lower = label.to_ascii_lowercase();
            assert!(!lower.contains("licencia"));
            assert!(!lower.contains("ccleaner"));
            assert!(!lower.contains("professional"));
            assert!(!lower.contains("speccy"));
        }
    }

    #[test]
    fn speccy_state_fixed_storage_usage_uses_only_fixed_volumes() {
        fn volume(letter: &str, kind: VolumeKind, used: u64, total: u64) -> Volume {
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
        let info = SystemInfo {
            os: OsInfo {
                hostname: None,
                user: None,
                name: None,
                version: None,
                build: None,
                architecture: None,
                installed_at: None,
                uptime: None,
            },
            cpu: CpuInfo {
                name: None,
                vendor: None,
                physical_cores: None,
                logical_cores: None,
                current_mhz: None,
                max_mhz: None,
                cache_l1_bytes: None,
                cache_l2_bytes: None,
                cache_l3_bytes: None,
                usage_percent: None,
            },
            ram: RamInfo {
                total_bytes: None,
                used_bytes: None,
                available_bytes: None,
                installed_bytes: None,
                usage_percent: None,
            },
            firmware: FirmwareInfo::default(),
            gpus: Vec::new(),
            adapters: Vec::new(),
            monitors: Vec::new(),
            volumes: vec![
                volume("C:", VolumeKind::Ssd, 300, 1000),
                volume("D:", VolumeKind::Hdd, 500, 1000),
                volume("E:", VolumeKind::Unknown, 100, 500),
                volume("F:", VolumeKind::Removable, 10, 100),
                volume("G:", VolumeKind::Optical, 5, 50),
            ],
            storage_error: None,
        };
        assert_eq!(info.fixed_storage_usage(), Some((900, 2500)));

        let only_removable = SystemInfo {
            volumes: vec![volume("F:", VolumeKind::Removable, 10, 100)],
            ..info.clone()
        };
        assert_eq!(only_removable.fixed_storage_usage(), None);

        let zero_total = SystemInfo {
            volumes: vec![volume("C:", VolumeKind::Ssd, 0, 0)],
            ..info
        };
        assert_eq!(zero_total.fixed_storage_usage(), None);

        let mut state = SpeccyState {
            phase: SpeccyPhase::Loading,
            info: None,
            refreshed_at: None,
            last_error: None,
            task_seq: 0,
        };
        assert!(state.is_busy());
        state.phase = SpeccyPhase::Ready;
        assert!(!state.is_busy());
    }

    #[test]
    fn defrag_state_uses_real_volumes_without_fake_fragmentation_penalty() {
        let mut data = AppData::initial();
        let before = data.health_score();
        assert_eq!(before, 100);
        assert!(!data
            .pending_advice()
            .iter()
            .any(|(_, page)| *page == Page::Defrag));

        data.defrag.loaded = true;
        data.defrag.phase = StoragePhase::Ready;
        data.defrag.volumes = vec![
            Volume {
                id: "C:".into(),
                root: "C:\\".into(),
                letter: "C:".into(),
                label: Some("Windows".into()),
                fs: Some("NTFS".into()),
                kind: VolumeKind::Ssd,
                bus: Some("NVMe".into()),
                trim_enabled: Some(true),
                total_bytes: 1000,
                free_bytes: 250,
                used_bytes: 750,
            },
            Volume {
                id: "D:".into(),
                root: "D:\\".into(),
                letter: "D:".into(),
                label: None,
                fs: None,
                kind: VolumeKind::Unknown,
                bus: None,
                trim_enabled: None,
                total_bytes: 0,
                free_bytes: 0,
                used_bytes: 0,
            },
        ];
        assert_eq!(data.defrag.volumes[0].used_ratio(), 0.75);
        assert_eq!(data.defrag.volumes[0].kind_label(), "SSD");
        assert_eq!(data.defrag.volumes[1].used_ratio(), 0.0);
        assert_eq!(data.defrag.volumes[1].kind_label(), "Tipo desconocido");
        assert_eq!(data.health_score(), before);
        assert!(data.pending_advice().is_empty());
    }

    #[test]
    fn registry_health_and_advice_use_real_issues() {
        let mut data = AppData::initial();
        assert_eq!(data.registry_remaining(), 0);
        assert_eq!(data.junk_bytes(), 0);
        assert!(!data
            .pending_advice()
            .iter()
            .any(|(_, page)| *page == Page::Registry));
        let score_before = data.health_score();

        for i in 0..20 {
            data.registry.issues.push(RegistryIssue {
                id: format!("test-{i}"),
                category: "Entradas de inicio obsoletas",
                key_path: "Software\\Test\\Run".into(),
                target: RegistryTarget::Value {
                    name: format!("Value{i}"),
                },
                problem: "x".into(),
                warning: None,
                checked: true,
                outcome: None,
            });
        }
        assert_eq!(data.registry_remaining(), 20);
        assert_eq!(data.registry.selected_count(), 20);
        assert!(data.registry.all_checked());
        assert!(data
            .pending_advice()
            .iter()
            .any(|(_, page)| *page == Page::Registry));
        let score_with_issues = data.health_score();
        assert!(score_with_issues < score_before);

        for issue in &mut data.registry.issues {
            issue.outcome = Some(RegistryOutcome {
                fixed: true,
                error: None,
            });
        }
        assert_eq!(data.registry_remaining(), 0);
        assert!(!data
            .pending_advice()
            .iter()
            .any(|(_, page)| *page == Page::Registry));
        assert_eq!(data.health_score(), score_before);
    }

    #[test]
    fn performance_state_uses_real_counts_without_fake_recommendations() {
        let mut data = AppData::initial();
        let before = data.health_score();
        data.perf.loaded = true;
        data.perf.startup = vec![
            StartupItem {
                id: "user:run:App".into(),
                name: "App".into(),
                command: "C:\\app.exe".into(),
                scope: StartupScope::User,
                source: StartupSource::RegistryRun,
                enabled: true,
                editable: true,
                warning: None,
            },
            StartupItem {
                id: "machine:folder:common.lnk".into(),
                name: "common.lnk".into(),
                command: "C:\\common.lnk".into(),
                scope: StartupScope::Machine,
                source: StartupSource::StartupFolder,
                enabled: false,
                editable: false,
                warning: None,
            },
        ];
        data.perf.background = vec![
            BackgroundApp {
                package_family: "Pkg_abc".into(),
                display_name: "Pkg".into(),
                allowed: true,
            },
            BackgroundApp {
                package_family: "Blocked_def".into(),
                display_name: "Blocked_def".into(),
                allowed: false,
            },
        ];
        data.perf.power_schemes = vec![PowerScheme {
            guid: "381b4222-f694-41f0-9685-ff5bb260df2e".into(),
            name: "Equilibrado".into(),
            active: true,
        }];
        assert_eq!(data.perf.enabled_startup(), 1);
        assert_eq!(data.perf.allowed_background(), 1);
        assert_eq!(
            data.perf.active_power().map(|p| p.name.as_str()),
            Some("Equilibrado")
        );
        // No fake startup recommendation penalty/advice.
        assert_eq!(data.health_score(), before);
        assert!(!data
            .pending_advice()
            .iter()
            .any(|(_, page)| *page == Page::Performance));
    }

    #[test]
    fn drivers_state_uses_real_counts_and_advice() {
        let mut data = AppData::initial();
        let before = data.health_score();
        assert_eq!(data.drivers.issue_count(), 0);
        assert!(!data
            .pending_advice()
            .iter()
            .any(|(_, page)| *page == Page::Drivers));

        data.drivers.loaded = true;
        data.drivers.devices = vec![
            DriverDevice {
                id: "dev-problem".into(),
                name: "Dispositivo con problema".into(),
                manufacturer: None,
                category: "Sistema",
                class_name: "System".into(),
                version: None,
                date: None,
                driver_provider: None,
                inf: None,
                problem_code: Some(43),
                hardware_ids: vec![],
                update_available: true,
            },
            DriverDevice {
                id: "dev-ok".into(),
                name: "Dispositivo correcto".into(),
                manufacturer: None,
                category: "Red",
                class_name: "Net".into(),
                version: None,
                date: None,
                driver_provider: None,
                inf: None,
                problem_code: None,
                hardware_ids: vec![],
                update_available: false,
            },
        ];
        data.drivers.updates = vec![DriverUpdate {
            id: "update-1".into(),
            title: "Actualización real".into(),
            provider: Some("Fabricante".into()),
            driver_class: Some("Net".into()),
            hardware_id: Some("PCI\\VEN_1234&DEV_5678".into()),
            model: None,
            size_bytes: Some(2048),
            date: None,
            matched_device: Some("dev-problem".into()),
        }];
        assert_eq!(data.drivers.problem_count(), 1);
        assert_eq!(data.drivers.update_count(), 1);
        assert_eq!(data.drivers.issue_count(), 2);
        assert!(data.pending_advice().iter().any(|(text, page)| {
            *page == Page::Drivers && text.contains("1 dispositivos con problemas")
        }));
        assert!(data.pending_advice().iter().any(|(text, page)| {
            *page == Page::Drivers
                && text.contains("1 actualizaciones de controladores en Windows Update")
        }));
        assert!(data.health_score() < before);

        // A new search with no updates and a resolved device clears the penalty.
        data.drivers.updates.clear();
        data.drivers.devices[0].problem_code = None;
        data.drivers.devices[0].update_available = false;
        assert_eq!(data.drivers.issue_count(), 0);
        assert!(!data
            .pending_advice()
            .iter()
            .any(|(_, page)| *page == Page::Drivers));
        assert_eq!(data.health_score(), before);
    }

    #[test]
    fn software_state_uses_real_counts_and_advice() {
        let mut data = AppData::initial();
        let before = data.health_score();
        assert_eq!(data.software.update_count(), 0);
        assert_eq!(data.software.issue_count(), 0);
        assert!(!data
            .pending_advice()
            .iter()
            .any(|(_, page)| *page == Page::Software));

        data.software.loaded = true;
        data.software.apps = vec![InstalledApp {
            id: "reg64:7-Zip".into(),
            name: "7-Zip 26.05 (x64)".into(),
            version: Some("26.05".into()),
            publisher: Some("Igor Pavlov".into()),
            install_date: Some("05 ene 2026".into()),
            size_bytes: Some(5 * 1024 * 1024),
            install_location: Some("C:\\Program Files\\7-Zip".into()),
            scope: SoftwareScope::Machine,
            source: SoftwareSource::Registry64,
            update_available: true,
        }];
        data.software.updates = vec![
            SoftwareUpdate {
                id: "7zip.7zip".into(),
                name: "7-Zip 26.05 (x64)".into(),
                installed_version: Some("26.05".into()),
                available_version: Some("26.06".into()),
                source: Some("winget".into()),
                matched_app: Some("reg64:7-Zip".into()),
            },
            SoftwareUpdate {
                id: "XP89DCGQ3K6VLD".into(),
                name: "PowerToys (Preview) x64".into(),
                installed_version: Some("0.102.3101.0".into()),
                available_version: Some("0.103.3551.0".into()),
                source: Some("msstore".into()),
                matched_app: None,
            },
        ];
        assert_eq!(data.software.update_count(), 2);
        assert_eq!(data.software.issue_count(), 2);
        assert!(data.pending_advice().iter().any(|(text, page)| {
            *page == Page::Software && text.contains("2 actualizaciones de software detectadas por winget")
        }));
        let after = data.health_score();
        assert!(after < before);
        assert_eq!(after, before - 1, "score {after} vs {before}");

        data.software.updates.clear();
        data.software.apps[0].update_available = false;
        assert_eq!(data.software.update_count(), 0);
        assert!(!data
            .pending_advice()
            .iter()
            .any(|(_, page)| *page == Page::Software));
        assert_eq!(data.health_score(), before);
    }

    #[test]
    fn formats_values() {
        assert_eq!(fmt_bytes(512), "512 B");
        assert_eq!(fmt_bytes(2048), "2 KB");
        assert_eq!(fmt_bytes(mb(5)), "5.0 MB");
        assert_eq!(fmt_bytes(GB + GB / 2), "1.50 GB");
        assert_eq!(fmt_num(1234567), "1.234.567");
        assert_eq!(fmt_num(79), "79");
    }

    #[test]
    fn clean_catalog_uses_real_defaults() {
        let data = AppData::initial();
        let ids: Vec<_> = data
            .clean
            .categories
            .iter()
            .flat_map(|c| c.items.iter())
            .map(|i| i.id)
            .collect();
        assert_eq!(ids.len(), 20);
        let unique: std::collections::HashSet<_> = ids.iter().collect();
        assert_eq!(unique.len(), 20);
        for cat in &data.clean.categories {
            for item in &cat.items {
                assert!(!item.scan.scanned);
                assert!(item.outcome.is_none());
                assert_eq!(item.checked, item.default_checked);
                if item.id.ends_with("-cookies") {
                    assert!(!item.checked);
                    assert!(item.warning.is_some());
                }
            }
        }
    }

    #[test]
    fn health_and_advice_use_real_clean_scan_bytes() {
        let mut data = AppData::initial();
        assert_eq!(data.junk_bytes(), 0);
        assert!(!data
            .pending_advice()
            .iter()
            .any(|(_, page)| *page == Page::Clean));

        data.clean.categories[0].items[0].scan = ScanResult {
            scanned: true,
            found_files: 1,
            found_bytes: mb(100),
            scan_errors: 0,
            last_error: None,
        };
        assert_eq!(data.junk_bytes(), mb(100));
        assert!(data
            .pending_advice()
            .iter()
            .any(|(_, page)| *page == Page::Clean));
        let score_with_junk = data.health_score();

        data.clean.categories[0].items[0].outcome = Some(CleanOutcome {
            deleted_files: 1,
            freed_bytes: mb(100),
            failed_files: 0,
            last_error: None,
        });
        assert_eq!(data.junk_bytes(), 0);
        assert!(data.health_score() >= score_with_junk);
    }

    #[test]
    fn clean_selection_and_remaining_use_real_results() {
        let mut data = AppData::initial();
        for cat in &mut data.clean.categories {
            for it in &mut cat.items {
                it.checked = false;
            }
        }
        assert_eq!(data.clean.selected(), (0, 0, 0));
        assert_eq!(data.clean.checked_count(), 0);

        let first = &mut data.clean.categories[0].items[0];
        first.checked = true;
        first.scan = ScanResult {
            scanned: true,
            found_files: 2,
            found_bytes: 100,
            scan_errors: 0,
            last_error: None,
        };
        assert_eq!(data.clean.selected(), (1, 2, 100));
        assert_eq!(data.clean.remaining_items(), 1);
        assert_eq!(data.clean.remaining_bytes(), 100);

        data.clean.categories[0].items[0].outcome = Some(CleanOutcome {
            deleted_files: 1,
            freed_bytes: 40,
            failed_files: 0,
            last_error: None,
        });
        assert_eq!(data.clean.selected(), (1, 1, 60));
        assert_eq!(data.clean.remaining_bytes(), 60);

        data.clean.categories[0].items[0].outcome = Some(CleanOutcome {
            deleted_files: 2,
            freed_bytes: 100,
            failed_files: 0,
            last_error: None,
        });
        assert_eq!(data.clean.selected(), (0, 0, 0));
        assert_eq!(data.clean.remaining_items(), 0);
        assert_eq!(data.clean.remaining_bytes(), 0);
        assert!(data.clean.categories[0].items[0].is_cleaned());
    }

    #[test]
    fn cleaning_all_leaves_no_pending_clean_items() {
        let mut data = AppData::initial();
        for cat in &mut data.clean.categories {
            for it in &mut cat.items {
                it.checked = false;
                it.scan = ScanResult {
                    scanned: true,
                    found_files: 2,
                    found_bytes: 50,
                    scan_errors: 0,
                    last_error: None,
                };
                it.outcome = Some(CleanOutcome {
                    deleted_files: 2,
                    freed_bytes: 50,
                    failed_files: 0,
                    last_error: None,
                });
            }
        }
        assert_eq!(data.clean.remaining_items(), 0);
        assert_eq!(data.clean.remaining_bytes(), 0);
        assert_eq!(data.clean.selected(), (0, 0, 0));
        for ci in 0..data.clean.categories.len() {
            assert_eq!(data.clean.category_remaining(ci), 0);
            assert_eq!(data.clean.category_remaining_items(ci), 0);
            assert_eq!(data.clean.category_checked_bytes(ci), 0);
            assert!(!data.clean.category_all_checked(ci));
        }
        assert!(!data
            .pending_advice()
            .iter()
            .any(|(_, page)| *page == Page::Clean));
    }

    #[test]
    fn cleaning_everything_improves_health() {
        let mut data = AppData::initial();
        for cat in &mut data.clean.categories {
            for it in &mut cat.items {
                it.scan = ScanResult {
                    scanned: true,
                    found_files: 1,
                    found_bytes: mb(200),
                    scan_errors: 0,
                    last_error: None,
                };
            }
        }
        let before = data.health_score();
        assert!(data.clean.remaining_bytes() > 0);
        for cat in &mut data.clean.categories {
            for it in &mut cat.items {
                it.outcome = Some(CleanOutcome {
                    deleted_files: 1,
                    freed_bytes: mb(200),
                    failed_files: 0,
                    last_error: None,
                });
            }
        }
        data.registry.issues.clear();
        let after = data.health_score();
        assert_eq!(
            after, 100,
            "expected perfect score after cleaning, got {after} (before {before})"
        );
        assert!(after > before);
        assert!(data.pending_advice().is_empty());
        assert_eq!(data.clean.remaining_items(), 0);
        assert_eq!(data.clean.remaining_bytes(), 0);
        for ci in 0..data.clean.categories.len() {
            assert_eq!(data.clean.category_remaining(ci), 0);
        }
    }
}