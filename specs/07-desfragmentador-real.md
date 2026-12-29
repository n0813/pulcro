# SPEC 07 — Desfragmentador real (unidades locales + Optimizar unidades)

> **Estado:** Aprobado
> **Depende de:** SPEC 06
> **Fecha:** 2026-12-26
> **Objetivo:** Sustituir las unidades, el mapa de bloques y la fragmentación simulados por un inventario real de unidades locales en solo lectura (Win32), detección real de SSD/HDD/extraíble/óptica, bus y compatibilidad TRIM, exportación CSV e integración con «Optimizar unidades» de Windows; sin desfragmentar, ejecutar TRIM ni usar administrador/UAC desde la app.

## Por qué existe esta spec

La página Desfragmentador usa 3 unidades ficticias (`mock_drives()`), un mapa de 480 bloques generado con un PRNG, porcentajes de fragmentación inventados y botones «Desfragmentar»/TRIM que solo animan progreso en memoria. No lee ninguna unidad real.

Esta spec convierte la página en funcionalidad real **solo de nivel usuario**. La app enumerará las unidades locales reales con APIs Win32 de solo lectura, mostrará capacidad, espacio usado/libre, etiqueta, sistema de archivos, tipo de medio, bus y compatibilidad TRIM, exportará un informe CSV y abrirá «Optimizar unidades» de Windows (`dfrgui.exe`) para que el usuario analice, desfragmente u optimice con TRIM desde la herramienta oficial. La app **nunca** desfragmenta, ejecuta TRIM, analiza fragmentación ni eleva privilegios.

Windows bloquea el análisis/desfragmentación/TRIM sin administrador (`defrag.exe /A` devuelve privilegios insuficientes, `0x89000024`), pero la lectura de volúmenes y propiedades de almacenamiento sí funciona sin elevación (comprobado en este equipo: `C:` SSD NVMe con TRIM y `D:` unidad extraíble USB).

Modifica el invariante de `AGENTS.md`: pasan a ser reales **Limpieza personalizada**, **Limpiador de registro (HKCU con backup obligatorio)**, **Rendimiento (inicio/segundo plano/energía)**, **Controladores (solo lectura + detección WUA + CSV)**, **Software (solo lectura + detección winget + CSV)** y **Desfragmentador (inventario real de unidades + Optimizar unidades + CSV)**. Recuperación, Speccy y licencia siguen mock.

## Alcance

**Incluido:**

- Nuevo motor `src/storage_engine.rs` separado de GPUI con:
  - Backend inyectable `VolumeOps`; implementación real `Win32VolumeOps` (solo lectura) en producción y `FakeVolumeOps` en pruebas.
  - `StorageRoots { report_dir }`: producción en `%LOCALAPPDATA%\CCleanerPlus\storage-reports`; pruebas con directorio temporal.
- **Inventario real de unidades locales (solo lectura):**
  - Enumerar letras con `GetLogicalDriveStringsW` y clasificar con `GetDriveTypeW`; se incluyen `DRIVE_FIXED`, `DRIVE_REMOVABLE` y `DRIVE_CDROM` con medio presente; se omiten unidades de red (`DRIVE_REMOTE`), raíces inexistentes y unidades sin medio.
  - Leer etiqueta y sistema de archivos con `GetVolumeInformationW`, y capacidad total, libre y disponible con `GetDiskFreeSpaceExW`; `usado = total - libre` (saturación a 0 si los datos no cuadran).
  - Consultar propiedades reales del dispositivo abriendo `\\.\X:` con `CreateFileW` (acceso 0, `FILE_SHARE_READ | FILE_SHARE_WRITE`, `OPEN_EXISTING`, `FILE_ATTRIBUTE_NORMAL`) y `DeviceIoControl(IOCTL_STORAGE_QUERY_PROPERTY)`:
    - `StorageDeviceProperty` (`PropertyStandardQuery`) → `STORAGE_DEVICE_DESCRIPTOR.BusType` para mostrar el bus real (NVMe, SATA, USB, ATA, SAS, RAID, Virtual, etc.).
    - `StorageDeviceSeekPenaltyProperty` → `DEVICE_SEEK_PENALTY_DESCRIPTOR.IncursSeekPenalty`: `false` = SSD, `true` = HDD para unidades fijas.
    - `StorageDeviceTrimProperty` → `DEVICE_TRIM_DESCRIPTOR.TrimEnabled` para saber si TRIM está habilitado.
  - Cerrar siempre el handle de la unidad (`CloseHandle` en guard RAII). Si falla la apertura o una consulta IOCTL de una unidad concreta, sus propiedades quedan en `None` y la unidad sigue listándose; una unidad ilegible no aborta el resto. Si falla la enumeración completa se devuelve error visible.
  - Clasificación honesta (`VolumeKind`): `DRIVE_REMOVABLE` → `Removable`; `DRIVE_CDROM` → `Optical`; `DRIVE_FIXED` con `seek_penalty == Some(false)` → `Ssd`; con `Some(true)` → `Hdd`; sin dato → `Unknown`. No se adivina por letra ni por tamaño.
  - Bus legible (`bus: Option<String>`) desde `BusType`: NVMe, SATA, USB, ATA, ATAPI, SCSI, SAS, RAID, SD, MMC, UFS, Virtual, Storage Spaces, etc.; desconocido/ausente → `None` («No disponible»).
  - Etiqueta vacía/ausente y sistema de archivos ausente quedan en `None`; la UI muestra «Sin etiqueta» y «No disponible». El CSV deja esos campos vacíos.
  - `id = letra` (p. ej. `C:`), `root = C:\`, `letter = C:`; lista ordenada por letra. Sin duplicar ni inventar unidades.
- **Acciones reales de nivel usuario:**
  - **Exportar informe CSV:** escribe en `report_dir` un CSV UTF-8 con BOM `unidades-AAAAMMDD-HHMMSS.csv` con cabecera y una fila por unidad (unidad, etiqueta, sistema de archivos, tipo, bus, capacidad bytes, usado bytes, libre bytes, porcentaje usado, TRIM compatible); escape RFC 4180 para comas, comillas y saltos de línea; verifica la escritura y devuelve la ruta para mostrarla en UI/toast. Si `%LOCALAPPDATA%` no se resolvió o falla la escritura, devuelve error visible sin fingir éxito.
  - **Abrir Optimizar unidades:** lanza `dfrgui.exe` con `ShellExecuteW` (acción explícita del usuario; Windows puede solicitar administrador en su propia ventana). Si el lanzamiento falla, muestra toast/estado de error.
  - **Prohibido** desfragmentar, ejecutar TRIM, analizar fragmentación o elevar desde la app: no se usa `defrag.exe`, `Optimize-Volume`, `fsutil`, `IOCTL_STORAGE_MANAGE_DATA_SET_ATTRIBUTES`, `FSCTL_MOVE_FILE`, `DeviceIoControl` de escritura, `ShellExecuteW` con verbo `runas` ni UAC/administrador.
- **Modelo real en `src/model.rs`:** eliminar `Drive`, `DriveKind`, `DefragJob`, `mock_drives()`, `gen_blocks()`, `BLOCK_COUNT`, `last_result` y `DefragState::max_hdd_fragmentation()`; añadir `StoragePhase`, `VolumeKind`, `Volume` y `DefragState` con `volumes`, `selected`, `loaded`, `scanned_at`, `last_error`, `report_path` y `task_seq`.
- **Eliminar lo ficticio:** quitar las 3 unidades mock, el mapa de bloques, porcentajes de fragmentación inventados, barras/progreso simulado, «Desfragmentar»/«Optimizar SSD (TRIM)», textos «simulado/mock/demo/test» y `defrag_start`. No se muestran porcentajes de fragmentación ni mapas de bloques porque Windows no los expone sin administrador.
- **Carga y refresco reales:** al abrir Desfragmentador (incluido `CCLEANER_MOCK_PAGE=defrag`) y con «Actualizar» se enumeran las unidades reales en segundo plano; la UI muestra estados de carga/sin analizar/sin unidades/error y sigue siendo responsive.
- **UI real:** encabezado con conteos reales de unidades y aviso de solo lectura; tarjetas de unidades reales con letra, etiqueta, tipo, barra de uso real, espacio libre/total y porcentaje; panel de detalle con capacidad, usado, libre, tipo, sistema de archivos, bus, TRIM (`Compatible`/`No compatible`/`No disponible`) y nota de que analizar/optimizar se hace desde Windows (puede requerir administrador); botones «Actualizar», «Exportar informe CSV» y «Abrir Optimizar unidades»; estados sin analizar, cargando, sin unidades, error y exportado.
- **Dashboard, salud y reset:**
  - La tarjeta «Almacenamiento» del dashboard usa las unidades reales cuando `defrag.loaded` (o muestra «Sin analizar» con acceso a Desfragmentador); se elimina la fila «Fragmentación máxima (HDD)».
  - `health_score` deja de restar la penalización ficticia de fragmentación; `pending_advice` deja de mostrar el aviso ficticio de fragmentación. La salud inicial es 100 y no hay avisos hasta que existan análisis/búsquedas reales; se actualizan las pruebas de modelo.
  - «Restablecer datos de la aplicación» limpia las unidades de Desfragmentador en memoria, invalida workers antiguos y no modifica discos reales; al volver a entrar se re-escanean. Textos de Configuración/toast lo aclaran.
- **Tests aislados:** el motor se prueba con `FakeVolumeOps`, helpers puros de clasificación/normalización/bus y CSV en directorio temporal; ninguna prueba automática invoca `Win32VolumeOps`, APIs de unidades del host, `defrag.exe`, `dfrgui.exe` ni `ShellExecuteW`, y ninguna modifica discos.
- **Docs/dependencias:** actualizar `AGENTS.md`, `README.md`, `.opencode/agents/spec-verifier.md`, Configuración, subtítulo de la página, dashboard y conteo de pruebas. Añadir solo las features necesarias al crate `windows` 0.62 (`Win32_System_Ioctl`, `Win32_System_IO`; el resto ya existen), sin crates nuevos.

**Fuera de alcance (para futuras specs):**

- Desfragmentar, ejecutar TRIM, analizar fragmentación, mover archivos, formatear o modificar discos/volúmenes desde la app; cualquier operación con administrador/UAC.
- Mapas de bloques, porcentajes de fragmentación, estimaciones de rendimiento o progreso de optimización inventados.
- Unidades de red, discos sin letra, particiones EFI/recuperación/ocultas, Storage Spaces/RAID avanzados, volúmenes desmontados o unidades sin medio.
- Programar optimizaciones, servicios, tareas programadas, cambios en `dfrgui`/Windows o scripts de mantenimiento.
- Recuperación, Speccy, licencia u otras páginas reales.

## Modelo de datos

Se reemplazan los tipos mock de Desfragmentador en `src/model.rs`.

```rust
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
    pub fn used_ratio(&self) -> f32;
    pub fn kind_label(&self) -> &'static str;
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
```

Reglas del motor:

```rust
pub struct StorageRoots {
    /// %LOCALAPPDATA%\CCleanerPlus\storage-reports en producción;
    /// directorio temporal en tests.
    pub report_dir: PathBuf,
}

pub trait VolumeOps: Send + Sync {
    /// Enumera unidades locales con sus datos reales (solo lectura).
    fn list_volumes(&self) -> Result<Vec<RawVolume>, String>;
}

pub struct Win32VolumeOps; // Win32 real (producción)
```

- `RawVolume` contiene los datos crudos del backend: `root`, `label`, `fs`, `drive_type` (código real de `GetDriveTypeW`), `bus_type` (código real de `BusType`), `seek_penalty`, `trim_enabled`, `total_bytes` y `free_bytes`.
- Normalización a `Volume`: deriva `letter`/`id` de `root`; recorta textos vacíos a `None`; `used_bytes = total_bytes.saturating_sub(free_bytes)`; `used_ratio() = used / total` (0 si total = 0); clasifica `kind` según `drive_type`/`seek_penalty`; traduce `bus_type` a nombre legible; ordena por letra. Un `root` inválido o vacío se omite.
- Clasificación exacta:
  - `DRIVE_REMOVABLE (2)` → `Removable`.
  - `DRIVE_CDROM (5)` → `Optical`.
  - `DRIVE_FIXED (3)` → `Ssd` si `seek_penalty == Some(false)`, `Hdd` si `Some(true)`, `Unknown` si `None`.
  - Cualquier otro código → `Unknown`.
  - `kind_label()`: `Ssd` = «SSD», `Hdd` = «HDD», `Removable` = «Unidad extraíble», `Optical` = «Unidad óptica», `Unknown` = «Tipo desconocido».
- Reglas de estado:
  - Inicial: `phase = Idle`, `loaded = false`, `volumes` vacío, `selected = 0`, `scanned_at/last_error/report_path = None`, `task_seq = 0`.
  - `storage_refresh` (al entrar en la página o pulsar «Actualizar»): si hay una operación en curso, no lanza otra; `task_seq += 1`, `phase = Loading`, `last_error = None`; worker en segundo plano llama a `Win32VolumeOps::list_volumes()` y normaliza. Al recibir un resultado válido (mismo `task_seq` y `epoch`): `volumes`, `scanned_at = Some(hora local real)`, `loaded = true`, `phase = Ready`, `last_error = None`; conserva la selección por `id` si la unidad sigue existiendo, si no `selected = 0`. Si falla: `last_error = Some(error)`, `phase = Ready`; conserva las unidades previas si las había (no las sustituye por una lista vacía falsa); si no había, `volumes` queda vacío y `loaded` sigue `false`.
  - `defrag_select(index)` (o handler equivalente): cambia `selected` solo si el índice existe y no hay carga en curso; no modifica discos.
  - `storage_export`: requiere `loaded == true`; exporta el CSV con `volumes`; en éxito `report_path = Some(ruta)` y toast con la ruta; en error no cambia `report_path` y muestra el error.
  - `storage_open_optimize_drives`: llama a `ShellExecuteW` con `dfrgui.exe`; éxito si el retorno es mayor que 32; si no, error visible.
  - Mensajes de workers antiguos, tras reset, nueva operación o al salir de la página Desfragmentador, se ignoran comprobando `task_seq` y `epoch`.
  - `reset_demo`: descarta workers en curso (sube `epoch` e invalida `task_seq`), limpia `DefragState` a `Idle` vacío y no modifica discos ni volúmenes reales.
- Salud/avisos: `health_score` no incluye componente de fragmentación; `pending_advice` no incluye Desfragmentador. La salud inicial es 100 y `pending_advice` está vacío antes de análisis/búsquedas reales; las recomendaciones de Limpieza/Registro/Controladores/Software siguen usando sus datos reales.
- CSV: cabecera fija `unidad,etiqueta,sistema_archivos,tipo,bus,capacidad_bytes,usado_bytes,libre_bytes,porcentaje_usado,trim_compatible`; campos con `,`, `"` o salto de línea entrecomillados y comillas duplicadas; `trim_compatible` = `si`/`no`/vacío; porcentaje con un decimal; UTF-8 con BOM; CRLF. El nombre del archivo usa la hora local real (`AAAAMMDD-HHMMSS`).

## Plan de implementación

1. Añadir las features `Win32_System_Ioctl` y `Win32_System_IO` al crate `windows` en `Cargo.toml` (sin crates nuevos); actualizar `AGENTS.md`/`README.md`/`.opencode/agents/spec-verifier.md` para declarar Desfragmentador real en solo lectura + Optimizar unidades y el mock restante (Recuperación, Speccy, licencia).
2. Crear `src/storage_engine.rs` con `StorageRoots`, traits `VolumeOps`, tipos crudos, clasificación (`classify_kind`, `bus_label`), normalización, helpers de fecha local y exportación CSV RFC 4180; añadir pruebas unitarias puras, con `FakeVolumeOps` y CSV en directorio temporal.
3. Implementar `Win32VolumeOps` real con APIs Win32 de solo lectura: `GetLogicalDriveStringsW`, `GetDriveTypeW`, `GetVolumeInformationW`, `GetDiskFreeSpaceExW`, handle RAII con `CreateFileW`/`CloseHandle` y `DeviceIoControl` para bus, seek penalty y TRIM; omitir red/sin medio y degradar propiedades no disponibles a `None` sin abortar.
4. Implementar `open_optimize_drives()` con `ShellExecuteW` (`dfrgui.exe`) comprobando el retorno; sin pruebas automáticas que lo invoquen.
5. Sustituir en `src/model.rs` los tipos mock de Desfragmentador (`Drive`, `DriveKind`, `DefragJob`, `mock_drives`, `gen_blocks`, `BLOCK_COUNT`, `max_hdd_fragmentation`, `last_result`) por `StoragePhase`, `VolumeKind`, `Volume` y `DefragState` reales; actualizar `AppData::initial`, `health_score`, `pending_advice` y pruebas de modelo (salud inicial 100, sin avisos iniciales, sin componente de fragmentación).
6. Conectar `src/app.rs`: `StorageMsg` y `storage_refresh` con hilo de fondo (`mpsc` + polling GPUI, `DefragState.task_seq`, `epoch`), carga automática al entrar en `Page::Defrag` y en `CCLEANER_MOCK_PAGE=defrag`, invalidación al salir de la página; `defrag_select` sobre volúmenes reales; handlers `storage_export` y `storage_open_optimize_drives`; eliminar `defrag_start` y todo progreso simulado; actualizar `reset_demo`/toasts.
7. Reescribir `src/pages/defrag.rs`: cabecera con conteos/estados reales y botones «Actualizar», «Exportar informe CSV» y «Abrir Optimizar unidades»; tarjetas reales de unidades con barra de uso; panel de detalle con capacidad/usado/libre, tipo, sistema de archivos, bus, TRIM y aviso de administrador; estados sin analizar/cargando/sin unidades/error/exportado; eliminar mapa de bloques, fragmentación, progreso y textos mock/simulados.
8. Actualizar `src/pages/dashboard.rs` (tarjeta «Almacenamiento» con volúmenes reales o placeholder «Sin analizar» enlazado a Desfragmentador; eliminar fila de fragmentación máxima; footer con Desfragmentador como real y mock restante Recuperación/Speccy/licencia), `src/pages/settings.rs` (datos, Acerca de, aviso de reset) y `src/model.rs` (títulos/subtítulos de la página).
9. Ejecutar `.\run.ps1 test --quiet`, `.\run.ps1 build`, `.\run.ps1 build --release`; smoke GUI con `CCLEANER_MOCK_PAGE=defrag` y sonda manual de solo lectura en el host (unidades reales, sin abrir dfrgui ni escribir CSV real). Actualizar docs y conteo de pruebas.

## Criterios de aceptación

- [x] `AGENTS.md`, `README.md`, `.opencode/agents/spec-verifier.md`, Configuración y textos de la página reflejan que Desfragmentador es real en solo lectura (unidades locales + abrir Optimizar unidades + CSV), que nunca desfragmenta, ejecuta TRIM ni usa administrador/UAC y que las páginas mock restantes son Recuperación, Speccy y licencia.
- [x] Al abrir Desfragmentador (incluido `CCLEANER_MOCK_PAGE=defrag`) se enumeran unidades locales reales en segundo plano con indicador de carga; no aparecen las 3 unidades mock, el mapa de bloques, porcentajes de fragmentación inventados, «Desfragmentar»/TRIM simulados ni barras de progreso ficticias.
- [x] `Win32VolumeOps` enumera letras locales con `GetLogicalDriveStringsW`/`GetDriveTypeW`, lee etiqueta/sistema de archivos con `GetVolumeInformationW` y capacidad/libre con `GetDiskFreeSpaceExW`; omite red y unidades sin medio; cierra siempre los handles y una unidad ilegible no aborta el resto.
- [x] Las consultas `DeviceIoControl(IOCTL_STORAGE_QUERY_PROPERTY)` leen el bus real, el seek penalty (SSD vs HDD) y TRIM; si una consulta no está soportada o falla, el campo queda en `None` sin inventar valores; la clasificación `Ssd`/`Hdd`/`Removable`/`Optical`/`Unknown` sigue exactamente las reglas de la spec.
- [x] La normalización calcula `usado = total - libre` con saturación, `used_ratio` seguro (0 si total=0), etiqueta/fs vacíos como `None` («Sin etiqueta»/«No disponible» en UI), bus legible o `None`, IDs/letras reales, orden por letra y omisión de raíces inválidas; no se añaden ni duplican unidades.
- [x] «Actualizar» relanza la enumeración en segundo plano, actualiza `scanned_at` real y conserva la unidad seleccionada por ID si sigue existiendo; si falla la enumeración muestra el error sin sustituir las unidades previas por una lista vacía falsa.
- [x] «Exportar informe CSV» crea un CSV UTF-8 con BOM en `report_dir` (`%LOCALAPPDATA%\CCleanerPlus\storage-reports` en producción) con las columnas de la spec, escape RFC 4180 correcto y la ruta mostrada en UI/toast; un fallo de escritura o de resolución de `%LOCALAPPDATA%` se comunica como error sin fingir éxito.
- [x] «Abrir Optimizar unidades» lanza `dfrgui.exe` mediante `ShellExecuteW`; si el lanzamiento falla se muestra error en toast/estado.
- [x] La UI muestra los estados sin analizar, cargando, sin unidades, error y exportado; los botones se deshabilitan correctamente durante operaciones y el aviso de que analizar/optimizar se hace en Windows y puede requerir administrador es visible.
- [x] Ninguna ruta de código desfragmenta, ejecuta TRIM, analiza fragmentación ni eleva privilegios: no se usan `defrag.exe`, `Optimize-Volume`, `fsutil`, `FSCTL_MOVE_FILE`, `IOCTL_STORAGE_MANAGE_DATA_SET_ATTRIBUTES`, `runas`/UAC ni escrituras de disco; solo consultas de lectura y `ShellExecuteW` a `dfrgui.exe`.
- [x] `DefragState` real (`phase`, `volumes`, `selected`, `loaded`, `scanned_at`, `last_error`, `report_path`, `task_seq`) funciona; se eliminaron `Drive`, `DriveKind`, `DefragJob`, `mock_drives`, `gen_blocks`, `BLOCK_COUNT`, `max_hdd_fragmentation`, `last_result`, `defrag_start` y cualquier texto mock/simulado/demo/test del apartado.
- [x] La salud y `pending_advice` ya no usan fragmentación ficticia: salud inicial 100 y sin avisos antes de análisis/búsquedas reales; la tarjeta «Almacenamiento» del dashboard usa unidades reales cuando están cargadas o un placeholder honesto «Sin analizar», sin fila de «Fragmentación máxima (HDD)».
- [x] Los workers de enumeración usan hilo de fondo con `mpsc`, `task_seq` y `epoch`; mensajes antiguos tras refrescar, resetear o cambiar de página no pisan el estado actual.
- [x] «Restablecer datos de la aplicación» limpia Desfragmentador a `Idle` sin unidades, ignora workers antiguos y no modifica discos; al volver a entrar se re-escanea; Configuración/toast lo aclaran.
- [x] Todas las pruebas automáticas de Desfragmentador usan `FakeVolumeOps`, funciones puras y un directorio temporal; ninguna invoca `Win32VolumeOps`, APIs de unidades del host, `dfrgui.exe` ni `ShellExecuteW`, y cubren clasificación, bus, normalización, errores, CSV y estado de modelo.
- [x] `.\run.ps1 test --quiet` pasa con las pruebas nuevas/actualizadas y `.\run.ps1 build`/`.\run.ps1 build --release` compilan sin errores ni warnings.
- [x] No se añaden crates nuevos; solo las features necesarias de `windows` 0.62; no se escribe en HKLM/servicios/discos ni se programa ninguna tarea.

## Decisiones

- **Sí:** inventario real de unidades locales en solo lectura con APIs Win32. Da datos reales (capacidad, uso, etiqueta, FS, bus, SSD/HDD, TRIM) sin administrador y sin inventar nada.
- **Sí:** usar `DeviceIoControl(IOCTL_STORAGE_QUERY_PROPERTY)` para bus, seek penalty y TRIM. Comprobado en este equipo: `C:` SSD NVMe con TRIM y `D:` extraíble USB, sin elevación.
- **Sí:** la app no desfragmenta, no ejecuta TRIM ni analiza fragmentación. Windows bloquea esas operaciones sin administrador (`defrag.exe /A` falla con `0x89000024`); se delega en «Optimizar unidades» (`dfrgui.exe`) mediante acción explícita del usuario, que puede solicitar administrador en su propia ventana.
- **Sí:** eliminar porcentajes de fragmentación y mapas de bloques en vez de fabricarlos. Sin una fuente real accesible sin administrador no se debe inventar una cifra ni un mapa.
- **Sí:** exportar CSV real a `%LOCALAPPDATA%\CCleanerPlus\storage-reports` y mostrar la ruta; coherente con Controladores y Software.
- **Sí:** incluir unidades fijas, extraíbles y ópticas con medio; omitir red y discos sin letra. Evita bloqueos de red y particiones de sistema sin letra que no son gestionables por el usuario.
- **Sí:** propiedades IOCTL no disponibles como `None`/«Tipo desconocido»/«No disponible», en lugar de adivinar SSD/HDD por tamaño o letra.
- **Sí:** quitar la penalización y el aviso de fragmentación de salud/dashboard; la salud inicial pasa a 100 hasta que existan análisis reales. El dashboard muestra unidades reales o «Sin analizar».
- **Sí:** `reset_demo` limpia solo estado en memoria; no modifica discos reales.
- **No:** desfragmentar/TRIM/analizar con UAC, mapas de bloques, fragmentación inventada, unidades de red, discos sin letra, formatear, servicios o tareas programadas.

## Riesgos

| Riesgo | Mitigación |
| --- | --- |
| Desfragmentar/TRIM requiere administrador y la app podría aparentar hacerlo. | Prohibido llamar a `defrag.exe`/IOCTL de escritura/elevar; la UI explica que solo lee y abre `dfrgui.exe`; el botón «Optimizar unidades» es una acción explícita del usuario. |
| IOCTL de bus/seek/TRIM no soportado en algunas unidades (USB/ópticas). | Cada consulta es independiente y falla a `None`; la unidad se lista con `Removable`/`Optical`/`Unknown` y «No disponible»; nunca se adivina el tipo. |
| Handle de volumen inválido o acceso denegado en una unidad. | Handle RAII con `CloseHandle`; fallo por unidad deja solo sus propiedades opcionales en `None` y continúa con las demás; error global solo si falla la enumeración. |
| Unidad extraíble o CD sin medio bloquea o falla. | Se omiten raíces sin medio (`DRIVE_CDROM`/extraíbles no listos) y se omiten unidades de red; no se fuerzan lecturas. |
| CSV corrupto con etiquetas con comas, comillas o saltos de línea. | Escape RFC 4180 probado con esos casos; BOM UTF-8; escritura verificada; error visible. |
| Workers antiguos pisan estado tras refrescar, resetear o salir. | `task_seq`/`epoch` y invalidación al salir de la página; comprobación en cada mensaje. |
| Tests tocan unidades reales del host o abren dfrgui. | `FakeVolumeOps` y helpers puros; CSV en directorio temporal; prohibido `Win32VolumeOps`/`ShellExecuteW`/APIs de disco en tests; sonda real solo manual y de lectura. |
| Cambio de salud rompe pruebas existentes. | Eliminar el componente ficticio de fragmentación, actualizar rango esperado a 100 y pruebas de limpieza/avisos; añadir prueba de que Desfragmentador no penaliza ni genera avisos. |
| Dashboard muestra unidades mock o «Sin analizar» confuso. | Tarjeta de almacenamiento lee `defrag.volumes` reales; si no está cargado muestra placeholder honesto con acceso a Desfragmentador; sin fila de fragmentación. |
| Nombres de bus/estados desconocidos o letras cambiantes. | Mapas explícitos con fallback `None`; selección por `id`/letra; orden por letra; sin inventar unidades. |

## Qué **no** entra en esta spec

- Desfragmentar, ejecutar TRIM, analizar fragmentación, mover archivos, formatear o modificar discos desde la app; administrador/UAC; `defrag.exe`/`Optimize-Volume`/`fsutil`.
- Mapas de bloques, porcentajes de fragmentación, progreso de optimización o estimaciones de rendimiento.
- Unidades de red, discos sin letra, particiones EFI/recuperación/ocultas, Storage Spaces/RAID avanzados, volúmenes desmontados o unidades sin medio.
- Programación de optimizaciones, servicios, tareas programadas o cambios en `dfrgui`/Windows.
- Recuperación, Speccy, licencia u otras páginas reales.
