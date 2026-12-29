# SPEC 06 — Software real (inventario + winget solo consulta)

> **Estado:** Aprobado
> **Depende de:** SPEC 05
> **Fecha:** 2026-12-26
> **Objetivo:** Sustituir la lista simulada de Software por un inventario real de programas clásicos instalados (claves `Uninstall` del registro, solo lectura), detección real de actualizaciones con winget (solo consulta), exportación CSV e integración con «Aplicaciones instaladas» de Windows; sin instalar, actualizar ni desinstalar software y sin administrador/UAC.

## Por qué existe esta spec

La página Software usa 10 programas ficticios (`mock_software()`), versiones/tamaños inventados (`current`/`latest`/`size_mb`), un `UpdateJob` con progreso simulado y botones «Actualizar» que solo cambian `bool` en memoria. No lee los programas reales ni ninguna fuente de actualizaciones.

Esta spec convierte la página en funcionalidad real **solo de nivel usuario**. La app enumerará el software clásico instalado leyendo las claves `Uninstall` de Windows en solo lectura, consultará winget para detectar actualizaciones disponibles (sin instalar ni actualizar), permitirá exportar un informe CSV real y abrirá «Aplicaciones instaladas» de Windows para que el usuario gestione, desinstale o actualice desde las herramientas oficiales. La app **nunca** instala, actualiza, repara ni desinstala programas.

Modifica el invariante de `AGENTS.md`: pasan a ser reales **Limpieza personalizada**, **Limpiador de registro (HKCU con backup obligatorio)**, **Rendimiento (inicio/segundo plano/energía)**, **Controladores (solo lectura + detección WUA + CSV)** y **Software (solo lectura + detección winget + CSV)**. Desfragmentador, Recuperación, Speccy y licencia siguen mock.

## Alcance

**Incluido:**

- Nuevo motor `src/software_engine.rs` separado de GPUI con:
  - Backends inyectables `UninstallOps` y `UpdateOps`; implementaciones reales `Win32UninstallOps` (registro, solo lectura) y `Win32WingetOps` (winget, solo consulta) solo para producción, y dobles (`FakeUninstallOps`/`FakeUpdateOps`) para pruebas.
  - `SoftwareRoots { software, report_dir }`: producción usa `software = "Software"` y `report_dir = %LOCALAPPDATA%\CCleanerPlus\software-reports`; pruebas inyectan una subclave única `HKCU\Software\CCleanerMockTests\<id>` y un directorio temporal.
- **Inventario real de software instalado (registro, solo lectura):**
  - Enumerar subclaves con `RegOpenKeyExW`, `RegEnumKeyExW` y `RegQueryValueExW` en:
    - `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall` → ámbito `Usuario`, origen `Registro (usuario)`.
    - `HKLM\Software\Microsoft\Windows\CurrentVersion\Uninstall` → ámbito `Equipo`, origen `Registro (64 bits)`.
    - `HKLM\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall` → ámbito `Equipo`, origen `Registro (32 bits)`.
  - Leer valores reales: `DisplayName`, `DisplayVersion`, `Publisher`, `InstallDate`, `EstimatedSize`, `InstallLocation`, `SystemComponent`, `ParentKeyName`.
  - Filtros conservadores: omitir entradas sin `DisplayName`, con `SystemComponent == 1` o con `ParentKeyName` no vacío. Una clave o valor ilegible no aborta el resto; los valores opcionales ausentes quedan en `None` y se muestran como «No disponible».
  - `id` estable por entrada = origen + nombre de la subclave (no se usa el índice de la lista). No se deduplican por nombre: cada entrada real del registro se muestra con su origen.
  - Normalización: `InstallDate` `AAAAMMDD` → `dd mmm aaaa`; `EstimatedSize` (KB, DWORD) → bytes reales (`KB * 1024`, 0/ausente → `None`); textos recortados y vacíos → `None`; lista ordenada por nombre (insensible a mayúsculas) y `id`.
  - En producción lee las tres raíces reales. En pruebas con raíz inyectada, `Win32UninstallOps` lee únicamente subclaves bajo `HKCU\Software\CCleanerMockTests\<id>` que simulan las fuentes (nunca abre HKLM); además hay pruebas con `FakeUninstallOps`.
- **Detección real de actualizaciones con winget (solo consulta):**
  - Localizar `winget.exe` en `PATH` o en `%LOCALAPPDATA%\Microsoft\WindowsApps\winget.exe` y ejecutar en hilo de fondo, sin ventana de consola (`CREATE_NO_WINDOW`), con timeout y sin interacción:
    `winget upgrade --include-unknown --disable-interactivity --accept-source-agreements`.
  - **Prohibido** cualquier comando que modifique software: nunca `winget install`, `winget uninstall`, `winget upgrade --id ...`, `winget upgrade --all`, `--silent`, `pnputil` ni MSI. Solo se usa la consulta fija anterior (winget puede actualizar su propio índice de fuentes, pero no instala/actualiza programas).
  - Parsear la salida real de winget: localizar la cabecera y la línea separadora de guiones para derivar los rangos de columnas (Nombre, Id, Versión instalada, Disponible, Origen); ignorar líneas de progreso/ANSI, resumen y vacías; aceptar filas con nombres con espacios, `msstore` y nombres largos. Si winget no existe, devuelve código distinto de 0, agota el timeout o la salida no se puede interpretar, devolver error honesto; no convertir un fallo en «sin actualizaciones».
  - `SoftwareUpdate { id (Id de winget), name, installed_version, available_version, source, matched_app }`; la lista de actualizaciones se muestra completa, coincida o no con el inventario del registro.
  - Correlacionar por nombre normalizado (minúsculas, espacios recortados/colapsados); si hay varias coincidencias, preferir la que tenga la misma versión instalada; cada actualización se asocia como mucho a una app y las que no coinciden (p. ej. apps Store o entradas de winget sin reflejo en `Uninstall`) quedan con `matched_app = None` y se muestran como «Sin coincidencia en el inventario de registro». No se fuerza coincidencia por parecido.
  - Errores honestos: winget ausente, sin red, timeout o salida no interpretable se muestran como error de búsqueda; nunca se marcan actualizaciones sin una consulta correcta ni se muestra «Todo actualizado» sin consulta.
- **Acciones reales de nivel usuario:**
  - **Exportar informe CSV:** escribe en `report_dir` un CSV UTF-8 con BOM `software-AAAAMMDD-HHMMSS.csv` con cabecera y filas de todas las apps más las actualizaciones winget sin coincidencia (`tipo` = `aplicacion`/`actualizacion`), escape RFC 4180 para comas, comillas y saltos de línea, y verifica la escritura; devuelve la ruta para mostrarla en UI/toast. Si `%LOCALAPPDATA%` no se pudo resolver o falla la escritura, devuelve error sin fingir éxito.
  - **Abrir Aplicaciones instaladas:** lanza `ms-settings:appsfeatures` con `ShellExecuteW` (acción explícita del usuario; la desinstalación/actualización se hace en Windows y puede requerir administrador). Si falla, muestra toast/estado de error.
- **Modelo real en `src/model.rs`:** eliminar `SoftwareApp`, `SoftwareState` mock, `mock_software()` y `UpdateJob` (ya sin uso); añadir `SoftwarePhase`, `SoftwareScope`, `SoftwareSource`, `InstalledApp`, `SoftwareUpdate` y `SoftwareState` con `apps`, `updates`, `loaded`, `scanned_at`, `checked_at`, `last_error`, `update_error`, `report_path` y `task_seq`.
- **Eliminar lo ficticio y de prueba:** quitar los 10 programas mock, sus versiones/tamaños/colores/glifos inventados, `UpdateJob`, `software_update*`, barras de progreso de instalación, «Actualizar todo», «Actualizar» por fila, «Todo actualizado» sin consulta, `UPDATE_TICKS_PER_ITEM` y cualquier texto «simulado/mock/demo/test» de la página, Configuración y documentación asociada. El badge lateral, dashboard, salud y `pending_advice` usan actualizaciones reales de winget (0 antes de buscar).
- **Carga y refresco reales:** al abrir Software (incluido `CCLEANER_MOCK_PAGE=software`) y con «Actualizar» se enumera el inventario en segundo plano; «Buscar actualizaciones» consulta winget en segundo plano; la UI muestra estados de carga/búsqueda/error y sigue siendo responsive.
- **UI real:** encabezado «Software instalado» con conteos reales (apps, actualizaciones) y fechas reales de último análisis/consulta; lista real con nombre, fabricante, versión, ámbito, fecha, tamaño, ubicación y badge de actualización disponible; tarjeta «Actualizaciones detectadas por winget» con nombre, ID, versión instalada → disponible, origen y coincidencia; botones «Actualizar», «Buscar actualizaciones», «Exportar informe CSV» y «Abrir Aplicaciones instaladas»; estados sin analizar, cargando, sin programas, sin actualizaciones, error de inventario, error de búsqueda y exportado; aviso visible de que la app solo consulta y no instala/actualiza/desinstala.
- **Reset:** «Restablecer datos de la aplicación» limpia el estado de Software en memoria, invalida workers antiguos y no instala, actualiza ni desinstala programas reales; al volver a entrar se re-escanea. Textos de Configuración/toast lo aclaran.
- **Tests aislados:** el motor se prueba con `FakeUninstallOps`/`FakeUpdateOps`, parser/normalización/correlación puros, subclave HKCU de prueba y directorio temporal; ninguna prueba automática invoca winget, HKLM, claves reales de producción ni `ShellExecuteW`, y ninguna instala/desinstala nada.
- **Docs:** actualizar `AGENTS.md`, `README.md`, `.opencode/agents/spec-verifier.md`, Configuración, subtítulo de la página y dashboard; actualizar conteo de pruebas. Sin crates nuevos; se usan las features ya presentes de `windows` 0.62 (registro, Shell, SystemInformation) o, solo si el compilador lo exige, una auxiliar del mismo crate.

**Fuera de alcance (para futuras specs):**

- Instalar, actualizar, reparar, revertir o desinstalar programas desde la app (winget install/upgrade/uninstall, MSI, clásicos, Store); cualquier operación con administrador/UAC.
- Inventario UWP/Store (`Get-AppxPackage`/paquetes): solo software clásico de escritorio en el registro `Uninstall`; las actualizaciones Store que devuelva winget se muestran como actualizaciones sin coincidencia.
- Leer `Program Files`, accesos directos, servicios, controladores, tareas programadas o procesos en segundo plano.
- Lanzar desinstaladores de programas, `winget upgrade --id`, `--all` o comandos de reparación; cambiar ajustes de winget, Windows Update o Aplicaciones instaladas.
- Agrupar/deduplicar por nombre, filtros, búsqueda, historial persistente, programación o comparación de versiones más allá de lo que devuelve winget.
- Desfragmentador, Recuperación, Speccy, licencia u otras páginas reales.

## Modelo de datos

Se reemplazan los tipos mock de Software en `src/model.rs` y se elimina `UpdateJob` (ya sin uso).

```rust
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

#[derive(Clone)]
pub struct InstalledApp {
    /// ID estable: origen + nombre de la subclave del registro.
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub publisher: Option<String>,
    /// Fecha real formateada (dd mmm aaaa); None si falta o es inválida.
    pub install_date: Option<String>,
    /// Estimado real convertido de KB a bytes; None si es 0 o falta.
    pub size_bytes: Option<u64>,
    pub install_location: Option<String>,
    pub scope: SoftwareScope,
    pub source: SoftwareSource,
    pub update_available: bool,
}

#[derive(Clone)]
pub struct SoftwareUpdate {
    /// ID de paquete de winget.
    pub id: String,
    pub name: String,
    pub installed_version: Option<String>,
    pub available_version: Option<String>,
    /// Origen real devuelto por winget (winget, msstore, ...).
    pub source: Option<String>,
    /// ID de la app del inventario correlacionada; None si no hay coincidencia.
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
    pub fn update_count(&self) -> usize;
    pub fn issue_count(&self) -> usize;
}
```

Reglas del motor:

```rust
pub struct SoftwareRoots {
    /// "Software" en producción; "Software\\CCleanerMockTests\\<id>" en tests.
    pub software: String,
    /// %LOCALAPPDATA%\CCleanerPlus\software-reports en producción;
    /// directorio temporal en tests.
    pub report_dir: PathBuf,
}

pub trait UninstallOps: Send + Sync {
    /// Enumera el software clásico instalado en solo lectura.
    fn list_installed(&self) -> Result<Vec<RawApp>, String>;
}

pub trait UpdateOps: Send + Sync {
    /// Consulta winget (solo listado de actualizaciones); nunca instala ni actualiza.
    fn search_updates(&self) -> Result<Vec<RawWingetUpdate>, String>;
}

pub struct Win32UninstallOps; // registro real (producción)
pub struct Win32WingetOps; // winget real, solo consulta (producción)
```

- `RawApp`/`RawWingetUpdate` son datos crudos del backend; el motor normaliza a `InstalledApp`/`SoftwareUpdate`: filtros conservadores, textos limpios, fecha `AAAAMMDD` → `dd mmm aaaa`, `EstimatedSize` KB → bytes, `id` estable y orden por nombre.
- Filtro de inventario: `DisplayName` presente; se omiten `SystemComponent == 1` y `ParentKeyName` no vacío. Los valores opcionales ausentes no abortan la entrada ni la enumeración.
- `match_updates(apps: &mut [InstalledApp], updates: &mut [SoftwareUpdate])`: limpia `update_available`/`matched_app`, normaliza nombres (minúsculas, espacios recortados/colapsados), correlaciona cada actualización con la primera app compatible (prefiriendo misma versión instalada si hay empate) y deja sin coincidencia las demás. Función pura y testeable.
- Parser de winget (`parse_winget_upgrade_table(output: &str) -> Result<Vec<RawWingetUpdate>, String>`): deriva columnas de la línea de guiones, ignora ANSI/progreso/resumen, reconoce filas con nombre/ID/versiones/origen; salida sin tabla reconocible → error. Reconocer el caso real de «sin actualizaciones» (tabla vacía o mensaje conocido) como lista vacía solo con código de salida correcto.
- Reglas de estado:
  - Inicial: `phase = Idle`, `loaded = false`, listas vacías, `scanned_at/checked_at/report_path/errores = None`, `task_seq = 0`.
  - `software_refresh` (al entrar en la página o pulsar «Actualizar»): si hay una operación en curso, no lanza otra; `task_seq += 1`, `phase = Loading`, `last_error = None`; worker en segundo plano llama a `Win32UninstallOps::list_installed()` y normaliza. Al recibir un resultado válido (mismo `task_seq` y `epoch`): `apps`, `scanned_at = Some(hora local real)`, `loaded = true`, `phase = Ready`; conserva `updates`/`checked_at` y vuelve a correlacionar. Si falla: `last_error = Some(error)`, `phase = Ready`; conserva las apps previas si las había (no las sustituye por una lista vacía falsa); si no había, `apps` queda vacío y `loaded` sigue `false`.
  - `software_search_updates`: requiere `loaded == true` y `phase != Loading/SearchingUpdates`; `task_seq += 1`, `phase = SearchingUpdates`, `update_error = None`; worker en segundo plano llama a `Win32WingetOps::search_updates()`. Al recibir resultado válido: `updates`, `checked_at = Some(hora local real)`, `update_error = None`, `phase = Ready`, correlación actualizada. Si falla: `update_error = Some(error)`, `phase = Ready`; conserva la lista y `checked_at` anteriores. No se muestra «sin actualizaciones» si `checked_at` es `None` o si la última búsqueda falló.
  - `software_export`: requiere `loaded == true`; escribe el CSV con `apps` y las actualizaciones actuales; en éxito `report_path = Some(ruta)` y toast con la ruta; en error no cambia `report_path` y muestra el error.
  - `software_open_installed_apps`: llama a `ShellExecuteW` con `ms-settings:appsfeatures`; éxito si el retorno es mayor que 32; si no, error visible.
  - Mensajes de workers antiguos, tras reset, nueva operación o al salir de la página Software, se ignoran comprobando `task_seq` y `epoch`.
  - `reset_demo`: descarta workers en curso (sube `epoch` e invalida `task_seq`), limpia `SoftwareState` a `Idle` vacío y no modifica programas instalados.
- Salud/avisos: `update_count` = `updates.len()`; `issue_count` = `update_count`. `health_score` resta `(update_count * 0.6).min(3.6)` (0 antes de buscar; sin los 6 desactualizados mock). `pending_advice` sugiere Software solo si hay actualizaciones reales, con conteo real; el badge lateral usa `update_count()`.
- CSV: cabecera fija y columnas legibles en español; los campos con `,`, `"` o salto de línea se entrecomillan y duplican comillas; las actualizaciones ya asociadas se reflejan en las columnas de su app y las no asociadas se añaden como filas `tipo=actualizacion`; UTF-8 con BOM. El nombre del archivo usa la hora local real (`AAAAMMDD-HHMMSS`).

## Plan de implementación

1. Actualizar `AGENTS.md`/`README.md` (Software real en solo lectura + winget solo consulta; mock restantes: Desfragmentador, Recuperación, Speccy y licencia) y `.opencode/agents/spec-verifier.md`; verificar `.\run.ps1 build` y `.\run.ps1 test`.
2. Crear `src/software_engine.rs` con `SoftwareRoots`, traits `UninstallOps`/`UpdateOps`, tipos crudos, filtros/normalización (fecha, tamaño, `id` estable, orden), correlación por nombre normalizado, parser de tabla winget con fixtures y exportación CSV RFC 4180; añadir pruebas unitarias puras y de CSV en directorio temporal.
3. Implementar `Win32UninstallOps` real con APIs de registro de solo lectura (`RegOpenKeyExW`/`RegEnumKeyExW`/`RegQueryValueExW`) para las 3 raíces; inyección de raíz HKCU de prueba para sandbox con las 3 fuentes simuladas bajo la subclave única; cerrar claves siempre y omitir valores/claves ilegibles sin abortar.
4. Implementar `Win32WingetOps` real: localizar winget, ejecutar la consulta fija con `CREATE_NO_WINDOW`, timeout y captura de salida/errores; parsear la tabla real; nunca instalar/actualizar/desinstalar; pruebas del parser, timeouts/errores simulados con fakes y ningún `winget.exe` real en tests.
5. Implementar `open_installed_apps()` con `ShellExecuteW` y comprobación del retorno; sin pruebas automáticas que lo invoquen.
6. Sustituir en `src/model.rs` los tipos mock de Software (`SoftwareApp`, `SoftwareState` mock, `mock_software()`, `UpdateJob`) por los tipos reales; actualizar `AppData::initial` (estado vacío, sin actividad ficticia), `health_score`, `pending_advice`, `reset_demo` y pruebas de modelo; ajustar rango de salud inicial y añadir prueba de conteos reales.
7. Conectar `src/app.rs`: `SoftwareMsg` con `software_refresh`/`software_search_updates` en hilo de fondo (`mpsc` + polling GPUI, `SoftwareState.task_seq`, `epoch`), carga automática al entrar en `Page::Software` y en `CCLEANER_MOCK_PAGE=software`, invalidación al salir de la página; handlers `software_export` y `software_open_installed_apps`; eliminar `software_update`, `software_update_all`, `software_update_one` y `UPDATE_TICKS_PER_ITEM`; actualizar `nav_badge`, actividad/toasts y `reset_demo`.
8. Reescribir `src/pages/software.rs`: cabecera con conteos/fechas reales y estados de carga/error; botones «Actualizar», «Buscar actualizaciones», «Exportar informe CSV» y «Abrir Aplicaciones instaladas»; lista real de apps con badges de actualización; tarjeta de actualizaciones winget con aviso de instalación/actualización fuera de la app y estados sin consultar/sin resultados/error; footer de modo solo lectura; eliminar todo rastro de mock/simulado/test, «Actualizar todo», progreso de instalación y versiones/tamaños inventados.
9. Actualizar `src/pages/dashboard.rs` (tile de actualizaciones con `software.update_count()` real y subtítulo con winget; quick action de Software; footer con Software como real), `src/pages/settings.rs` (datos, Acerca de y aviso de reset), `src/model.rs` (títulos/subtítulos de la página), `src/main.rs` si aplica, `README.md`, `AGENTS.md` y `.opencode/agents/spec-verifier.md`; ejecutar `.\run.ps1 test --quiet`, `.\run.ps1 build`, `.\run.ps1 build --release`; smoke GUI con `CCLEANER_MOCK_PAGE=software` y sonda manual de solo lectura en el host (inventario real + consulta winget) sin instalar/actualizar nada.

## Criterios de aceptación

- [x] `AGENTS.md`, `README.md`, `.opencode/agents/spec-verifier.md`, Configuración y textos de la página reflejan que Software es real en solo lectura (registro `Uninstall` + winget solo consulta + CSV + abrir Aplicaciones instaladas), que nunca instala/actualiza/desinstala y que las páginas mock restantes son Desfragmentador, Recuperación, Speccy y licencia.
- [x] Al abrir Software (incluido `CCLEANER_MOCK_PAGE=software`) se enumeran programas reales en segundo plano con indicador de carga; no aparecen los 10 programas mock, versiones/tamaños inventados, `UpdateJob`, «Actualizar todo» ni barras de progreso simuladas.
- [x] `Win32UninstallOps` lee en solo lectura las claves `Uninstall` de HKCU, HKLM 64 y HKLM `WOW6432Node` con nombre, versión, fabricante, fecha de instalación, tamaño estimado, ubicación, ámbito y origen; cierra las claves siempre y una clave/valor ilegible no aborta el resto.
- [x] El inventario omite entradas sin `DisplayName`, `SystemComponent == 1` y `ParentKeyName` no vacío; normaliza `InstallDate` `AAAAMMDD` → `dd mmm aaaa` y `EstimatedSize` KB → bytes; los valores ausentes quedan en `None` y la UI muestra «No disponible»; asigna IDs estables por origen/subclave y ordena por nombre.
- [x] «Actualizar» relanza la enumeración en segundo plano, actualiza `scanned_at` real y conserva/re-correlaciona las actualizaciones ya detectadas; si la enumeración falla se muestra el error sin sustituir las apps previas por una lista vacía falsa.
- [x] «Buscar actualizaciones» ejecuta winget en segundo plano con la consulta fija de solo listado (`upgrade --include-unknown --disable-interactivity --accept-source-agreements`), sin ventana de consola y con timeout; muestra nombre, ID, versión instalada, versión disponible y origen reales; si winget falta, falla, agota el timeout o la salida no se entiende se muestra error honesto y nunca «sin actualizaciones» sin consulta correcta.
- [x] La correlación winget ↔ app usa nombre normalizado (prefiriendo misma versión instalada si hay empate) y marca `update_available`/`matched_app` solo en coincidencias reales; las actualizaciones sin coincidencia (p. ej. Store) se listan como «Sin coincidencia en el inventario de registro» sin emparejarse por parecido.
- [x] Ninguna ruta de código instala, actualiza, repara ni desinstala programas: no se usan `winget install`, `winget uninstall`, `winget upgrade --id`, `--all`, `--silent`, `pnputil`, MSI ni escrituras en HKLM/servicios; no se requiere administrador/UAC.
- [x] «Exportar informe CSV» crea un CSV UTF-8 con BOM en `report_dir` (`%LOCALAPPDATA%\CCleanerPlus\software-reports` en producción) con apps y actualizaciones winget no asociadas, escape correcto de comas/comillas/saltos de línea, y muestra la ruta; un fallo de escritura se comunica como error sin fingir éxito.
- [x] «Abrir Aplicaciones instaladas» lanza `ms-settings:appsfeatures` mediante `ShellExecuteW`; si el lanzamiento falla se muestra error en toast/estado.
- [x] La UI muestra los estados sin analizar, cargando, sin programas, sin actualizaciones, error de inventario, error de búsqueda y exportado; los botones se deshabilitan correctamente durante operaciones y el aviso de que la app solo consulta y que instalar/actualizar/desinstalar se hace fuera de ella (pudiendo requerir administrador) es visible.
- [x] `SoftwareState` real, `update_count` e `issue_count` funcionan; la salud, `pending_advice`, badge lateral y tile del dashboard usan actualizaciones reales de winget (0 antes de buscar), no los 6 programas desactualizados mock; se eliminaron `SoftwareApp`, `mock_software`, `UpdateJob`, la actividad ficticia y los textos mock/simulados/test del apartado.
- [x] Los workers de inventario/búsqueda usan hilo de fondo con `mpsc`, `task_seq` y `epoch`; mensajes antiguos tras refrescar, buscar, resetear o cambiar de página no pisan el estado actual.
- [x] «Restablecer datos de la aplicación» limpia Software a `Idle` sin listas, ignora workers antiguos y no instala, actualiza ni desinstala programas; al volver a entrar se re-escanea; Configuración/toast lo aclaran.
- [x] Todas las pruebas automáticas de Software usan `FakeUninstallOps`/`FakeUpdateOps`, funciones puras, una subclave HKCU única `HKCU\Software\CCleanerMockTests\<id>` y directorios temporales; ninguna invoca winget, `ShellExecuteW`, HKLM ni claves/instalaciones reales de producción, y cubren filtros, normalización, parser winget, correlación, errores, CSV y estado de modelo.
- [x] `.\run.ps1 test --quiet` pasa con las pruebas nuevas/actualizadas y `.\run.ps1 build`/`.\run.ps1 build --release` compilan sin errores ni warnings.
- [x] No se añaden crates nuevos; solo features existentes (o auxiliares imprescindibles) de `windows` 0.62; no se escribe en HKLM/servicios/DriverStore ni se programa ninguna tarea.

## Decisiones

- **Sí:** inventario real con las claves `Uninstall` (HKCU, HKLM 64 y HKLM 32) en solo lectura. Es la fuente estándar del software clásico instalado y no requiere administrador.
- **Sí:** winget como fuente real de actualizaciones en modo solo consulta. Está disponible en el equipo (v1.30.320) y detectó 22 actualizaciones reales; evita inventar versiones o mantener un backend propio.
- **Sí:** la app no instala, actualiza ni desinstala. Esas operaciones pueden requerir administrador/UAC y modificar el sistema; se delegan en winget o en «Aplicaciones instaladas» de Windows mediante acción explícita del usuario.
- **Sí:** solo inventario de software clásico; las apps UWP/Store no se enumeran en el registro `Uninstall` y, si winget las devuelve como actualizables, se muestran como actualizaciones sin coincidencia.
- **Sí:** una fila por entrada real de `Uninstall` sin deduplicar por nombre, mostrando origen/ámbito; evita ocultar instalaciones x86/x64 o de usuario legítimas.
- **Sí:** correlación estricta por nombre normalizado (y versión instalada en empate), sin asociar por parecido; las no coincidentes quedan visibles aparte.
- **Sí:** exportar CSV real a `%LOCALAPPDATA%\CCleanerPlus\software-reports`; valor funcional sin privilegios y coherente con Controladores y Registro.
- **Sí:** `reset_demo` limpia solo estado en memoria; no modifica programas reales.
- **No:** instalar/actualizar/desinstalar desde la app, UAC/administrador, winget upgrade/install/uninstall, MSI, inventario UWP, historial, filtros o agrupación por nombre.

## Riesgos

| Riesgo | Mitigación |
| --- | --- |
| Winget no está instalado, tarda, no hay red o falla la fuente. | Worker con timeout, error honesto en `update_error`/toast; no se marcan actualizaciones ni se muestra «sin actualizaciones» si falla; se conserva el último resultado correcto. |
| La salida de winget cambia de formato, idioma o trunca nombres largos. | Parser deriva columnas de la línea separadora, ignora ANSI/progreso/resumen y se prueba con fixtures; si no puede interpretar, devuelve error en vez de inventar filas; las no correlacionadas se listan aparte. |
| Se ejecuta un comando winget que modifica software por accidente. | Lista de argumentos fija y allowlist (`upgrade --include-unknown --disable-interactivity --accept-source-agreements`); prohibido `--all`, `--id`, install/uninstall; revisión con grep y pruebas con fake. |
| Entradas de registro raras, duplicadas o de actualizaciones de Windows. | Filtros conservadores (DisplayName obligatorio, `SystemComponent`, `ParentKeyName`), valores opcionales a `None`, IDs por subclave, sin deduplicar por nombre; pruebas en sandbox. |
| Fechas/tamaños inventados o mal convertidos. | Helpers puros con pruebas (`AAAAMMDD` → `dd mmm aaaa`, KB → bytes, 0/ausente → `None`); UI muestra «No disponible». |
| Lista real grande (cientos de programas) rompe la UI. | Scroll de página existente, render de filas reales sin límites artificiales; sin diálogos bloqueantes. |
| Tests tocan claves reales, HKLM o ejecutan winget. | `SoftwareRoots` inyectable con subclave HKCU de prueba; `FakeUninstallOps`/`FakeUpdateOps`; CSV en directorio temporal; prohibido `Win32WingetOps`/`ShellExecuteW` en tests. |
| CSV corrupto con comas, comillas o saltos de línea. | Escape RFC 4180 probado con campos que contienen `,`, `"`, `\n`; escritura verificada; error visible. |
| Workers antiguos pisan estado tras refrescar, buscar, resetear o salir. | `task_seq`/`epoch`, invalidación al salir de Software y comprobación en cada mensaje. |
| Confusión de «Restablecer» o del modo solo lectura. | Textos en UI/Configuración: solo lectura, no instala/actualiza/desinstala; reset no toca programas reales. |
| Cambio de salud/avisos rompe pruebas existentes. | Ajustar el rango de salud inicial y las pruebas de modelo para usar actualizaciones reales de winget; añadir prueba específica de conteos/avisos. |

## Qué **no** entra en esta spec

- Instalar, actualizar, reparar, revertir o desinstalar programas desde la app; `winget install/upgrade/uninstall`; MSI; administrador/UAC.
- Inventario UWP/Store o metadatos de paquetes; leer `Program Files`/accesos directos; procesos, servicios, drivers o tareas programadas.
- Lanzar desinstaladores o ventanas de terminal; abrir winget con argumentos que modifiquen software.
- Agrupar/deduplicar por nombre, filtros, búsqueda, historial persistente o programación.
- Otras páginas reales (Desfragmentador, Recuperación, Speccy, licencia) o cambios en las ya reales.
