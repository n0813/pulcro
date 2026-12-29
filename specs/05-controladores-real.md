# SPEC 05 — Controladores real (solo lectura + Windows Update)

> **Estado:** Aprobado
> **Depende de:** SPEC 04
> **Fecha:** 2026-12-26
> **Objetivo:** Sustituir el actualizador simulado de Controladores por un inventario real de dispositivos y controladores (SetupAPI, solo lectura), detección real de actualizaciones de controladores en Windows Update (solo consulta), exportación CSV e integración con Windows Update y el Administrador de dispositivos; sin instalar controladores ni usar administrador/UAC.

## Por qué existe esta spec

La página Controladores usa 10 controladores ficticios (`mock_drivers()`), versiones/tamaños inventados y botones «Actualizar» que solo cambian un `bool` en memoria. No lee el hardware real ni Windows Update.

Esta spec convierte la página en funcionalidad real **solo de nivel usuario**. La app enumerará los dispositivos/controladores presentes con SetupAPI, consultará Windows Update Agent (WUA) para detectar actualizaciones de controladores disponibles, permitirá exportar un informe CSV real y abrirá las herramientas oficiales de Windows (Windows Update y Administrador de dispositivos) para que el usuario decida e instale allí. La app **nunca** descarga, instala, elimina ni modifica controladores.

Modifica el invariante de `AGENTS.md`: pasan a ser reales **Limpieza personalizada**, **Limpiador de registro (HKCU con backup obligatorio)**, **Rendimiento (inicio/segundo plano/energía)** y **Controladores (solo lectura + detección WUA + informe CSV)**. Software, Desfragmentador, Recuperación, Speccy y licencia siguen mock.

## Alcance

**Incluido:**

- Nuevo motor `src/driver_engine.rs` separado de GPUI con:
  - Backends inyectables `DeviceOps` y `UpdateOps`; implementaciones reales `Win32DeviceOps` (SetupAPI) y `Win32UpdateOps` (Windows Update Agent) solo para producción, y dobles (`FakeDeviceOps`/`FakeUpdateOps`) para pruebas.
  - `DriverRoots { report_dir }` con producción en `%LOCALAPPDATA%\CCleanerPlus\driver-reports` e inyección de directorio temporal en tests.
- **Inventario real de dispositivos y controladores (solo lectura):**
  - Enumerar los dispositivos presentes con `SetupDiGetClassDevsW` (`DIGCF_PRESENT | DIGCF_ALLCLASSES`), `SetupDiEnumDeviceInfo`, `SetupDiGetDeviceInstanceIdW`, `SetupDiGetDevicePropertyW` y `SetupDiGetDeviceRegistryPropertyW`; liberar siempre el `HDEVINFO` con `SetupDiDestroyDeviceInfoList` (guard RAII).
  - Datos reales por dispositivo: nombre (fallback a descripción y, si falta, al ID de instancia), fabricante, clase Windows, versión del controlador, fecha del controlador, proveedor del controlador, INF, ID de instancia estable, hardware IDs y código de problema (`DEVPKEY_Device_ProblemCode`; 0/ausente = correcto).
  - Propiedades opcionales: si falta una propiedad concreta se muestra «No disponible» sin abortar el resto; si falla la enumeración completa se devuelve error visible.
  - Categorías reales derivadas de la clase Windows (Gráficos, Red, Audio, Bluetooth, Entrada, USB, Almacenamiento, Sistema, Monitor, Impresión, Cámara, Energía, Procesador, Firmware, Otros), reutilizando iconos/colores por categoría.
  - Estado real por dispositivo: «Correcto» o «Problema (código N)» cuando hay código de problema real.
  - Lista de dispositivos ordenada por gravedad (problema > actualización disponible > nombre), sin truncar ni inventar entradas.
- **Detección real de actualizaciones en Windows Update (solo consulta):**
  - Consultar WUA mediante COM (`CoInitializeEx` en el hilo worker, `CoCreateInstance` de `UpdateSession`, `CreateUpdateSearcher`, `Online = true`, ámbito `Machine`, `Search("IsInstalled=0 and Type='Driver'")`), comprobando `ResultCode`.
  - Leer por actualización: título, proveedor, clase de controlador, hardware ID (`DriverHardwareID`), modelo, fecha y tamaño máximo de descarga (si está disponible); ID estable a partir de la identidad de la actualización.
  - Correlacionar actualizaciones con dispositivos por hardware ID normalizado (mayúsculas, comparación por prefijo/segmento `VID`/`PID`/`VEN`/`DEV`); marcar `update_available` solo en coincidencias reales y guardar `matched_device`.
  - Las actualizaciones sin dispositivo asociado (p. ej. firmware UEFI o paquetes que WUA no vincula a un dispositivo presente) se muestran en la lista de actualizaciones con la etiqueta «Sin dispositivo asociado», sin forzar coincidencia por nombre.
  - **Prohibido** descargar o instalar: nunca se usan `IUpdateDownloader`, `IUpdateInstaller`, `pnputil`, `devcon` ni escritura en DriverStore/HKLM/servicios. «Buscar actualizaciones» solo consulta.
  - Errores honestos: sin red, servicio Windows Update deshabilitado, timeout o `ResultCode` distinto de éxito se muestran como error de búsqueda; nunca se marcan actualizaciones ni «Todo al día» sin una consulta correcta.
- **Acciones reales de nivel usuario:**
  - **Exportar informe CSV:** escribe en `report_dir` un CSV UTF-8 (con BOM) `controladores-AAAAMMDD-HHMMSS.csv` con cabecera y filas de todos los dispositivos más las actualizaciones WUA no asociadas (columna `tipo` = `dispositivo`/`actualizacion`), escape RFC 4180 para comas, comillas y saltos de línea, y verifica la escritura; devuelve la ruta para mostrarla en UI/toast.
  - **Abrir Windows Update:** lanza `ms-settings:windowsupdate` con `ShellExecuteW` (acción del usuario; la instalación se hace en Windows, no en la app).
  - **Abrir Administrador de dispositivos:** lanza `devmgmt.msc` con `ShellExecuteW`.
  - Si `ShellExecuteW` falla o la escritura CSV falla, se muestra error en toast/estado y no se finge éxito.
- **Modelo real en `src/model.rs`:** sustituir `Driver`, `DriversState` y `mock_drivers()` por `DriversPhase`, `DriverDevice`, `DriverUpdate`, `DriversState` con `devices`, `updates`, `loaded`, `scanned_at`, `checked_at`, `last_error`, `update_error`, `report_path` y `task_seq`. `UpdateJob` se conserva solo para Software (mock).
- **Carga y refresco reales:** al abrir Controladores (incluido `CCLEANER_MOCK_PAGE=drivers`) y con «Actualizar» se enumeran dispositivos reales en segundo plano; «Buscar actualizaciones» consulta WUA en segundo plano; la UI muestra estados de carga/búsqueda/error y sigue siendo responsive.
- **UI real:** encabezado con conteos reales (dispositivos, problemas, actualizaciones) y fechas reales de último análisis/consulta; lista real con categoría, fabricante, versión, fecha, proveedor/INF, estado y badge de actualización disponible; sección de actualizaciones WUA con aviso de que la instalación se hace desde Windows Update y requiere administrador; botones «Actualizar», «Buscar actualizaciones», «Exportar informe», «Abrir Windows Update» y «Abrir Administrador de dispositivos»; estados sin analizar, cargando, sin dispositivos, sin actualizaciones, error de análisis, error de búsqueda y exportado.
- **Eliminar lo ficticio:** quitar `mock_drivers`, `Driver`, `DriversState` mock, «Actualizar todo», «Actualizar» por fila, barras de progreso de instalación, `latest`/`size_mb` inventados, «Todo al día» sin consulta y la actividad inicial ficticia «3 controladores actualizados correctamente». El badge lateral, dashboard, salud y `pending_advice` usan problemas/actualizaciones reales (0 antes de analizar/buscar).
- **Reset:** «Restablecer datos de la aplicación» limpia el estado de Controladores en memoria, ignora/cancela workers antiguos y no desinstala ni modifica controladores reales; al volver a entrar se re-escanea. Textos de Configuración/toast lo aclaran.
- **Tests aislados:** el motor se prueba con `FakeDeviceOps`/`FakeUpdateOps`, fechas/hardware IDs/CSV puros y un directorio temporal; ninguna prueba automática invoca SetupAPI, WUA ni `ShellExecuteW` reales ni instala/desinstala nada.
- **Docs/dependencias:** actualizar `AGENTS.md`, `README.md`, `.opencode/agents/spec-verifier.md`, Configuración, cabecera y pruebas; añadir solo las features necesarias al crate `windows` 0.62 (`Win32_Devices_DeviceAndDriverInstallation`, `Win32_Devices_Properties`, `Win32_System_UpdateAgent` y auxiliares como `Win32_System_SystemInformation`/`Win32_System_Variant` si el compilador las exige), sin crates nuevos.

**Fuera de alcance (para futuras specs):**

- Descargar, instalar, actualizar, revertir o desinstalar controladores/firmware desde la app; cualquier operación con administrador/UAC.
- Escribir en DriverStore, `HKLM`, servicios, tareas programadas o claves de Windows Update; modificar ajustes de Windows Update.
- Instalación silenciosa o «Actualizar todo»; descarga desde webs de fabricantes; autenticidad de fabricante en línea.
- Agrupar por INF, filtros, búsqueda, historial persistente, programación o comparación de versiones más allá de lo que devuelve WUA.
- Medir rendimiento, temperatura o salud de hardware; otras páginas reales.
- Escanear dispositivos ausentes/no presentes o cambiar la vista de 32/64 bits.

## Modelo de datos

Se reemplazan los tipos mock de Controladores en `src/model.rs`.

```rust
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DriversPhase {
    Idle,
    Loading,
    Ready,
    SearchingUpdates,
}

#[derive(Clone)]
pub struct DriverDevice {
    /// ID de instancia real (estable entre recargas).
    pub id: String,
    pub name: String,
    pub manufacturer: Option<String>,
    /// Categoría en español derivada de la clase Windows.
    pub category: &'static str,
    pub class_name: String,
    pub version: Option<String>,
    /// Fecha real formateada (dd mmm aaaa); None si no está disponible.
    pub date: Option<String>,
    pub driver_provider: Option<String>,
    pub inf: Option<String>,
    /// Código de problema real; None si 0 o ausente.
    pub problem_code: Option<u32>,
    pub hardware_ids: Vec<String>,
    pub update_available: bool,
}

#[derive(Clone)]
pub struct DriverUpdate {
    pub id: String,
    pub title: String,
    pub provider: Option<String>,
    pub driver_class: Option<String>,
    pub hardware_id: Option<String>,
    pub model: Option<String>,
    /// Tamaño máximo de descarga real en bytes; None si WUA no lo da.
    pub size_bytes: Option<u64>,
    pub date: Option<String>,
    /// ID de instancia del dispositivo correlacionado; None si no hay coincidencia.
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
    pub fn problem_count(&self) -> usize;
    pub fn update_count(&self) -> usize;
    pub fn issue_count(&self) -> usize;
}
```

Reglas del motor:

```rust
pub struct DriverRoots {
    /// %LOCALAPPDATA%\CCleanerPlus\driver-reports en producción;
    /// directorio temporal en tests.
    pub report_dir: PathBuf,
}

pub trait DeviceOps: Send + Sync {
    /// Enumera dispositivos presentes con sus datos reales.
    fn list_devices(&self) -> Result<Vec<RawDevice>, String>;
}

pub trait UpdateOps: Send + Sync {
    /// Consulta WUA ("IsInstalled=0 and Type='Driver'"); nunca descarga ni instala.
    fn search_driver_updates(&self) -> Result<Vec<RawUpdate>, String>;
}

pub struct Win32DeviceOps; // SetupAPI real (producción)
pub struct Win32UpdateOps; // Windows Update Agent real (producción)
```

- `RawDevice`/`RawUpdate` son los datos crudos del backend (texto y fechas sin formatear); el motor normaliza a `DriverDevice`/`DriverUpdate`: categoría por clase Windows, nombre con fallbacks, fecha FILETIME/OLE `VARIANT` → `dd mmm aaaa`, problema 0 → `None`, hardware IDs recortados y sin vacíos, tamaño `> 0` como `Some`.
- `DriverRoots::production()` resuelve `%LOCALAPPDATA%`; si no existe variable de entorno, devuelve error al exportar (no pánico).
- `match_updates(devices: &mut [DriverDevice], updates: &mut [DriverUpdate])`: limpia primero `update_available`/`matched_device`, normaliza hardware IDs (mayúsculas, sin espacios) y busca coincidencia real por segmento/prefijo; una actualización solo se asocia al primer dispositivo compatible. Las de clase `Firmware` o con hardware ID UEFI no se asocian a dispositivos enumerados. Función pura y testeable.
- Reglas de estado:
  - Inicial: `phase = Idle`, `loaded = false`, listas vacías, `scanned_at/checked_at/report_path/errores = None`, `task_seq = 0`.
  - `drivers_refresh` (al entrar en la página o pulsar «Actualizar»): si hay una operación en curso, no lanza otra; `task_seq += 1`, `phase = Loading`, `last_error = None`; worker en segundo plano llama a `Win32DeviceOps::list_devices()` y normaliza. Al recibir un resultado válido (mismo `task_seq` y `epoch`): `devices`, `scanned_at = Some(hora local real)`, `loaded = true`, `phase = Ready`; conserva `updates`/`checked_at` y vuelve a correlacionar. Si falla: `last_error = Some(error)`, `phase = Ready`; conserva los dispositivos previos si los había (no los sustituye por una lista vacía falsa); si no había, `devices` queda vacío y `loaded` sigue `false`.
  - `drivers_search_updates`: requiere `loaded == true` y `phase != Loading/SearchingUpdates`; `task_seq += 1`, `phase = SearchingUpdates`, `update_error = None`; worker en segundo plano llama a `Win32UpdateOps::search_driver_updates()`. Al recibir resultado válido: `updates`, `checked_at = Some(hora local real)`, `update_error = None`, `phase = Ready`, correlación actualizada. Si falla: `update_error = Some(error)`, `phase = Ready`; conserva la lista y `checked_at` anteriores. No se marca «Todo al día» si `checked_at` es `None` o si la última búsqueda falló.
  - `drivers_export`: requiere `loaded == true`; escribe el CSV con `devices` y las actualizaciones actuales; en éxito `report_path = Some(ruta)` y toast con la ruta; en error no cambia `report_path` y muestra el error.
  - `drivers_open_windows_update` / `drivers_open_device_manager`: llaman a `ShellExecuteW` con `ms-settings:windowsupdate` / `devmgmt.msc`; éxito si el retorno es mayor que 32; si no, error visible.
  - Mensajes de workers antiguos, tras reset o nueva operación, se ignoran comprobando `task_seq` y `epoch`.
  - `reset_demo`: descarta workers en curso (sube `epoch` e invalida `task_seq`), limpia `DriversState` a `Idle` vacío y no modifica dispositivos ni controladores reales.
- Salud/avisos: `problem_count` = dispositivos con `problem_code.is_some()`; `update_count` = `updates.len()`; `issue_count` = suma. `health_score` resta `(problem_count * 0.8 + update_count * 0.4).min(4.0)` (0 antes de analizar/buscar; sin los 5 desactualizados mock). `pending_advice` sugiere Controladores solo si hay problemas o actualizaciones reales, con conteos reales; el badge lateral usa `issue_count()`.
- CSV: cabecera fija y columnas legibles en español; los campos con `,`, `"` o salto de línea se entrecomillan y duplican comillas; las actualizaciones ya asociadas se reflejan en las columnas de su dispositivo y las no asociadas se añaden como filas `tipo=actualizacion`; UTF-8 con BOM. El nombre del archivo usa la hora local real (`AAAAMMDD-HHMMSS`).

## Plan de implementación

1. Añadir las features `Win32_Devices_DeviceAndDriverInstallation`, `Win32_Devices_Properties`, `Win32_System_UpdateAgent` (y `Win32_System_SystemInformation`/`Win32_System_Variant` si son necesarias) al crate `windows` en `Cargo.toml`; actualizar `AGENTS.md`/`README.md` y el conteo de pruebas. Verificar `.\run.ps1 build` y `.\run.ps1 test`.
2. Crear `src/driver_engine.rs` con `DriverRoots`, traits `DeviceOps`/`UpdateOps`, tipos crudos, normalización (`category_for_class`, fecha FILETIME/OLE → `dd mmm aaaa`, hardware IDs), correlación pura y exportación CSV con escape RFC 4180; añadir pruebas unitarias puras y de CSV en directorio temporal.
3. Implementar `Win32DeviceOps` real con SetupAPI y guard RAII del `HDEVINFO`: enumeración de dispositivos presentes, lectura de propiedades reales con fallbacks, hardware IDs y código de problema; documentar que las propiedades ausentes no abortan la enumeración.
4. Implementar `Win32UpdateOps` real con WUA: inicialización COM en el worker, creación de sesión/searcador, búsqueda online de drivers instalables no instalados, comprobación de `ResultCode` y lectura de campos reales; sin descargar ni instalar.
5. Implementar `open_windows_update()` y `open_device_manager()` con `ShellExecuteW`, comprobando el retorno; sin pruebas automáticas que los invoquen.
6. Sustituir en `src/model.rs` los tipos mock de Controladores (`Driver`, `DriversState` mock, `mock_drivers()`) por los tipos reales; actualizar `AppData::initial` (estado vacío y sin actividad ficticia de controladores), `health_score`, `pending_advice`, `reset_demo` y pruebas de modelo; ajustar el rango de salud inicial y `UpdateJob` solo para Software.
7. Conectar `src/app.rs`: `drivers_refresh`/`drivers_search_updates` con worker en segundo plano (`mpsc` + polling GPUI, `DriversState.task_seq`, `epoch`), carga automática al entrar en `Page::Drivers` y en `CCLEANER_MOCK_PAGE=drivers`; handlers `drivers_export`, `drivers_open_windows_update`, `drivers_open_device_manager`; eliminar `drivers_update`, `drivers_update_all` y `drivers_update_one`; actualizar `nav_badge`, actividad/toasts y `reset_demo`.
8. Reescribir `src/pages/drivers.rs`: cabecera con conteos/fechas reales y estados de carga/error; botones reales; lista de dispositivos con scroll y badges reales (problema/correcto/actualización); sección de actualizaciones WUA con aviso de instalación en Windows Update y estados sin buscar/sin resultados/error; footer de modo solo lectura; eliminar toda referencia a mock, «Actualizar todo», progreso de instalación y «Todo al día» sin consulta.
9. Actualizar `src/pages/dashboard.rs` (tile de actualizaciones con `update_count()` real de Controladores y software mock), `src/pages/settings.rs`, `src/app.rs` (cabecera «4 módulos reales»), `README.md`, `AGENTS.md`, `.opencode/agents/spec-verifier.md`; ejecutar `.\run.ps1 test --quiet`, `.\run.ps1 build`, `.\run.ps1 build --release`; smoke GUI con `CCLEANER_MOCK_PAGE=drivers` y sonda manual de solo lectura en el host (enumeración real + búsqueda WUA) sin instalar nada.

## Criterios de aceptación

- [x] `AGENTS.md`, `README.md`, `.opencode/agents/spec-verifier.md`, Configuración y cabecera reflejan que Controladores es real en solo lectura (SetupAPI + detección WUA + CSV + abrir Windows Update/Administrador de dispositivos), que nunca instala drivers y que el resto de módulos sigue mock.
- [x] Al abrir Controladores (incluido `CCLEANER_MOCK_PAGE=drivers`) se enumeran dispositivos reales en segundo plano con indicador de carga; no aparecen los 10 controladores mock, versiones/tamaños inventados ni «Actualizar todo».
- [x] `Win32DeviceOps` enumera dispositivos presentes reales con nombre, fabricante, clase, versión, fecha, proveedor, INF, ID de instancia, hardware IDs y código de problema; las propiedades ausentes se muestran como «No disponible» sin abortar el resto y el `HDEVINFO` se libera siempre.
- [x] Las categorías/iconos se derivan de la clase Windows real (incluida «Otros» para clases desconocidas) y el estado muestra «Correcto» o «Problema (código N)」 solo según el código real; la lista se ordena por gravedad y nombre.
- [x] «Actualizar» relanza la enumeración en segundo plano, actualiza `scanned_at` real y conserva/re-correlaciona las actualizaciones ya detectadas; si la enumeración falla se muestra el error sin sustituir dispositivos previos por una lista vacía falsa.
- [x] «Buscar actualizaciones» consulta realmente WUA con `IsInstalled=0 and Type='Driver'` y muestra título, proveedor, clase, hardware ID, modelo, tamaño (si existe) y fecha reales; si falla o no hay resultados se muestra un estado honesto y nunca «Todo al día» sin una consulta correcta.
- [x] La correlación WUA ↔ dispositivo usa hardware ID normalizado y marca `update_available`/`matched_device` solo en coincidencias reales; las actualizaciones sin coincidencia (p. ej. firmware) se listan como «Sin dispositivo asociado» sin emparejarse por nombre.
- [x] Ninguna ruta de código descarga o instala controladores: no se usan `IUpdateDownloader`, `IUpdateInstaller`, `pnputil`, `devcon` ni escrituras en DriverStore/HKLM/servicios; no se requiere administrador/UAC.
- [x] «Exportar informe» crea un CSV UTF-8 con BOM en `report_dir` (`%LOCALAPPDATA%\CCleanerPlus\driver-reports` en producción) con dispositivos y actualizaciones no asociadas, escape correcto de comas/comillas/saltos de línea, y muestra la ruta; un fallo de escritura se comunica como error sin fingir éxito.
- [x] «Abrir Windows Update» lanza `ms-settings:windowsupdate` y «Abrir Administrador de dispositivos» lanza `devmgmt.msc` mediante `ShellExecuteW`; si el lanzamiento falla se muestra error en toast/estado.
- [x] La UI muestra los estados sin analizar, cargando, sin dispositivos, sin actualizaciones, error de análisis, error de búsqueda y exportado; los botones se deshabilitan correctamente durante operaciones y el aviso de que la instalación se hace en Windows Update y requiere administrador es visible.
- [x] `DriversState` real, `problem_count`, `update_count` e `issue_count` funcionan; la salud, `pending_advice`, badge lateral y tile del dashboard usan conteos reales (0 antes de analizar/buscar), no los 5 desactualizados mock, y se eliminó la actividad ficticia de controladores.
- [x] Los workers de análisis/búsqueda usan hilo de fondo con `mpsc`, `task_seq` y `epoch`; mensajes antiguos tras refrescar, buscar, resetear o cambiar de página no pisan el estado actual.
- [x] «Restablecer datos de la aplicación» limpia Controladores a `Idle` sin listas, ignora workers antiguos y no desinstala ni modifica controladores; al volver a entrar se re-escanea; Configuración/toast lo aclaran.
- [x] Todas las pruebas automáticas de Controladores usan `FakeDeviceOps`/`FakeUpdateOps`, funciones puras y un directorio temporal; ninguna invoca SetupAPI, WUA ni `ShellExecuteW` reales, y los tests cubren normalización, fechas, correlación, errores, CSV y estado de modelo.
- [x] `.\run.ps1 test --quiet` pasa con las pruebas nuevas/actualizadas y `.\run.ps1 build`/`.\run.ps1 build --release` compilan sin errores ni warnings.
- [x] No se añaden crates nuevos; solo features necesarias de `windows` 0.62; no se escribe en HKLM/DriverStore/servicios ni se programa ninguna tarea.

## Decisiones

- **Sí:** inventario real con SetupAPI en solo lectura. Es la vía oficial para leer dispositivos/controladores sin administrador y permite datos reales por dispositivo (incluido estado/problema).
- **Sí:** detección de actualizaciones con Windows Update Agent (solo consulta). Es la fuente real de actualizaciones de controladores de Windows; en este equipo la búsqueda funciona sin elevación (3 actualizaciones detectadas en la comprobación previa).
- **Sí:** la app no descarga ni instala drivers. La instalación requiere administrador/UAC y puede incluir firmware; se delega en Windows Update y el Administrador de dispositivos mediante `ShellExecuteW`, que son acciones explícitas del usuario.
- **Sí:** exportar un CSV real a `%LOCALAPPDATA%` con dispositivos y actualizaciones no asociadas. Da valor funcional sin privilegios y sirve de evidencia/registro.
- **Sí:** listar dispositivos individuales (ID de instancia estable) y no agrupar por INF en esta fase. WUA correlaciona por hardware ID del dispositivo y así el estado real es directo y trazable.
- **Sí:** actualizaciones sin coincidencia (firmware/UEFI) se listan aparte con «Sin dispositivo asociado». No se fuerza una asociación por nombre que podría ser falsa.
- **Sí:** WUA en worker con `task_seq`/`epoch` y sin cancelación real de la búsqueda de red; la UI no se bloquea y un resultado tardío se descarta.
- **Sí:** estados vacío/sin búsqueda/error diferenciados. «No buscado» nunca se presenta como «Todo al día».
- **Sí:** `reset_demo` limpia solo estado en memoria; no revierte ni desinstala nada real.
- **No:** instalación/descarga de drivers, UAC/administrador, cambios en Windows Update, DriverStore, HKLM o servicios.
- **No:** filtros, búsqueda, historial persistente, agrupación por INF ni integración con webs de fabricantes en esta fase.

## Riesgos

| Riesgo | Mitigación |
| --- | --- |
| WUA tarda, no hay red o el servicio está deshabilitado y la UI parece colgada. | Búsqueda en hilo de fondo, fase `SearchingUpdates` visible, botones deshabilitados, error honesto; reset/epoch descartan resultados tardíos. |
| Se marcan actualizaciones o «Todo al día» sin datos reales. | Solo se marca tras `Search` con `ResultCode` correcto; `checked_at = None` o error se muestran como «sin buscar»/error; nunca se infiere por versión o nombre. |
| Correlación falsa entre una actualización WUA y un dispositivo. | Coincidencia por hardware ID normalizado (segmentos/prefijo), sin asociar por nombre; firmware y no coincidentes van a «Sin dispositivo asociado». |
| Instalar o modificar drivers por accidente. | Prohibido usar downloader/installer WUA, `pnputil`, `devcon` o escrituras en DriverStore/HKLM; revisión de grep y criterio de aceptación; solo `ShellExecuteW` a herramientas oficiales. |
| Fuga de handles o pánico por buffers SetupAPI. | Guard RAII para `HDEVINFO`; lectura dinámica de propiedades y omisión de propiedades ausentes; errores devueltos, no pánicos. |
| Fechas FILETIME/OLE mal convertidas o fechas inventadas. | Helpers puros con pruebas de fechas conocidas; si no se puede convertir, `None` y «No disponible». |
| CSV corrupto con comas, comillas o saltos de línea. | Escape RFC 4180 probado con campos que contienen `,`, `"`, `\n`; escritura verificada y ruta mostrada; error visible si falla. |
| Lista real muy grande (decenas/cientos de dispositivos) que rompe la UI. | Scroll de página existente, orden por gravedad y render de filas reales sin límites artificiales; sin diálogos de progreso bloqueantes. |
| Firmware/UEFI aparece como actualización y el usuario cree que es un controlador normal. | Etiqueta de clase real (`Firmware`) y «Sin dispositivo asociado»; aviso de que la instalación se hace en Windows Update. |
| Tests dependen del host o tocan drivers reales. | Backends inyectables con fakes; CSV en directorio temporal; prohibido llamar a `Win32DeviceOps`/`Win32UpdateOps`/`ShellExecuteW` en tests; sonda real solo manual y de lectura. |
| Confusión con «Restablecer» o con el estado de solo lectura. | Textos en UI/Configuración: solo lectura, no instala ni desinstala, reset no toca drivers reales; al reabrir se re-escanea. |

## Qué **no** entra en esta spec

- Descarga, instalación, actualización, reversión o desinstalación de controladores/firmware desde la app.
- Administrador/UAC, escritura en DriverStore, `HKLM`, servicios, tareas programadas o claves de Windows Update.
- «Actualizar todo» automático, instalación silenciosa o descarga desde webs de fabricantes.
- Agrupar por INF, filtros, búsqueda, historial persistente o programación de análisis.
- Otras páginas reales (Software, Desfragmentador, Recuperación, Speccy, licencia) o cambios en las ya reales.
