# SPEC 09 — Speccy real (información del sistema en vivo y en solo lectura)

> **Estado:** Aprobado
> **Depende de:** SPEC 08
> **Fecha:** 2026-12-26
> **Objetivo:** Sustituir el nombre de equipo ficticio, el hardware inventado, los sensores simulados y la actualización falsa de Speccy por un inventario real **en vivo** del equipo (SO, CPU, RAM, BIOS/placa base, GPU, unidades, red y monitores) leído en solo lectura desde APIs Win32 y claves del registro de Windows, sin administrador/UAC, sin WMI, sin procesos externos y sin datos mock.

## Por qué existe esta spec

La página Speccy muestra datos inventados: equipo `DESKTOP-MOCK01`, «Windows 11 Pro 24H2 (26100.2894)», un Intel ficticio, 32 GB a 3600 MHz, una RTX 3070 con 49 °C, tres discos inventados, una IP/MAC falsas y seis monitores/adaptadores de ejemplo. El botón «Actualizar información» solo anima un progreso del 0 al 100 % durante 16 ticks (`spawn_ticks`) y cambia el texto a «Actualizado hace un momento»; no consulta nada del equipo.

Esta spec convierte la página en funcionalidad real **solo de nivel usuario y solo lectura**. La app leerá en un hilo de fondo datos reales del equipo: versión/edición/build del sistema operativo, hostname, usuario, arquitectura y tiempo encendido; modelo, núcleos/hilos, frecuencia, caché y uso actual de CPU; memoria instalada/utilizable/usada; fabricante, modelo, placa base y BIOS; adaptadores gráficos y sus controladores; volúmenes locales reales reutilizando `storage_engine`; adaptadores de red con MAC/IP/velocidad/estado; y monitores con resolución y frecuencia reales. «Actualizar información» relanzará la lectura real y actualizará la hora real `dd/mm/aaaa hh:mm`.

Lo que Windows no expone de forma fiable a nivel usuario sin administrador, drivers del fabricante o WMI (temperaturas de CPU/GPU, ventiladores, salud SMART, velocidad/ranuras de RAM, audio/periféricos, batería) **no se inventa**: se elimina de la UI y se explica en el pie; nunca se usa administrador/UAC.

Modifica el invariante de `AGENTS.md`: pasan a ser reales Limpieza personalizada, Limpiador de registro, Rendimiento, Controladores, Software, Desfragmentador, Recuperación y **Speccy (inventario del sistema en vivo y solo lectura)**; solo la **licencia/preferencias** queda mock/en memoria.

## Alcance

**Incluido:**

- Nuevo motor `src/speccy_engine.rs` separado de GPUI:
  - `SpeccyOps` trait con `read_raw_system(&self) -> Result<RawSystemSnapshot, String>`; implementación real `Win32SpeccyOps` solo para producción y `FakeSpeccyOps` en pruebas.
  - `collect_live_system() -> Result<SystemInfo, String>` (producción): lee `RawSystemSnapshot` con `Win32SpeccyOps` y reutiliza `storage_engine::list_volumes(&storage_engine::Win32VolumeOps)` para los volúmenes locales. Un fallo de almacenamiento **no** aborta el resto: deja `volumes = []` y `storage_error = Some(error)`.
  - `collect_system_with(ops: &dyn SpeccyOps, storage: Result<Vec<Volume>, String>) -> Result<SystemInfo, String>` y `normalize_system(raw, storage)` inyectables/puros para pruebas.
  - `local_datetime() -> String` para `refreshed_at` (`dd/mm/aaaa hh:mm`, hora local real con `GetLocalTime`).
- **Fuentes reales (todas de solo lectura, sin administrador/UAC, sin WMI ni procesos externos):**

| Sección | Fuente real |
| --- | --- |
| Sistema operativo | `GetComputerNameExW` (hostname), `GetUserNameW` (usuario), `GetNativeSystemInfo` (arquitectura), `GetTickCount64` (tiempo encendido) y lectura de `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion`: `ProductName`, `DisplayVersion` (fallback `ReleaseId`), `CurrentBuild`, `UBR`, `InstallDate`. |
| Procesador | `HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0`: `ProcessorNameString`, `VendorIdentifier`, `~MHz`; `GetLogicalProcessorInformationEx(RelationProcessorCore)` (núcleos físicos) y `GetActiveProcessorCount(ALL_PROCESSOR_GROUPS)` (lógicos); `GetLogicalProcessorInformationEx(RelationCache)` (caché por nivel); `CallNtPowerInformation(ProcessorInformation)` (MHz actuales/máximo); `GetSystemTimes` muestreado dos veces con 250 ms de espera solo en el hilo de fondo (uso actual). |
| Memoria | `GlobalMemoryStatusEx` (`ullTotalPhys`, `ullAvailPhys`) y `GetPhysicallyInstalledSystemMemory` (KB → bytes). |
| Equipo / placa base / BIOS | `HKLM\HARDWARE\DESCRIPTION\System\BIOS`: `SystemManufacturer`, `SystemProductName`, `BaseBoardManufacturer`, `BaseBoardProduct`, `BIOSVendor`, `BIOSVersion`, `BIOSReleaseDate`. |
| Gráficos | `HKLM\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}`: subclaves numéricas `0000`, `0001`… con `DriverDesc`, `ProviderName`, `DriverVersion`, `DriverDate`, `HardwareInformation.qwMemorySize` (preferido) o `HardwareInformation.MemorySize` (binario 4/8 bytes). |
| Almacenamiento | Reutiliza `storage_engine::list_volumes(&storage_engine::Win32VolumeOps)` (SPEC 07): volúmenes locales reales con letra, etiqueta, sistema de archivos, tipo SSD/HDD/extraíble/óptico/desconocido, bus, TRIM, capacidad/usado/libre. |
| Red | `GetAdaptersAddresses(AF_UNSPEC, GAA_FLAG_SKIP_ANYCAST \| GAA_FLAG_SKIP_MULTICAST \| GAA_FLAG_SKIP_DNS_SERVER, ...)`: `FriendlyName`, `Description`, `IfType`, `OperStatus`, `PhysicalAddress`, `TransmitLinkSpeed` y direcciones unicast IPv4 (`FirstUnicastAddress`). |
| Pantallas | `EnumDisplayMonitors` + `GetMonitorInfoW` (`MONITORINFOEXW`: `szDevice`, `rcMonitor`, `MONITORINFOF_PRIMARY`) + `EnumDisplaySettingsW(ENUM_CURRENT_SETTINGS)` (`dmPelsWidth`, `dmPelsHeight`, `dmDisplayFrequency`). |

- **Reglas de recolección y degradación honesta:**
  - Todas las lecturas son de solo lectura: nunca se escribe en el registro, servicios, drivers, archivos ni ajustes del sistema; no se usa `ShellExecuteW`, `runas`, administrador/UAC, `systeminfo`, `wmic`, PowerShell, `dxdiag` ni WMI.
  - Cada sección es independiente: un valor ausente, ilegible o de tipo inesperado queda en `None`/lista vacía y la UI muestra «No disponible»/estado vacío honesto; una sección no rompe las demás. Solo un fallo global de `ops` devuelve `Err` (mostrado como error visible).
  - Las cadenas del registro se leen con `RegOpenKeyExW`/`RegQueryValueExW` (vista de 64 bits, `KEY_READ`), se recortan espacios/NUL y se convierten a `None` si quedan vacías; los DWORD/QWORD/binarios se validan por tipo y longitud; nunca se escriben valores.
  - Los buffers variables (`GetLogicalProcessorInformationEx`, `GetAdaptersAddresses`, nombres con `GetComputerNameExW`/`GetUserNameW`) se dimensionan con la llamada de tamaño y se reintentan una vez si crecen; se recorren límites reales (`ReturnLength`, `Next`, longitudes) sin bucles infinitos ni lecturas fuera de rango.
  - **SO:** nombre visible = `ProductName` del registro; si `ProductName` empieza por «Windows 10» y la compilación numérica es `>= 22000`, se muestra «Windows 11 …» (Windows 11 conserva `ProductName` «Windows 10» en el registro). `build` = `CurrentBuild` + `.` + `UBR` si existe. `InstallDate` (segundos Unix) se convierte a fecha local `dd/mm/aaaa`; 0/ausente/fuera de rango → `None`. Arquitectura desde `wProcessorArchitecture`: `0` → «x86», `5` → «ARM», `9` → «x64», `12` → «ARM64»; otro → `None`. Tiempo encendido formateado en español legible.
  - **CPU:** `usage_percent` real (0–100) calculado con dos muestras de `GetSystemTimes`: `idle = idle2 - idle1`, `kernel = kernel2 - kernel1` (incluye idle), `user = user2 - user1`, `total = kernel + user`; `uso = redondear((total - idle) * 100 / total)` con saturación/clamp 0..=100; si no hay delta, contadores retroceden o el cálculo no es válido → `None`. La muestra espera 250 ms en el hilo de fondo, nunca en GPUI ni en pruebas. `current_mhz` = media redondeada de los `CurrentMhz > 0` de `PROCESSOR_POWER_INFORMATION`; `max_mhz` = máximo real de `MhzLimit`/`MaxMhz` (> 0) con fallback al `~MHz` del registro. Caché = suma real por nivel (L1/L2/L3) de las entradas `RelationCache` (`None` si el nivel no aparece). Núcleos físicos = número de entradas `RelationProcessorCore`; lógicos = `GetActiveProcessorCount(ALL_PROCESSOR_GROUPS)`.
  - **RAM:** `used = total.saturating_sub(available)`; `usage_percent = round(used * 100 / total)` clampeado 0..=100, `None` si `total == 0` o datos inconsistentes (`available > total` se satura a 0). `installed_bytes` = `GetPhysicallyInstalledSystemMemory * 1024` si devuelve éxito y > 0; no se inventan velocidad ni ranuras.
  - **GPU:** se listan todas las subclaves numéricas con `DriverDesc` no vacío; se omiten subclaves sin `DriverDesc` o no numéricas. Memoria = `qwMemorySize` si existe y > 0; si no, `MemorySize` interpretado little-endian (4 u 8 bytes) si > 0; si no, `None`. Fechas de controlador (`DriverDate` del registro) se normalizan de `M-D-YYYY`/`M/D/YYYY` a `dd/mm/aaaa`; si no encajan, se conserva el texto recortado real; vacío → `None`. Orden por subclave (`0000`, `0001`…). Sin uso/temperatura de GPU en vivo (no fiables a nivel usuario).
  - **Red:** se recogen adaptadores con `PhysicalAddressLength > 0` y nombre/descripción no vacíos; se omiten loopback (`IF_TYPE_SOFTWARE_LOOPBACK = 24`) y túnel (`IF_TYPE_TUNNEL = 131`). `kind`: `Wifi` (`IF_TYPE_IEEE80211 = 71`), `Ethernet` (`IF_TYPE_ETHERNET_CSMACD = 6`), `Other` resto. MAC formateada en mayúsculas `XX:XX:XX:XX:XX:XX`. IPv4 desde `FirstUnicastAddress` con `sa_family == AF_INET`, validando longitud y `sin_addr` (formato `a.b.c.d`), deduplicadas y ordenadas; si no hay, lista vacía. `up` = `OperStatus == IfOperStatusUp`. `link_speed_bps` = `TransmitLinkSpeed` si > 0; si no, `None`. Orden: conectados primero, luego nombre (sin distinguir mayúsculas).
  - **Pantallas:** por cada monitor, nombre `szDevice` (recortado; vacío → `None`), ancho/alto reales de `ENUM_CURRENT_SETTINGS` (fallback `rcMonitor` si falla), frecuencia `dmDisplayFrequency` si `> 1` (si no, `None`), `primary` según `MONITORINFOF_PRIMARY`; se omiten monitores con ancho o alto 0. Orden: principal primero, luego nombre. El callback de enumeración no debe hacer pánico ni usar estado global mutable; acumula en una estructura local pasada por `lParam`.
  - **Almacenamiento:** se muestran todos los volúmenes reales recibidos (sin etiqueta de «Saludable»/SMART inventada). Si `storage_engine` devuelve error, la tarjeta muestra el error real y las demás secciones siguen visibles.
- **Modelo real en `src/model.rs`:**
  - Eliminar `SpeccyState { refreshing, progress, last_refresh: &'static str }`.
  - Añadir `SpeccyPhase { Idle, Loading, Ready }`, `OsInfo`, `CpuInfo`, `RamInfo`, `FirmwareInfo`, `GpuInfo`, `AdapterKind`, `NetworkAdapterInfo`, `MonitorInfo`, `SystemInfo`, `SpeccyState { phase, info, refreshed_at, last_error, task_seq }`.
  - `SystemInfo::fixed_storage_usage(&self) -> Option<(u64, u64)>`: suma `used_bytes`/`total_bytes` de volúmenes fijos (`VolumeKind::Ssd | Hdd | Unknown`), `None` si el total es 0; usado para la tarjeta resumen de almacenamiento.
  - `SpeccyState::is_busy(&self) -> bool` ⇔ `phase == Loading`.
  - Actualizar subtítulo de `Page::Speccy` a un texto que indique información real en vivo y en solo lectura.
- **Integración en `src/app.rs`:**
  - `enum SpeccyMsg { Collected(Result<SystemInfo, String>) }`; worker en `std::thread` + `mpsc` + polling GPUI (30 ms) con `task_seq` y `epoch`, igual que los demás motores reales.
  - `speccy_refresh`: si `is_busy()` no hace nada; `task_seq = wrapping_add(1)`, `phase = Loading`, `last_error = None`; el hilo llama a `speccy_engine::collect_live_system()` y envía `Collected(result)`. El polling comprueba `epoch` y `task_seq`; mensajes viejos o de otro reset se ignoran. En desconexión inesperada aplica `Collected(Err("La lectura de información del sistema finalizó inesperadamente"))`.
  - Aplicar resultado: `Ok(info)` → `info = Some(info)`, `refreshed_at = Some(speccy_engine::local_datetime())`, `phase = Ready`, `last_error = None`; actividad `ActivityKind::Speccy` «Información del sistema actualizada»; `cx.notify()`. `Err(error)` → conserva `info` previo si lo hay, `phase = if info.is_some() { Ready } else { Idle }`, `last_error = Some(error)`, toast de error.
  - Al entrar en `Page::Speccy` (incluido `CCLEANER_MOCK_PAGE=speccy`) se llama a `speccy_refresh(cx)` automáticamente; también en `CcleanerApp::new` si la página inicial es Speccy. Al salir mientras `Loading` se incrementa `task_seq` y se descarta el resultado pendiente (`phase = Ready` si hay `info`, si no `Idle`).
  - `reset_demo`: `AppData::initial()` deja Speccy en `Idle` con `info = None`, `refreshed_at = None`, `last_error = None`, `task_seq = 0`; `epoch` invalida el worker pendiente; no modifica nada del sistema. Textos de Configuración/toast aclaran que los datos de Speccy se vuelven a leer al entrar.
  - Eliminar `spawn_ticks`, el progreso simulado y `last_refresh: &'static str`.
  - `ActivityKind`: añadir variante `Speccy` y su estilo (icono/color) en `dashboard.rs`.
- **UI real (`src/pages/speccy.rs`):**
  - Cabecera: hostname real (o «Equipo local» si falta), resumen real `SO · versión · compilación · arquitectura` (campos ausentes como «No disponible»), estado de carga «Leyendo información del sistema…» sin porcentaje ficticio, última actualización real `refreshed_at` y botón `speccy-refresh` «Actualizar información» (deshabilitado mientras se carga). En `Idle` sin datos: tarjeta «Información del sistema sin actualizar» con botón `speccy-refresh`; si hay `last_error` en `Idle`, mensaje de error real + botón `speccy-retry` «Reintentar».
  - Tiles resumen reales (4): **Procesador** (uso % en vivo y barra; «No disponible» si `None`; detalle con modelo y núcleos/hilos), **Memoria RAM** (uso % en vivo y barra; detalle «usado de total»), **Almacenamiento** (uso % de volúmenes fijos con barra; «Sin datos» si `None`) y **Tiempo encendido** (texto real, sin barra inventada).
  - Tarjetas de detalle con filas `valor` reales (sin filas ficticias):
    - **Sistema operativo:** Nombre/edición, Versión, Compilación, Nombre del equipo, Usuario, Arquitectura, Fecha de instalación, Tiempo encendido.
    - **Procesador:** Modelo, Fabricante (`VendorIdentifier`), Núcleos / hilos, Frecuencia actual, Frecuencia máxima, Caché L1/L2/L3 (totales reales), Uso actual. Sin temperatura ni ventiladores.
    - **Memoria:** Memoria instalada, Memoria utilizable, En uso, Disponible, Carga (%). Sin velocidad/ranuras inventadas.
    - **Equipo, placa base y BIOS:** Fabricante del equipo, Modelo, Placa base (fabricante + producto), BIOS (fabricante + versión), Fecha de BIOS.
    - **Gráficos:** una entrada por GPU real con Nombre, Fabricante, Controlador, Fecha y Memoria; estado vacío «No se detectaron adaptadores gráficos». Sin temperatura/uso de GPU.
    - **Almacenamiento:** una fila por `Volume` real con letra/etiqueta, tipo real (`kind_label`), sistema de archivos, bus si existe, barra de uso real y texto usado/libre/total con `fmt_bytes`; etiqueta de tipo, nunca «Saludable» inventado. Estado vacío/error honesto.
    - **Red:** una fila por adaptador real con nombre, descripción, tipo (Ethernet/Wi-Fi/Otro), estado Conectado/Desconectado, velocidad de enlace formateada, MAC y direcciones IPv4 (o «Sin IPv4»); estado vacío «No se detectaron adaptadores de red».
    - **Pantalla:** una fila por monitor real con nombre, marca «(principal)» si aplica, resolución `ANCHO × ALTO` y frecuencia `N Hz` (o «No disponible»); estado vacío «No se detectaron monitores».
  - Si `phase == Loading` y ya había `info`, se muestran los datos previos con el indicador de actualización; si no había, tarjeta de carga. Si `phase == Ready` y `last_error` existe, aviso visible «No se pudo actualizar: …» sobre los datos previos.
  - Pie honesto: datos leídos en vivo de Windows en solo lectura (registro local y APIs Win32); temperaturas, ventiladores, salud SMART, velocidad/ranuras de RAM y periféricos de audio no están disponibles a nivel usuario sin administrador o controladores del fabricante; no se usa administrador/UAC ni WMI.
  - Eliminar `DESKTOP-MOCK01`, «Equipo de demostración», todos los modelos/cifras ficticios, `sensor_tile` con porcentajes inventados, temperaturas/uso de GPU ficticios, los 3 discos mock, IP/MAC ficticias, monitores ficticios y cualquier texto «mock/simulado/demostración» de la página.
- **Dashboard, Configuración y textos:** actualizar pie del dashboard para incluir Speccy entre los módulos reales (solo lectura, datos en vivo) dejando solo licencia/preferencias como mock; actualizar descripción de Configuración, lista de «Restablecer devuelve» (incluir datos de Speccy en memoria que se releen al entrar) y «Acerca de»; `health_score` y `pending_advice` no usan Speccy (sin penalizaciones ni avisos ficticios).
- **Pruebas aisladas y deterministas:** el motor se prueba con `FakeSpeccyOps`/`RawSystemSnapshot` sintéticos, volúmenes `Volume` de ejemplo y helpers puros; ninguna prueba automática llama a `Win32SpeccyOps`, `collect_live_system`, APIs Win32 reales (registro HKLM real, `GetSystemTimes`, `GlobalMemoryStatusEx`, `GetAdaptersAddresses`, `EnumDisplayMonitors`, `CallNtPowerInformation`, etc.), `storage_engine::Win32VolumeOps`, `ShellExecuteW` ni duerme esperando una muestra. Cubren normalización, degradación por campos vacíos/None, errores de almacenamiento, parseo de fechas, fórmula de uso de CPU, formateo de uptime/MAC/velocidad/IPv4, resumen de caché, orden de adaptadores/monitores, `fixed_storage_usage` y estado del modelo.
- **Docs/dependencias:** actualizar `AGENTS.md`, `README.md`, `.opencode/agents/spec-verifier.md` y conteo de pruebas. Añadir al crate `windows` 0.62 solo las features necesarias (`Win32_NetworkManagement_IpHelper`, `Win32_Networking_WinSock`, `Win32_Graphics_Gdi`, `Win32_System_WindowsProgramming`; el resto ya existen); sin crates nuevos.

**Fuera de alcance (para futuras specs):**

- Temperaturas de CPU/GPU, ventiladores, voltajes, consumo, sensores de placa base, salud SMART o estado de batería (requieren administrador, drivers/EC del fabricante o WMI no fiable).
- WMI/CIM, PowerShell, `wmic`, `systeminfo`, `dxdiag`, OpenHardwareMonitor u otros procesos/herramientas externas.
- Velocidad y ranuras de RAM (SMBIOS/WMI), partículas/particiones no montadas, discos sin letra, periféricos de audio/USB/teclado/ratón, impresoras, Bluetooth detallado.
- Uso/temperatura de GPU en tiempo real, overclocking, benchmarks, estrés de CPU/GPU, pruebas de rendimiento o diagnósticos activos.
- Exportar CSV/informes de Speccy, historial persistente entre ejecuciones, comparación entre equipos, edición/escritura de cualquier dato del sistema o administrador/UAC.
- Licencia/preferencias u otras páginas.

## Modelo de datos

Se reemplaza el estado mock de Speccy en `src/model.rs`. Se reutiliza `Volume`/`VolumeKind` de `storage_engine` (SPEC 07) y `fmt_bytes`/`fmt_num`.

```rust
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
    pub fn fixed_storage_usage(&self) -> Option<(u64, u64)>;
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
    pub fn is_busy(&self) -> bool; // phase == Loading
}
```

Reglas del modelo:

- Inicial: `phase = Idle`, `info = None`, `refreshed_at = None`, `last_error = None`, `task_seq = 0`.
- `fixed_storage_usage`: incluye `VolumeKind::Ssd`, `Hdd` y `Unknown`; excluye `Removable` y `Optical`; suma `used_bytes` y `total_bytes`; `None` si no hay volúmenes o `total_bytes == 0` (nunca divide por cero ni inventa porcentaje).
- `Speccy` no afecta a `health_score` ni a `pending_advice`; la salud inicial sigue siendo 100 sin avisos.
- No se almacenan `&'static str` ni fechas ficticias; todo dato dinámico es `Option<String>`/valores numéricos reales, y la UI muestra «No disponible» cuando falta.

## Motor `src/speccy_engine.rs`

```rust
pub struct CpuTimes {
    pub idle: u64,
    pub kernel: u64,
    pub user: u64,
}

pub trait SpeccyOps: Send + Sync {
    fn read_raw_system(&self) -> Result<RawSystemSnapshot, String>;
}

/// Backend real de solo lectura (Win32 + registro HKLM). Solo producción.
pub struct Win32SpeccyOps;

/// Snapshot real de producción: Win32SpeccyOps + volúmenes de storage_engine.
pub fn collect_live_system() -> Result<SystemInfo, String>;

/// Inyectable para pruebas: no llama APIs Win32 al usar FakeSpeccyOps.
pub fn collect_system_with(
    ops: &dyn SpeccyOps,
    storage: Result<Vec<Volume>, String>,
) -> Result<SystemInfo, String>;

pub fn normalize_system(raw: RawSystemSnapshot, storage: Result<Vec<Volume>, String>) -> SystemInfo;

/// Helpers puros (testeables):
pub fn os_display_name(product_name: Option<&str>, build: Option<u32>) -> Option<String>;
pub fn architecture_label(arch_code: u16) -> Option<String>;
pub fn format_uptime(ms: u64) -> String;
pub fn format_unix_local_date(unix_seconds: u64) -> Option<String>;
pub fn normalize_registry_date(raw: &str) -> Option<String>;
pub fn cpu_usage_percent(prev: CpuTimes, cur: CpuTimes) -> Option<u8>;
pub fn average_mhz(values: &[u32]) -> Option<u32>;
pub fn summarize_caches(entries: &[(u8, u32)]) -> (Option<u64>, Option<u64>, Option<u64>);
pub fn ram_metrics(total: Option<u64>, available: Option<u64>, installed_kb: Option<u64>) -> RamInfo;
pub fn format_mac(bytes: &[u8]) -> Option<String>;
pub fn format_link_speed(bps: u64) -> Option<String>;
pub fn format_ipv4(bytes: [u8; 4]) -> String;
pub fn adapter_kind(if_type: u32) -> AdapterKind;
pub fn normalize_adapters(raw: Vec<RawAdapterInfo>) -> Vec<NetworkAdapterInfo>;
pub fn normalize_monitors(raw: Vec<RawMonitorInfo>) -> Vec<MonitorInfo>;
pub fn local_datetime() -> String;
```

`RawSystemSnapshot` y sus tipos crudos (`RawOsInfo`, `RawCpuInfo`, `RawMemoryInfo`, `RawFirmwareInfo`, `RawGpuInfo`, `RawAdapterInfo`, `RawMonitorInfo`) contienen los valores tal como los devuelven las APIs/registro (con `Option` para ausentes); `normalize_system` aplica recortes, fechas, porcentajes, clasificaciones y ordenaciones, y combina `storage` (`Ok(volumes)` → `volumes`, `storage_error = None`; `Err(e)` → `volumes = []`, `storage_error = Some(e)`). `collect_system_with` devuelve `Err` solo si `ops.read_raw_system()` falla; `collect_live_system` usa `Win32SpeccyOps` y `storage_engine::list_volumes(&storage_engine::Win32VolumeOps)`.

Reglas de helpers puros:

- `os_display_name`: si el nombre empieza por «Windows 10» (sin distinguir mayúsculas) y `build >= 22000`, sustituye ese prefijo por «Windows 11»; en cualquier otro caso devuelve el nombre recortado no vacío o `None`.
- `architecture_label`: `0 → "x86"`, `5 → "ARM"`, `9 → "x64"`, `12 → "ARM64"`; otro → `None`.
- `format_uptime(ms)`: segundos = `ms / 1000`; días/horas/minutos exactos; formato español compacto y determinista (p. ej. `0 min`, `45 min`, `3 h 5 min`, `3 días, 14 h 5 min`, con singular/plural correctos); nunca produce pánico por valores grandes.
- `format_unix_local_date`: `0` o fuera de rango válido de Windows → `None`; convierte segundos Unix a `FILETIME` y formatea la fecha local real `dd/mm/aaaa` (misma vía que `SystemTimeToTzSpecificLocalTime`/`GetLocalTime`, reutilizable con `format_systemtime` si se comparte helper).
- `normalize_registry_date`: recorta; si coincide con `M-D-YYYY` o `M/D/YYYY` con mes 1..=12, día 1..=31 y año de 4 dígitos, devuelve `dd/mm/aaaa`; si no coincide, devuelve el texto recortado real o `None` si queda vacío. No inventa fechas.
- `cpu_usage_percent`: fórmula de CPU con `CpuTimes` (`idle`, `kernel` que incluye idle, `user`); delta total > 0 y `idle_delta <= total_delta`; resultado redondeado y clampeado 0..=100; contadores que retroceden, delta total 0 o `idle > total` → `None`. Probado con casos 0 %, 100 %, intermedio, sin delta y contadores invertidos.
- `average_mhz`: media redondeada de valores `> 0`; lista vacía o todos 0 → `None`.
- `summarize_caches`: suma tamaños por nivel (1, 2, 3) de las entradas `(nivel, bytes)`; niveles sin entradas o fuera de 1..=3 → `None`; nunca pánico por desbordamiento (usar `saturating_add`).
- `ram_metrics`: `total`/`available` ausentes → campos derivados `None`; `used = total.saturating_sub(available)` (si `available > total` queda 0); porcentaje calculado solo si `total > 0`, redondeado y clampeado 0..=100; `installed_bytes = installed_kb * 1024` si viene `Some(kb)` y `kb > 0`, usando multiplicación saturante.
- `format_mac`: bytes vacíos → `None`; hex mayúscula de 2 dígitos separado por `:` (`14:13:33:8C:9C:49`).
- `format_link_speed`: `0` → `None`; `>= 1_000_000_000` → `"{:.1} Gbps"`; `>= 1_000_000` → `"{} Mbps"` (entero redondeado); `>= 1_000` → `"{} Kbps"`; resto → `"{} bps"`.
- `format_ipv4`: `"a.b.c.d"` decimal sin ceros a la izquierda.
- `adapter_kind`: `6 → Ethernet`, `71 → Wifi`, cualquier otro → `Other`.
- `normalize_adapters`: recorta textos, vacíos → `None`; `name` no vacío (si no, se omite); `mac` con `format_mac`; IPv4 deduplicadas/ordenadas; `up` según `OperStatus`; `link_speed_bps` > 0; ordena conectados primero y luego por nombre en minúsculas.
- `normalize_monitors`: omite ancho/alto 0; nombre recortado vacío → `None`; `refresh_hz` solo si > 1; ordena `primary` primero y luego nombre en minúsculas.
- `Win32SpeccyOps` solo se invoca en producción/app; las pruebas usan `FakeSpeccyOps` y fixtures `RawSystemSnapshot`/`Volume`, nunca el host.

## Integración en `src/app.rs` y UI

- `enum SpeccyMsg { Collected(Result<SystemInfo, String>) }`.
- `speccy_refresh`: guard `is_busy`; sube `task_seq`, `phase = Loading`, `last_error = None`; hilo `std::thread` llama `speccy_engine::collect_live_system()` y envía; polling GPUI con timer 30 ms comprueba `app.epoch == epoch && app.data.speccy.task_seq == seq` en cada mensaje; `Collected` termina el bucle; desconexión inesperada aplica `Collected(Err(...))` con el mismo guard.
- `apply_speccy_msg`: `Collected(Ok(info))` actualiza `info/refreshed_at/phase=Ready/last_error=None` y actividad; `Collected(Err(error))` conserva `info` previo, ajusta `phase` (`Ready` si hay `info`, si no `Idle`), guarda `last_error` y muestra toast de error; todo con `cx.notify()`.
- `navigate`: al entrar en `Page::Speccy` se llama `speccy_refresh(cx)`; al salir estando en `Loading` se incrementa `task_seq` y `phase` pasa a `Ready` (si hay `info`) o `Idle`; en `CcleanerApp::new` se lanza si la página inicial es `Speccy` (`CCLEANER_MOCK_PAGE=speccy`).
- `reset_demo`: `AppData::initial()` deja Speccy en `Idle` vacío; `epoch += 1` invalida el worker; no cambia nada del sistema; el toast y Configuración lo aclaran.
- UI (`src/pages/speccy.rs`): layout real descrito en Alcance con tarjetas y estados `Idle/Loading/Ready/error`; todos los botones con IDs (`speccy-refresh`, `speccy-retry`) y listeners que mutan `CcleanerApp` y llaman a `cx.notify()`; sin `sensor_tile` con datos ficticios, sin `DESKTOP-MOCK01`, sin temperaturas/velocidades/ranuras inventadas, sin etiquetas «Saludable» ni textos minimizando que son datos simulados. Las filas `kv` y tarjetas reutilizan el estilo existente; los valores ausentes muestran «No disponible» y los listados vacíos muestran su estado vacío honesto.

## Plan de implementación

1. Añadir a `Cargo.toml` las features `Win32_NetworkManagement_IpHelper`, `Win32_Networking_WinSock`, `Win32_Graphics_Gdi` y `Win32_System_WindowsProgramming` del crate `windows` 0.62 (sin crates nuevos).
2. Crear `src/speccy_engine.rs`: `SpeccyOps`/`Win32SpeccyOps`/`FakeSpeccyOps` de prueba, tipos crudos, helpers puros de normalización/fechas/CPU/caché/RAM/MAC/velocidad/IP/clasificación, `normalize_system`, `collect_system_with`, `collect_live_system` con integración de `storage_engine` y `local_datetime`.
3. Implementar `Win32SpeccyOps` real (solo producción): lectura de registro HKLM de solo lectura (SO, CPU, BIOS, GPU), `GetComputerNameExW`/`GetUserNameW`/`GetNativeSystemInfo`/`GetTickCount64`, `GlobalMemoryStatusEx`/`GetPhysicallyInstalledSystemMemory`, `GetLogicalProcessorInformationEx` (núcleos y caché), `GetActiveProcessorCount`, `CallNtPowerInformation(ProcessorInformation)`, muestreo de `GetSystemTimes` con 250 ms, `GetAdaptersAddresses` con reintento de buffer y `EnumDisplayMonitors`/`GetMonitorInfoW`/`EnumDisplaySettingsW` con callback seguro; todos los handles/estado locales, sin escrituras.
4. Sustituir `SpeccyState`/estado inicial en `src/model.rs` por `SpeccyPhase`, `OsInfo`, `CpuInfo`, `RamInfo`, `FirmwareInfo`, `GpuInfo`, `AdapterKind`, `NetworkAdapterInfo`, `MonitorInfo`, `SystemInfo`, `SpeccyState`, `fixed_storage_usage`/`is_busy`, subtítulo de `Page::Speccy`; eliminar `refreshing`, `progress`, `last_refresh`; actualizar pruebas de modelo.
5. Conectar `src/app.rs`: `SpeccyMsg`, `speccy_refresh` con hilo de fondo + `mpsc` + polling GPUI (`task_seq`/`epoch`), aplicar éxito/error, carga automática en `navigate`/`new`, invalidación al salir durante `Loading`, `reset_demo`, `ActivityKind::Speccy`; eliminar `spawn_ticks` y el progreso simulado. Actualizar `src/pages/dashboard.rs` (estilo de actividad y pie real).
6. Reescribir `src/pages/speccy.rs` con cabecera real, tiles reales, tarjetas de SO/CPU/RAM/equipo-BIOS/GPU/almacenamiento/red/pantalla, estados de carga/error/vacíos, botones `speccy-refresh`/`speccy-retry`, pie honesto y sin ningún dato mock.
7. Escribir pruebas del motor/modelo con `FakeSpeccyOps`, `RawSystemSnapshot` y `Volume` sintéticos y helpers puros (sin APIs Win32 reales, sin `Win32SpeccyOps`/`collect_live_system`/`Win32VolumeOps`, sin `sleep`, sin tocar el host).
8. Actualizar `AGENTS.md`, `README.md`, `.opencode/agents/spec-verifier.md`, Configuración y dashboard; ejecutar `.\run.ps1 test --quiet`, `.\run.ps1 build`, `.\run.ps1 build --release` y smoke GUI con `CCLEANER_MOCK_PAGE=speccy` comprobando datos reales del host (sin escribir nada) y refresco real con Actualizar.

## Criterios de aceptación

- [x] `AGENTS.md`, `README.md`, `.opencode/agents/spec-verifier.md`, Configuración, dashboard y subtítulo reflejan que Speccy es real en solo lectura con datos en vivo, que solo licencia/preferencias quedan mock, y que no se usa administrador/UAC, WMI, procesos externos ni escrituras.
- [x] Al abrir Speccy (incluido `CCLEANER_MOCK_PAGE=speccy`) se lee información real del equipo en segundo plano con estado de carga sin porcentaje ficticio; «Actualizar información» relanza la lectura real y actualiza `refreshed_at` real `dd/mm/aaaa hh:mm`; no existen `DESKTOP-MOCK01`, «Equipo de demostración», los 24/tres discos mock, temperaturas/porcentajes inventados, «Saludable» ni textos mock/simulados en la página.
- [x] `Win32SpeccyOps` obtiene de fuentes reales de solo lectura: SO (`GetComputerNameExW`, `GetUserNameW`, `GetNativeSystemInfo`, `GetTickCount64`, `HKLM\...\CurrentVersion`), CPU (`HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0`, `GetLogicalProcessorInformationEx` para núcleos/caché, `GetActiveProcessorCount`, `CallNtPowerInformation(ProcessorInformation)`, doble muestra de `GetSystemTimes`), RAM (`GlobalMemoryStatusEx`, `GetPhysicallyInstalledSystemMemory`), BIOS/placa (`HKLM\HARDWARE\DESCRIPTION\System\BIOS`), GPU (subclaves numéricas de la clase de adaptadores gráficos), red (`GetAdaptersAddresses`) y monitores (`EnumDisplayMonitors`/`GetMonitorInfoW`/`EnumDisplaySettingsW`); nunca escribe en registro/sistema ni usa admin/UAC/WMI/`ShellExecuteW`/procesos externos.
- [x] La normalización y los helpers aplican exactamente las reglas de la spec: `os_display_name` (Windows 10 + build >= 22000 → Windows 11), `architecture_label`, `format_uptime`, `format_unix_local_date`, `normalize_registry_date`, fórmula `cpu_usage_percent` con `kernel` incluyendo idle y `None` ante deltas inválidos, `average_mhz`, `summarize_caches`, `ram_metrics` con saturación y `None` si total 0, `format_mac`, `format_link_speed`, `format_ipv4`, `adapter_kind`, `normalize_adapters` (omitir loopback/túnel/sin MAC, orden) y `normalize_monitors` (omitir 0×0, principal primero); valores ausentes/vacíos quedan `None` o listas vacías sin inventar datos.
- [x] `collect_system_with`/`normalize_system` combinan el snapshot con `storage_engine`: `Ok(volumes)` rellena `volumes`; `Err(error)` deja `volumes = []` y `storage_error = Some(error)` sin abortar el resto; un error de `ops` devuelve `Err`; `collect_live_system` usa `Win32SpeccyOps` + `storage_engine::list_volumes(&Win32VolumeOps)`.
- [x] `SystemInfo::fixed_storage_usage` suma solo volúmenes `Ssd`/`Hdd`/`Unknown`, excluye `Removable`/`Optical` y devuelve `None` si total es 0; `SpeccyState` inicial es `Idle` vacío con `task_seq = 0`; `health_score`/`pending_advice` siguen en 100/vacío sin usar Speccy.
- [x] La UI muestra cabecera real (hostname, SO/versión/compilación/arquitectura), tiles de Procesador/Memoria RAM/Almacenamiento/Tiempo encendido con valores reales o «No disponible», y tarjetas de SO, Procesador, Memoria, Equipo/placa/BIOS, Gráficos, Almacenamiento (volúmenes `Volume` reales con tipo/fs/bus/uso), Red (adaptadores reales con estado/velocidad/MAC/IPv4) y Pantalla (monitores reales con resolución/frecuencia); las listas vacías y errores tienen estados honestos; sin temperaturas, ventiladores, salud SMART, velocidad/ranuras de RAM ni audio/periféricos inventados; los botones `speccy-refresh`/`speccy-retry` tienen IDs y listeners.
- [x] Estados y concurrencia: `Idle` invita a actualizar o muestra error con `Reintentar`; `Loading` no muestra porcentaje ficticio y deshabilita el botón; con datos previos se muestran mientras se actualiza; un error de actualización conserva los datos previos y muestra aviso real; workers en hilo de fondo con `mpsc`, polling GPUI, `task_seq` y `epoch`; mensajes viejos se ignoran; salir durante `Loading` descarta el resultado; entrar (incluido `CCLEANER_MOCK_PAGE=speccy`) relanza la lectura; nunca se bloquea el hilo de GPUI.
- [x] `reset_demo` deja Speccy en `Idle` sin datos, incrementa `epoch`, invalida el worker y no cambia nada del sistema; Configuración/toast aclaran que los datos de Speccy se vuelven a leer al entrar.
- [x] Las pruebas automáticas de Speccy usan solo `FakeSpeccyOps`, `RawSystemSnapshot`/`Volume` sintéticos y helpers puros; ninguna llama a `Win32SpeccyOps`, `collect_live_system`, APIs Win32/registro reales, `storage_engine::Win32VolumeOps`, `ShellExecuteW`, ni duerme esperando una muestra; cubren normalización, degradación, fechas, CPU, caché, RAM, MAC/velocidad/IPv4, adaptadores, monitores, almacenamiento y estado del modelo.
- [x] `.\run.ps1 test --quiet` pasa con las pruebas nuevas/actualizadas y `.\run.ps1 build`/`.\run.ps1 build --release` compilan sin errores ni warnings; smoke GUI con `CCLEANER_MOCK_PAGE=speccy` muestra datos reales del host y Actualizar los relee sin modificar el sistema.
- [x] No se añaden crates nuevos; solo features necesarias del crate `windows` 0.62; no se usa administrador/UAC, WMI, procesos externos ni se escribe en HKLM/registro/servicios/archivos.

## Decisiones

- **Sí:** leer datos reales en vivo con APIs Win32 y registro HKLM de solo lectura; no requieren administrador y son la fuente fiable más directa.
- **Sí:** reutilizar `storage_engine` para los volúmenes en lugar de duplicar enumeración de discos; los errores de almacenamiento quedan aislados en `storage_error`.
- **Sí:** mapear `ProductName` «Windows 10» + build >= 22000 a «Windows 11» (comportamiento conocido del registro) y mostrar versión/compilación reales; nunca inventar build si falta.
- **Sí:** muestrear CPU con `GetSystemTimes` dos veces (250 ms) en el hilo de fondo y mostrar uso real; si falla, «No disponible» y nunca un porcentaje ficticio.
- **Sí:** GPU desde el registro de adaptadores (nombre, proveedor, controlador, fecha, memoria); omitir temperatura/uso porque no son fiables a nivel usuario.
- **Sí:** mostrar todos los adaptadores de red físicos/lógicos reales con MAC (como los ve Windows, incluidos Wi-Fi/Ethernet/Hyper-V/BT PAN si tienen MAC), omitiendo solo loopback/túnel; mostrar monitores reales con resolución/frecuencia.
- **Sí:** degradar cada sección a `None`/vacío honesto («No disponible»/estado vacío) y explicar en el pie qué no se puede leer sin administrador o drivers del fabricante.
- **Sí:** eliminar toda la UI y estado mock, `spawn_ticks`, progresos y fechas `&'static str`; solo licencia/preferencias sigue mock.
- **No:** WMI/CIM, PowerShell/`wmic`/`systeminfo`/`dxdiag`, temperaturas/ventiladores/SMART/batería, velocidad/ranuras de RAM, audio/periféricos, GPU en tiempo real, overclocking/benchmarks, administrador/UAC, escrituras en registro/sistema, CSV o historial persistente.

## Riesgos

| Riesgo | Mitigación |
| --- | --- |
| Valores de registro ausentes, vacíos o de otro tipo en algunos equipos/versiones de Windows. | Helper de lectura comprueba tipo/longitud, recorta y devuelve `None`; la UI muestra «No disponible» y las demás secciones continúan. |
| `ProductName` «Windows 10» en Windows 11 o ediciones/versiones raras. | Regla explícita `os_display_name` cubierta por pruebas; se muestran también build/UBR reales; si falta `ProductName` queda `None`. |
| Buffers Win32 variables o punteros nulos (`GetLogicalProcessorInformationEx`, `GetAdaptersAddresses`, `GetComputerNameExW`, `GetUserNameW`, `CallNtPowerInformation`). | Dimensionado con doble llamada y reintento, recorrido por longitudes/`Next` validados, alineación correcta, límites y `None`/vacío ante error; sin bucles infinitos ni pánicos. |
| Callback de `EnumDisplayMonitors` cruza FFI o provoca pánico. | Callback `extern "system"` sin pánicos, solo escribe en una estructura local pasada por `lParam`; tamaños válidos y estado local; si falla, lista vacía. |
| Muestreo de CPU bloquea la UI. | Muestreo con espera de 250 ms solo dentro del hilo de fondo; la UI muestra `Loading` y sigue respondiendo; pruebas usan `CpuTimes` puros sin dormir. |
| Adaptadores virtuales/Bluetooth/Hyper-V o monitores con frecuencias raras. | Se muestran adaptadores reales con MAC tal como los reporta Windows, excluyendo solo loopback/túnel; `Other` como tipo; velocidad 0 → `None`; frecuencia <=1 → `None`; nunca se inventan valores. |
| Memoria total 0, disponible > total o contadores de CPU invertidos. | Aritmética saturante, `None` si total es 0 o deltas inválidos, clamp 0..=100; pruebas de casos límite. |
| Fallo de `storage_engine` deja la página sin discos. | Error aislado en `storage_error` mostrado en la tarjeta; el resto de secciones sigue funcionando. |
| Worker viejo pisa estado tras refrescar, salir o resetear. | `task_seq` + `epoch` en cada mensaje; salir en `Loading` invalida; reset vacía estado e incrementa `epoch`; pruebas de modelo/estado. |
| Pruebas tocan el host o dependen de la máquina/tiempo. | `FakeSpeccyOps` y fixtures crudos; helpers puros deterministas; prohibido `Win32SpeccyOps`/`collect_live_system`/APIs reales/`sleep` en pruebas; smoke manual solo lectura en la app. |
| MGI/rendimiento: `GetAdaptersAddresses` o enumeración de monitores tarda/falla. | Todo corre en hilo de fondo; cada sección degrada a vacío/None; no se usan bucles sin límite; el tiempo de refresco se muestra real, sin barras falsas. |

## Qué **no** entra en esta spec

- Temperaturas, ventiladores, voltajes, consumo, sensores de placa, SMART/salud de discos o batería.
- WMI/CIM, PowerShell, `wmic`, `systeminfo`, `dxdiag`, herramientas externas, drivers del fabricante o administrador/UAC.
- Velocidad/ranuras de RAM vía SMBIOS/WMI, audio, periféricos USB/Bluetooth, impresoras, particiones no montadas o discos sin letra.
- Uso/temperatura/VRAM dinámica de GPU, overclocking, benchmarks, estrés o diagnósticos activos.
- CSV/informes/historial de Speccy, comparación entre equipos, edición/escritura del sistema.
- Licencia/preferencias u otras páginas.
