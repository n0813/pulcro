# SPEC 08 — Recuperación real (Papelera de reciclaje del usuario)

> **Estado:** Aprobado
> **Depende de:** SPEC 07
> **Fecha:** 2026-12-26
> **Objetivo:** Sustituir los 24 archivos ficticios, los sectores simulados, la «calidad» inventada y la recuperación en memoria por una restauración real de archivos eliminados desde la **Papelera de reciclaje del usuario** (unidades locales fijas y extraíbles): parseo real de `$I`/`$R`, filtros reales por carpeta de origen y tipo, restauración real a la ubicación original o a `%USERPROFILE%\Recuperados`, errores honestos por archivo y sin administrador/UAC ni análisis de sectores del disco.

## Por qué existe esta spec

La página Recuperación usa `mock_recovery_files()` (24 archivos ficticios con rutas `C:\Users\Demo\...`), ubicaciones inventadas («Unidad C: 512 GB NTFS», «Unidad D: 2 TB NTFS»), un contador de sectores simulado, etiquetas de «calidad» estimadas y una recuperación que solo anima barras de progreso en memoria y muestra `C:\Recuperado\` sin escribir nada.

Esta spec convierte la página en funcionalidad real **solo de nivel usuario**. La app leerá la Papelera de reciclaje real del usuario actual (`<unidad>:\$Recycle.Bin\<SID>`), mostrará los archivos que aún conservan sus datos (`$R`) junto con su ruta original, tamaño, fecha de eliminación y tipo, permitirá filtrarlos por carpeta original y tipo, y los restaurará de verdad copiándolos a la ubicación original o a `%USERPROFILE%\Recuperados` y retirándolos después de la Papelera. Nunca analiza el disco a bajo nivel, nunca toca la Papelera de otros usuarios y nunca usa administrador/UAC.

Alcance honesto: recuperar lo que sigue en la Papelera de reciclaje. Los archivos eliminados permanentemente (Mayús+Supr, otros programas o «Limpieza personalizada») no se pueden recuperar a nivel usuario; el pie de la página lo explica sin simularlo.

Modifica el invariante de `AGENTS.md`: pasan a ser reales **Limpieza personalizada**, **Limpiador de registro (HKCU con backup obligatorio)**, **Rendimiento (inicio/segundo plano/energía)**, **Controladores (solo lectura + detección WUA + CSV)**, **Software (solo lectura + detección winget + CSV)**, **Desfragmentador (inventario real de unidades en solo lectura + Optimizar unidades + CSV)** y **Recuperación (Papelera de reciclaje del usuario, solo lectura al analizar y restauración real al pulsar Restaurar)**. Speccy y licencia/preferencias siguen mock.

## Alcance

**Incluido:**

- Nuevo motor `src/recovery_engine.rs` separado de GPUI:
  - `RecoveryRoots { recycle_dirs, recovered_dir, known_folders }` inyectable. En producción `RecoveryRoots::production()` resuelve el SID del usuario, las papeleras de unidades locales y las carpetas conocidas; en pruebas se construye con directorios temporales que simulan `$Recycle.Bin` y un `recovered_dir` temporal, sin invocar APIs de Windows ni tocar la Papelera real.
  - `KnownFolders` con `desktop`, `documents`, `downloads`, `pictures`, `music`, `videos` como `Option<PathBuf>`.
- **Descubrimiento real de papeleras (solo lectura, nivel usuario):**
  - Obtener el SID del usuario actual con `OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY)` + `GetTokenInformation(TokenUser)` + `ConvertSidToStringSidW`; cerrar el handle del token siempre (RAII) y liberar la cadena con `LocalFree`. Si falla el SID, devolver error visible.
  - Enumerar letras con `GetLogicalDriveStringsW` y clasificar con `GetDriveTypeW`; incluir solo `DRIVE_FIXED (3)` y `DRIVE_REMOVABLE (2)`. Omitir red (`DRIVE_REMOTE`), ópticas, unidades no listas y cualquier letra cuyo `<raíz>$Recycle.Bin\<SID>` no exista como directorio. Nunca se accede a `$Recycle.Bin` de otros SID.
  - `recovered_dir`: `SHGetKnownFolderPath(FOLDERID_Profile)` + `Recuperados`; si no se resuelve queda `None` y restaurar en carpeta devuelve error visible (restaurar en ubicación original sigue funcionando).
  - `known_folders`: `SHGetKnownFolderPath` para `FOLDERID_Desktop`, `FOLDERID_Documents`, `FOLDERID_Downloads`, `FOLDERID_Pictures`, `FOLDERID_Music` y `FOLDERID_Videos`; si una carpeta concreta falla queda `None` sin abortar el resto (no se adivina por `%USERPROFILE%`).
  - `ShellExecuteW` no se usa en esta página: no hace falta abrir ninguna herramienta externa.
- **Análisis real de la Papelera (solo lectura):**
  - Recorrer cada `recycle_dir` de `roots.recycle_dirs` y leer sus hijos directos `$I*` (prefijo `$I` sin distinguir mayúsculas). Ignorar `desktop.ini`, `$R*` huérfanos, directorios, enlaces simbólicos/junctions/puntos de reanálisis y archivos que no sean regulares. Se comprueba `symlink_metadata` y `FILE_ATTRIBUTE_REPARSE_POINT` antes de leer o borrar.
  - Parsear `$I*` (`parse_info_bytes`): 
    - Mínimo 28 bytes. Cabecera `u64` little-endian en offset 0: solo versiones `1` y `2`; cualquier otra se descarta.
    - Offset 8: tamaño original declarado (`u64`). Offset 16: fecha de eliminación `FILETIME` (`u64`). Offset 24: longitud en unidades UTF-16 (`u32`), incluyendo el terminador NUL.
    - Ruta original: `length * 2` bytes UTF-16LE desde offset 28. Rechazar `length == 0`, desbordamientos, `28 + length*2 > bytes.len()` o UTF-16 inválido; recortar solo NULs finales y rechazar NUL interiores.
    - Validar la ruta original (`validate_original_path`): ruta absoluta local con letra de unidad (`X:\...`), separador `\`, sin UNC, sin prefijos de dispositivo (`\\?\`, `\\.\`), sin `/`, sin componentes vacíos, `.` o `..`, sin separador final, sin caracteres inválidos (`< > : " | ? *` o control) y sin nombres reservados (`CON`, `PRN`, `AUX`, `NUL`, `COM1`-`COM9`, `LPT1`-`LPT9`). Los `$I` inválidos o ilegibles se omiten.
    - Fecha: `FILETIME` → hora local real (`SystemTimeToTzSpecificLocalTime`) formateada `dd/mm/aaaa hh:mm`; `FILETIME == 0` o conversión fallida deja `deleted_at = None` («No disponible»), sin descartar el archivo.
  - Emparejar `$I<sufijo>` con `$R<sufijo>` en el mismo `recycle_dir` (el sufijo incluye la extensión original, p. ej. `$I3YORUA.exe` → `$R3YORUA.exe`). Si `$R` existe como archivo regular y no es punto de reanálisis: `available = true` y `size` = tamaño real de `$R`. Si falta o no es válido: el elemento se lista igualmente con `available = false` («Sin datos»), `size` = tamaño declarado en `$I`, no seleccionable y no restaurable.
  - `id` estable = `"<recycle_dir>|<nombre $I>"` (p. ej. `C:\$Recycle.Bin\S-1-5-21-...|$I3YORUA.exe`), nunca el índice de la lista. Deduplicar por `id` si un directorio aparece repetido.
  - `name` = último componente de la ruta original; `kind = classify_file_kind(name)` por extensión real (tabla abajo); `folder = classify_known_folder(original_path, &roots.known_folders)` por prefijo de carpeta conocida (comparación sin distinguir mayúsculas/minúsculas, respetando límite de separador `\` y eligiendo la carpeta conocida más específica; nunca por nombre de carpeta).
  - Ordenar por fecha de eliminación real descendente (`FILETIME` crudo; empates por `id`).
  - Errores por papelera: si un `recycle_dir` existe pero `read_dir` falla, se recoge el aviso y se sigue con las demás; si ninguno se pudo leer y hay avisos, el análisis devuelve `Err` con el detalle. Un `recycle_dir` inexistente se omite sin error. Lista de directorios vacía → resultado vacío válido (0 archivos).
  - Clasificación `FileKind` por extensión (minúsculas, tras el último `.`; sin extensión o desconocida → `Other`):
    - `Image`: `jpg jpeg png gif bmp webp tif tiff svg ico heic heif raw psd`
    - `Document`: `doc docx xls xlsx ppt pptx pdf txt rtf odt ods odp csv md ini log`
    - `Video`: `mp4 mkv avi mov wmv webm flv m4v mpg mpeg 3gp`
    - `Audio`: `mp3 wav flac aac ogg wma m4a opus mid midi`
    - `Archive`: `zip rar 7z tar gz bz2 xz iso cab tgz`
- **Restauración real (solo al pulsar «Restaurar», nivel usuario):**
  - `restore_items(roots, ids, destination, progress)` vuelve a analizar la Papelera con esas `roots` para construir el mapa `id → ($I, $R, ruta original)`; nunca confía en rutas enviadas por la UI. Un `id` que ya no existe (papelera vaciada o restaurada mientras tanto) devuelve error por elemento sin crear nada.
  - Validar de nuevo por elemento: `$I` y `$R` son hijos directos de un `recycle_dir` configurado, son archivos regulares sin punto de reanálisis, `$R` existe y la ruta original re-parseada de `$I` pasa `validate_original_path`.
  - Destino (`RecoveryDestination`):
    - `Original`: carpeta padre de la ruta original; crearla con `create_dir_all` si falta. Si la unidad ya no existe, no hay permisos o falla la creación → error por elemento.
    - `RecoveredFolder`: `roots.recovered_dir` (`%USERPROFILE%\Recuperados` en producción). Si es `None`, si existe y no es directorio o si `create_dir_all` falla antes de empezar → error fatal (no se restaura ninguno). Si `recovered_dir` está dentro de algún `recycle_dir` → error fatal. Se usa solo el nombre de archivo original (sin subcarpetas).
  - Nunca sobrescribir: nombre libre con `create_new(true)` y, si ya existe, sufijo determinista antes de la extensión: `foto.jpg` → `foto (recuperado).jpg` → `foto (recuperado 2).jpg` … (hasta 999 intentos; sin extensión: `notas` → `notas (recuperado)`; nombres con varios puntos solo usan la última extensión). Un archivo existente en el destino jamás se toca ni se borra.
  - Copia verificada: abrir `$R` en lectura, crear el destino en exclusiva, copiar por bloques, comprobar que los bytes copiados coinciden con el tamaño real de `$R`, cerrar. Si falla la copia, borrar solo la copia parcial nueva (mejor esfuerzo) y devolver error dejando `$I`/`$R` intactos.
  - Solo tras copia verificada: borrar primero `$I` y después `$R`. Si falla el borrado de `$I`, borrar la copia nueva y reportar error sin cambios en la Papelera. Si `$I` se borró y falla quitar `$R`, el archivo queda restaurado en el destino (se informa como restaurado; el `$R` huérfano ya no se lista porque el análisis solo parte de `$I`).
  - Un fallo por elemento (bloqueado, permisos, sin espacio, ruta original inaccesible, etc.) no aborta los demás; los errores se devuelven por `id` con mensaje en español. Un `Err` global solo ocurre antes de procesar (configuración de destino inválida).
  - `progress(done, total)` se invoca tras procesar cada elemento (incluidos los fallidos); `total = ids.len()`.
  - Resultado por elemento: `RestoreOutcome { id, result: Result<RestoredFile, String> }` con `RestoredFile { destination: String, bytes: u64 }` (ruta final real y bytes copiados verificados).
  - Efectos reales permitidos: crear carpetas/destino de la restauración elegida y borrar del `$Recycle.Bin` propio únicamente los `$I`/`$R` restaurados con éxito. Prohibido: análisis de sectores/MFT, acceso a volúmenes crudos (`\\.\C:`), `fsutil`, herramientas forenses, vaciar la Papelera, borrar `$R` huérfanos o `$I` inválidos, tocar otros SID, unidades de red, administrador/UAC.
- **Modelo real en `src/model.rs`:** eliminar `Quality`, `RecoveryLocation` mock (con `sector_total`/descripciones ficticias), `RecoverableFile`, `mock_recovery_files()`, `RECOVERY_DESTINATION` y los campos mock (`progress`, `last_count`, `last_bytes`); añadir `RecoveryFolder`, `RecoveryLocation`, `RecoveryDestination`, `RecoveryItemStatus`, `RecoveryItem` y `RecoveryState` reales. Mantener `FileKind` (colores/iconos) y `RecoveryPhase`.
- **Acciones y estados reales en `src/app.rs`:**
  - `recovery_refresh`: análisis en hilo de fondo con `RecoveryMsg` (`mpsc` + polling GPUI), `task_seq` y `epoch`; al entrar en Recuperación (incluido `CCLEANER_MOCK_PAGE=recovery`) se lanza automáticamente; «Analizar»/«Volver a analizar» lo relanzan. Si hay análisis o restauración en curso no se lanza otro.
  - `recovery_set_location`, `recovery_set_filter`, `recovery_set_destination`: solo cambian filtros/preferencia en memoria y no lanzan workers; bloqueados mientras hay operación en curso. No descartan los resultados ya analizados.
  - `recovery_toggle_file` / `recovery_toggle_all`: solo en `Results`; solo afectan a elementos visibles (filtro de ubicación y tipo), disponibles, pendientes y no restaurados.
  - `recovery_restore`: requiere `Results` y al menos un elemento seleccionado; `phase = Restoring`, `restore_progress = (0, N)`; worker con `RecoveryRoots::production()` y `restore_items`; mensajes `Progress(done,total)` actualizan el progreso real y `Restored(Result<...>)` aplica los resultados por `id`.
  - Aplicar resultados: éxito → `status = Restored { destination }`, `checked = false`, `available = false`, suma `last_restored`/`last_bytes`; error por elemento → `status = Failed(mensaje)`, `checked = false`, suma `last_failed`; `phase = Done`; actividad y toast con conteos reales (éxito parcial si hay fallidos). Error global → `phase = Results`, `last_error = Some(error)`, sin tocar los elementos y toast de error.
  - Navegación: al salir durante `Scanning` se incrementa `task_seq` y se descarta el análisis pendiente (`phase = Results` si `loaded`, si no `Idle`); una restauración en curso **no se cancela**: el worker termina, aplica sus resultados y avisa aunque el usuario esté en otra página (no se pierde el informe de una operación real). Al volver a Recuperación se relanza el análisis; si había una restauración en curso, `recovery_refresh` se ignora por estar ocupado y continúa el polling existente.
  - `reset_demo`: limpia `RecoveryState` a `initial`, sube `epoch` e invalida workers; no restaura archivos ni deshace restauraciones ya hechas; si una restauración estaba en curso puede seguir copiando en su hilo pero su resultado se ignora; al volver a entrar se re-analiza la Papelera real. Textos de Configuración/toast lo aclaran.
  - Eliminar `recovery_scan`, `recovery_recover`, `recovery_reset`, el progreso simulado y todo uso de los datos mock.
- **UI real (`src/pages/recovery.rs`):**
  - Encabezado/tarjeta de configuración: «UBICACIÓN DE BÚSQUEDA» con chips reales `Papelera de reciclaje` (todos), `Escritorio`, `Documentos`, `Descargas`, `Imágenes`, `Música`, `Vídeos`; «TIPO DE ARCHIVO» con `Todos`, `Imágenes`, `Documentos`, `Vídeos`, `Audio`, `Archivos`; «DESTINO AL RESTAURAR» con `Ubicación original` y `Carpeta de recuperación`, explicando que en original se restaura en la ruta de origen (con sufijo ` (recuperado)` si ya existe) y en carpeta se guarda en `%USERPROFILE%\Recuperados`. Nada de «Unidad C: 512 GB NTFS» / «Unidad D: 2 TB NTFS».
  - Estados: `Idle` (invitación a analizar + botón `Analizar`, o tarjeta de error con `Reintentar` si `last_error`); `Scanning` (cargando sin porcentaje ni sectores inventados); `Results` (resumen real de recuperables y bytes, aviso de «sin datos» si los hay, aviso de papeleras ilegibles y error de restauración si lo hay, `Volver a analizar` y `Restaurar (N)` deshabilitado con 0 seleccionados); `Restoring` (progreso real `i de N` y barra `done/total`, destino indicado, botones deshabilitados); `Done` (restaurados/bytes y fallidos reales, botón `Volver a analizar`).
  - Lista de resultados (visible en `Results`, `Restoring` y `Done`): cabecera con `Seleccionar todo`/`Quitar selección` (solo interactiva en `Results` si hay seleccionables visibles) y «N seleccionados · bytes»; filas con selector, icono por tipo, nombre, ruta original completa (truncada visualmente), tamaño real, fecha de eliminación (`dd/mm/aaaa hh:mm` o «No disponible»), y estado real: `Recuperable`, `Sin datos` (no seleccionable), `Restaurado` (con la ruta final del archivo restaurado) o `Error` (con el motivo del fallo). Vacíos honestos: «No hay archivos en esta ubicación o tipo» / «La Papelera de reciclaje está vacía». Sin «calidad Excelente/Buena/Regular/Mala» ni porcentajes ficticios.
  - Pie honesto: la recuperación es real sobre la Papelera de reciclaje del usuario en unidades locales; los archivos eliminados permanentemente (Mayús+Supr, otros programas o Limpieza personalizada) no se pueden recuperar aquí y requieren herramientas forenses con administrador; la app no analiza sectores ni pide administrador.
  - Eliminar cualquier texto «simulado/mock/demo/test», `RECOVERY_DESTINATION` (`C:\Recuperado\`), sectores y «calidad».
- **Dashboard, Configuración y textos:** actualizar el pie del dashboard y las secciones de Configuración/Acerca de para incluir Recuperación entre los módulos reales (solo Papelera de reciclaje del usuario), dejar Speccy y licencia como mock, añadir Recuperación a la lista de estados que limpia «Restablecer datos de la aplicación» (sin deshacer restauraciones reales) y actualizar subtítulo de la página en `model.rs`. `health_score` y `pending_advice` no usan Recuperación (sin penalizaciones ni avisos ficticios).
- **Pruebas aisladas:** el motor se prueba con `RecoveryRoots` temporales que simulan papeleras (`$I`/`$R` sintéticos) y `recovered_dir`/`KnownFolders` temporales; helpers puros para parseo, validación de rutas, tipos, carpetas conocidas, fechas y nombres únicos; ninguna prueba automática llama a `RecoveryRoots::production`, APIs Win32 de SID/carpetas/unidades, `ShellExecuteW` ni toca la Papelera real o `%USERPROFILE%\Recuperados`; las pruebas de restauración escriben y borran solo dentro del directorio temporal.
- **Docs/dependencias:** actualizar `AGENTS.md`, `README.md`, `.opencode/agents/spec-verifier.md` y conteo de pruebas; añadir solo las features necesarias al crate `windows` 0.62 (`Win32_System_Time`, `Win32_System_Threading`, `Win32_Security_Authorization`; el resto ya existen), sin crates nuevos.

**Fuera de alcance (para futuras specs):**

- Análisis de discos a bajo nivel (sectores, MFT, USN Journal, firmas), recuperar archivos eliminados permanentemente fuera de la Papelera de reciclaje, `fsutil`, herramientas forenses o acceso a `\\.\X:`.
- Administrador/UAC, servicios, drivers, HKLM o cualquier operación que requiera elevación.
- Papeleras de otros usuarios/SID, unidades de red, ópticas, unidades desconectadas, Historial de archivos, instantáneas VSS/«Versiones anteriores», OneDrive u otras nubes.
- Vaciar la Papelera, borrar elementos «Sin datos»/huérfanos, eliminar permanentemente desde la app o cuarentena/respaldo de «Limpieza personalizada» (futura spec).
- Búsqueda por firmas, previsualización/miniaturas, estimación de calidad, informe CSV de recuperación o programación de tareas.
- Speccy, licencia/preferencias u otras páginas.

## Modelo de datos

Se reemplazan los tipos mock de Recuperación en `src/model.rs`. Se mantiene `FileKind` (con `color`, `soft_color`, `icon`).

```rust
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
    pub fn label(self) -> &'static str; // "Papelera de reciclaje", "Escritorio", ...
    pub fn icon(self) -> &'static str;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RecoveryDestination {
    Original,
    RecoveredFolder,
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

#[derive(Clone)]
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

#[derive(Clone)]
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
```

Reglas del modelo:

- Inicial: `phase = Idle`, `location = All`, `filter = None`, `destination = Original`, `items` vacío, `loaded = false`, `scanned_at/scan_warning/last_error = None`, `restore_progress = (0, 0)`, `last_restored/last_failed/last_bytes = 0`, `task_seq = 0`.
- `matches_location(item, location)`: `All` siempre; `Folder(f)` ⇔ `item.folder == Some(f)`.
- `matches_filter(item, filter)`: `None` siempre; `Some(k)` ⇔ `item.kind == k`.
- Visible = cumple ubicación **y** tipo. `is_selectable(item)` ⇔ `available && status == Pending`.
- `selected_totals(&self) -> (usize, u64)`: suma de elementos visibles, con `checked == true` y `is_selectable`.
- `visible_pending_count/bytes`: elementos visibles, disponibles y `Pending`.
- `visible_unavailable_count`: elementos visibles, `!available` y `Pending`.
- `is_busy(&self)`: `Scanning | Restoring`.
- La selección por defecto de elementos nuevos es `checked = false`; el usuario usa «Seleccionar todo» o marca filas.
- `restore_progress` refleja solo elementos procesados de la restauración en curso; nunca se usa un porcentaje inventado.

## Motor `src/recovery_engine.rs`

```rust
#[derive(Clone, Default)]
pub struct KnownFolders {
    pub desktop: Option<PathBuf>,
    pub documents: Option<PathBuf>,
    pub downloads: Option<PathBuf>,
    pub pictures: Option<PathBuf>,
    pub music: Option<PathBuf>,
    pub videos: Option<PathBuf>,
}

pub struct RecoveryRoots {
    /// En producción: `<unidad>:\$Recycle.Bin\<SID>` existentes de unidades fijas/extraíbles.
    /// En tests: directorios temporales que simulan la papelera.
    pub recycle_dirs: Vec<PathBuf>,
    /// Producción: `%USERPROFILE%\Recuperados`; tests: directorio temporal inyectado.
    pub recovered_dir: Option<PathBuf>,
    pub known_folders: KnownFolders,
}

impl RecoveryRoots {
    /// Solo producción. Resuelve SID, unidades, carpetas conocidas y recovered_dir.
    pub fn production() -> Result<Self, String>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedInfo {
    pub original_path: String,
    pub original_size: u64,
    pub deleted_filetime: u64,
}

pub struct ScanReport {
    pub items: Vec<RecoveryItem>,
    pub warnings: Vec<String>,
}

pub struct RestoredFile {
    pub destination: String,
    pub bytes: u64,
}

pub struct RestoreOutcome {
    pub id: String,
    pub result: Result<RestoredFile, String>,
}

/// Analiza (solo lectura) las papeleras configuradas.
pub fn scan_recycle_items(roots: &RecoveryRoots) -> Result<ScanReport, String>;

/// Restaura los IDs indicados. `progress(done, total)` se llama tras cada elemento.
/// `Err` solo para errores fatales previos al procesamiento (p. ej. destino de carpeta inválido).
pub fn restore_items(
    roots: &RecoveryRoots,
    ids: &[String],
    destination: RecoveryDestination,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Vec<RestoreOutcome>, String>;

// Helpers puros (testeables):
pub fn parse_info_bytes(bytes: &[u8]) -> Result<ParsedInfo, String>;
pub fn validate_original_path(raw: &str) -> Result<PathBuf, String>;
pub fn classify_file_kind(name: &str) -> FileKind;
pub fn classify_known_folder(path: &str, folders: &KnownFolders) -> Option<RecoveryFolder>;
pub fn format_systemtime(st: &windows::Win32::Foundation::SYSTEMTIME) -> String; // "dd/mm/aaaa hh:mm"
pub fn local_datetime() -> String; // fecha local real actual para scanned_at
```

Reglas del motor:

- `RecoveryRoots::production()` es la única función que usa APIs de Windows para descubrir SID (`OpenProcessToken`/`GetTokenInformation`/`ConvertSidToStringSidW`), unidades (`GetLogicalDriveStringsW`/`GetDriveTypeW`), carpetas conocidas (`SHGetKnownFolderPath`) y `FOLDERID_Profile`. Todos los handles se cierran con guardas RAII (`CloseHandle`, `LocalFree`, `CoTaskMemFree`). Cualquier fallo del SID devuelve `Err`; los fallos por unidad o carpeta conocida se omiten (`None`/no se añade) sin abortar.
- `scan_recycle_items` abre y cierra cada archivo por separado (`File::open`/`fs::read`), sin bloquear la UI (el llamador lo ejecuta en hilo de fondo); un `$I` ilegible o inválido se omite sin abortar el resto. No modifica nada.
- La lectura de `$R` en el análisis solo usa metadatos (`symlink_metadata`); no se abre el contenido para analizar.
- `restore_items` re-analiza las `roots` recibidas para localizar cada `id`; no acepta rutas de origen de la UI. Comprueba que cada ruta resuelta siga siendo hija directa del `recycle_dir` correspondiente antes de copiar o borrar.
- Si `destination == RecoveredFolder`: resolver `recovered_dir` antes del bucle; `None` → `Err("No se pudo resolver la carpeta de recuperación (%USERPROFILE%\\Recuperados).")`; si existe y no es directorio o `create_dir_all` falla → `Err`; si está dentro de un `recycle_dir` → `Err`.
- Si `destination == Original`: la carpeta padre se crea por elemento; los errores son por elemento.
- Nunca se sigue un punto de reanálisis ni se borra nada que no sea un `$I`/`$R` regular validado dentro de `recycle_dirs`.
- Nombres de destino únicos: comprobar existencia con `symlink_metadata` (incluye directorios/enlaces) y crear con `create_new(true)`; si la creación falla con «ya existe» se prueba el siguiente sufijo hasta 999; si se agotan, error por elemento.
- Copia por bloques (buffer 64 KiB), comprobando bytes totales contra `metadata.len()` de `$R`; si no coinciden o hay error de E/S, borrar la copia parcial nueva y devolver error. Después borrar `$I` y luego `$R` (ver reglas de fallo en Alcance).
- Los mensajes de error visibles están en español y describen la causa real (p. ej. «No se pudo copiar el archivo: acceso denegado», «El archivo ya no está en la Papelera de reciclaje», «No hay datos ($R) para este elemento»).

## Integración en `src/app.rs` y UI

- Mensajes privados del worker:
  ```rust
  enum RecoveryMsg {
      Scanned(Result<recovery_engine::ScanReport, String>),
      RestoreProgress(usize, usize),
      Restored(Result<Vec<recovery_engine::RestoreOutcome>, String>),
  }
  ```
- El polling con `cx.background_executor().timer(...)` comprueba `app.epoch == epoch && app.data.recovery.task_seq == seq` en cada mensaje; mensajes de workers antiguos se ignoran. `Scanned`/`Restored` terminan el bucle.
- `recovery_refresh`:
  - No hace nada si `data.recovery.is_busy()`.
  - `task_seq = wrapping_add(1)`, `phase = Scanning`, `last_error = None`, `scan_warning = None`; hilo llama a `RecoveryRoots::production()` y `scan_recycle_items`.
  - `Scanned(Ok(report))`: `items = report.items`, `loaded = true`, `scanned_at = Some(local_datetime())`, `scan_warning = (!warnings.is_empty()).then(|| warnings.join("; "))`, `phase = Results`, `last_error = None`, `restore_progress = (0, 0)`, `last_restored/last_failed/last_bytes = 0`; conserva `location`/`filter`/`destination`; actividad «Papelera analizada: N recuperables» (y M sin datos si los hay).
  - `Scanned(Err(error))`: `phase = if loaded { Results } else { Idle }`, `last_error = Some(error)`, toast de error; conserva los `items` previos si los había (no los sustituye por una lista vacía falsa).
- `recovery_set_location/filter/destination`: si `is_busy()` o el valor no cambia, no hacen nada; si cambian, actualizan solo el campo y `cx.notify()`. No invalidan `items` ni lanzan análisis.
- `recovery_toggle_file(index, cx)`: solo en `Results`; exige que el elemento exista, sea visible (ubicación y filtro) y `is_selectable`; alterna `checked`.
- `recovery_toggle_all(cx)`: solo en `Results`; selecciona todos los visibles seleccionables si no lo están todos, o los deselecciona si ya lo están; si no hay seleccionables visibles no hace nada.
- `recovery_restore(cx)`:
  - Requiere `phase == Results`, no ocupado y `(sel_count, _) = selected_totals()` con `sel_count > 0`.
  - Recoge los `id` de los elementos visibles, seleccionados y seleccionables; `task_seq += 1`, `phase = Restoring`, `restore_progress = (0, ids.len())`, `last_error = None`, `last_restored = 0`, `last_failed = 0`, `last_bytes = 0`.
  - Hilo: `RecoveryRoots::production()` y `restore_items`; envía `RestoreProgress(done, total)` desde el callback y `Restored(Ok(outcomes))` o `Restored(Err(error))`.
  - `RestoreProgress(done, total)`: actualiza `restore_progress = (done, total)` y `cx.notify()`.
  - `Restored(Ok(outcomes))`: aplica por `id` (`Restored { destination }`/`Failed(mensaje)`), `checked = false`, `available = false` solo en restaurados; suma `last_restored`, `last_bytes` (bytes copiados verificados) y `last_failed`; `phase = Done`; `restore_progress` queda en `(total, total)`; actividad con conteos reales; toast de éxito/éxito parcial/fallo; `cx.notify()`.
  - `Restored(Err(error))`: `phase = Results`, `last_error = Some(error)`, `restore_progress = (0, 0)`, `items` intactos, toast de error.
- `navigate`: al salir de `Page::Recovery` en `Scanning` se invalida `task_seq` y `phase` vuelve a `Results` (si `loaded`) o `Idle`; en `Restoring` no se invalida nada. Al entrar en `Page::Recovery` se llama a `recovery_refresh(cx)`; en `CcleanerApp::new` también si la página inicial es `Recovery` (`CCLEANER_MOCK_PAGE=recovery`).
- `reset_demo`: `data = AppData::initial()` deja Recovery en `Idle` vacío; `epoch += 1` invalida cualquier worker; el toast existente se ajusta para indicar que no se recuperan archivos ni se deshacen recuperaciones ya hechas.
- UI: los elementos interactivos llevan IDs (`rec-loc-*`, `rec-filter-*`, `rec-dest-original`, `rec-dest-folder`, `rec-scan`, `rec-rescan`, `rec-recover`, `rec-toggle-all`, `rec-row-<índice>`) y listeners que mutan `CcleanerApp` y llaman a `cx.notify()`. Se eliminan los textos y constantes mock.

## Plan de implementación

1. Añadir a `Cargo.toml` las features `Win32_System_Time`, `Win32_System_Threading` y `Win32_Security_Authorization` del crate `windows` 0.62 (sin crates nuevos).
2. Crear `src/recovery_engine.rs`: `KnownFolders`, `RecoveryRoots`, `RecoveryRoots::production()` (SID, unidades fijas/extraíbles, `SHGetKnownFolderPath`, `FOLDERID_Profile`), parseo `$I` v1/v2, validación de ruta original, clasificación por extensión y carpeta conocida, formateo local de `FILETIME`, análisis `scan_recycle_items`, restauración `restore_items` con nombres únicos y copia verificada, y avisos/errores honestos.
3. Escribir las pruebas del motor con `RecoveryRoots` temporales y `$I`/`$R` sintéticos (parseo, filtros/clasificación, análisis, restauración original/carpeta, colisiones, rollback, errores aislados, progreso) sin llamar a `RecoveryRoots::production` ni a APIs Win32.
4. Sustituir en `src/model.rs` los tipos mock (`Quality`, `RecoveryLocation` inventado, `RecoverableFile`, `mock_recovery_files`, `RECOVERY_DESTINATION`) por `RecoveryFolder`, `RecoveryLocation`, `RecoveryDestination`, `RecoveryItemStatus`, `RecoveryItem` y `RecoveryState`; actualizar `AppData::initial`, métodos de filtro/selección, subtítulo de `Page::Recovery` y pruebas de modelo (eliminar la aserción de 24 archivos mock).
5. Conectar `src/app.rs`: `RecoveryMsg`, `recovery_refresh`, `recovery_set_location`, `recovery_set_filter`, `recovery_set_destination`, `recovery_toggle_file`, `recovery_toggle_all`, `recovery_restore`, polling con `task_seq`/`epoch`, invalidación al salir durante análisis, integración en `navigate`, `CcleanerApp::new` y `reset_demo`; eliminar handlers/mock antiguos.
6. Reescribir `src/pages/recovery.rs` con la configuración real (ubicaciones, tipos, destino), estados `Idle/Scanning/Results/Restoring/Done`, lista de filas con estados reales y ruta restaurada/error, textos honestos y footer; sin sectores, calidad ni textos simulados.
7. Actualizar `src/pages/dashboard.rs`, `src/pages/settings.rs`, `AGENTS.md`, `README.md` y `.opencode/agents/spec-verifier.md` para declarar Recuperación real (solo Papelera de reciclaje del usuario) y Speccy/licencia como mock restante; actualizar conteo de pruebas.
8. Ejecutar `.\run.ps1 test --quiet`, `.\run.ps1 build`, `.\run.ps1 build --release`; smoke GUI con `CCLEANER_MOCK_PAGE=recovery` (análisis real en solo lectura de la Papelera del host) y prueba manual controlada con un archivo temporal desechable enviado a la Papelera y restaurado, verificando contenido y que desaparece de la Papelera (solo archivos de prueba propios, nunca datos del usuario).

## Criterios de aceptación

- [x] `AGENTS.md`, `README.md`, `.opencode/agents/spec-verifier.md`, Configuración, dashboard y subtítulo reflejan que Recuperación es real solo para la Papelera de reciclaje del usuario, que Speccy y licencia siguen mock, y que no se usa administrador/UAC ni análisis de sectores.
- [x] Al abrir Recuperación (incluido `CCLEANER_MOCK_PAGE=recovery`) se analiza en segundo plano la Papelera real del usuario con estado de carga; no existen los 24 archivos mock, `C:\Recuperado\`, sectores, porcentajes ficticios, «calidad» inventada ni textos «simulado/mock/demo/test».
- [x] `RecoveryRoots::production()` obtiene el SID del usuario actual con APIs Win32, enumera solo unidades locales fijas/extraíbles con `<raíz>$Recycle.Bin\<SID>` existente, resuelve `%USERPROFILE%\Recuperados` y las carpetas conocidas con `SHGetKnownFolderPath`, cierra handles/cadenas y degrada fallos opcionales a `None` sin inventar rutas.
- [x] `parse_info_bytes` acepta solo versiones 1 y 2, valida límites/UTF-16/longitud, recorta NULs finales y rechaza rutas inválidas (relativas, `..`, UNC, prefijos de dispositivo, caracteres inválidos, separador final, nombres reservados); un `$I` inválido o ilegible se omite sin abortar el resto.
- [x] El análisis empareja `$I`/`$R` en el mismo directorio, usa el tamaño real de `$R` cuando existe, lista los `$R` ausentes como «Sin datos» no seleccionables, ignora `$R` huérfanos y `desktop.ini`, rechaza puntos de reanálisis, calcula `id` estable, clasifica `FileKind` y `RecoveryFolder` reales (sin adivinar por nombre), ordena por fecha real descendente y reporta avisos de papeleras ilegibles sin sustituir resultados válidos por listas vacías falsas.
- [x] Los filtros de ubicación (Papelera/Escritorio/Documentos/Descargas/Imágenes/Música/Vídeos) y tipo (Todos/Imágenes/Documentos/Vídeos/Audio/Archivos) operan sobre los resultados reales sin relanzar workers; el destino se elige entre `Ubicación original` y `Carpeta de recuperación` (`%USERPROFILE%\Recuperados`).
- [x] `restore_items` re-analiza y valida orígenes antes de tocar nada, restaura en la ruta original o en `recovered_dir`, crea carpetas necesarias, nunca sobrescribe (sufijos ` (recuperado)`, ` (recuperado 2)`…), copia y verifica los bytes, y solo entonces elimina `$I` y `$R` restaurados; los archivos existentes en destino no se modifican y nunca se borran `$I`/`$R` no restaurados.
- [x] Errores y concurrencia: un elemento bloqueado/permisos/ausente falla solo para ese `id` y los demás continúan; una copia fallida deja la Papelera intacta y sin archivo parcial; un fallo al borrar `$I` revierte la copia; un destino de carpeta inválido devuelve error fatal antes de procesar; un `id` obsoleto falla honestamente; el progreso `(done, total)` se reporta por elemento real.
- [x] La UI muestra `Idle` (con `Analizar`/`Reintentar`), `Scanning` sin porcentaje ficticio, `Results` (recuperables, bytes, «sin datos», avisos, `Volver a analizar`, `Restaurar (N)`), `Restoring` (`i de N` real y barra `done/total`), `Done` (restaurados/bytes/fallidos) y filas con estados `Recuperable`/`Sin datos`/`Restaurado`/`Error` y ruta final o motivo; los botones/chips se deshabilitan correctamente durante operaciones y todos los controles tienen IDs y listeners.
- [x] Workers en hilo de fondo con `mpsc`, `task_seq` y `epoch`: mensajes antiguos no pisan el estado; salir durante el análisis descarta el resultado sin afectar a los datos; una restauración en curso termina y avisa aunque se cambie de página; al volver a Recuperación se re-analiza; el análisis/restauración nunca bloquea el hilo de GPUI.
- [x] `reset_demo` deja Recuperación en `Idle` vacío, invalida workers y no restaura archivos ni deshace restauraciones reales; la UI/Configuración/toast lo aclaran; `health_score` y `pending_advice` no usan datos ficticios de Recuperación.
- [x] Las pruebas automáticas de Recuperación usan solo `RecoveryRoots` temporales, `$I`/`$R` sintéticos y helpers puros; ninguna invoca `RecoveryRoots::production`, APIs Win32 de SID/unidades/carpetas, `ShellExecuteW` ni escribe fuera del directorio temporal; cubren parseo, validación, clasificación, análisis, restauración, colisiones, rollback, errores aislados, progreso y estado del modelo.
- [x] `.\run.ps1 test --quiet` pasa con las pruebas nuevas/actualizadas y `.\run.ps1 build`/`.\run.ps1 build --release` compilan sin errores ni warnings.
- [x] No se añaden crates nuevos; solo features necesarias del crate `windows` 0.62; no se usa administrador/UAC ni se modifican ajustes de Windows, servicios, HKLM o la Papelera de otros usuarios.

## Decisiones

- **Sí:** recuperar realmente desde la Papelera de reciclaje del usuario (`$Recycle.Bin\<SID>`) restaurando `$R` y retirando `$I`/`$R`. Es la única recuperación real posible a nivel usuario sin administrador ni acceso a disco crudo, y es exactamente lo que hace la Papelera de Windows.
- **Sí:** mostrar los `$I` sin `$R` como «Sin datos» no seleccionables e ignorar `$R` huérfanos. Es honesto (en el host puede haber restos de metadatos sin datos) y evita borrar archivos desconocidos.
- **Sí:** restaurar por defecto en la ubicación original, con opción de carpeta `%USERPROFILE%\Recuperados`; nunca sobrescribir y usar sufijo ` (recuperado)` si el nombre está ocupado. Evita pérdida de datos y permite destinos cuando la unidad original no está disponible.
- **Sí:** re-analizar y validar `$I`/`$R` en el worker de restauración, ignorando rutas de origen de la UI. Evita borrar/copiar rutas manipuladas o elementos que ya no están en la Papelera.
- **Sí:** copiar y verificar antes de borrar `$I` y `$R`; si falla la copia o el borrado de `$I`, revertir la copia nueva. Mantiene la Papelera intacta ante errores y no deja duplicados parciales.
- **Sí:** error aislado por elemento y error fatal solo por configuración de destino antes de procesar. Un archivo bloqueado no debe impedir recuperar los demás.
- **Sí:** informe real por elemento (`Restaurado` con ruta final, `Error` con motivo), progreso real `i de N`, sin porcentajes/sectores/calidades inventados.
- **Sí:** eliminar `Quality`, sectores, `C:\Recuperado\` y los 24 archivos mock en vez de ocultarlos.
- **Sí:** una restauración en curso no se cancela al cambiar de página; se aplica y avisa para no perder el resultado de una operación real. El análisis sí se descarta al salir.
- **No:** análisis de disco crudo/sectores/MFT/USN, recuperar eliminados permanentes fuera de la Papelera, administrador/UAC, otros SID, unidades de red, Historial de archivos/VSS/OneDrive, vaciar la Papelera o borrar huérfanos.
- **No:** cuarentena de «Limpieza personalizada» en esta spec (queda para una futura spec si se desea).

## Riesgos

| Riesgo | Mitigación |
| --- | --- |
| `$I` corrupto, truncado o de versión distinta provoca pánico o lista basura. | Parseo con comprobación de longitud y versión (solo 1/2), UTF-16 estricto, validación de ruta; se omite cualquier entrada inválida y se prueba con bytes sintéticos malformados. |
| `$R` ausente o huérfano (como restos presentes en el host). | Se lista «Sin datos» sin selección; los `$R` sin `$I` se ignoran; nunca se borra nada sin pareja `$I`+`$R` validada. |
| Ruta original maliciosa o `..`/UNC/dispositivo desde `$I`. | `validate_original_path` exige `X:\...` local, sin `..`, UNC, prefijos de dispositivo, separadores dobles ni caracteres inválidos; se re-valida en `restore_items`; destino nunca dentro de `recycle_dirs`. |
| Sobrescribir un archivo existente al restaurar. | `create_new(true)` + nombre único ` (recuperado)`/` (recuperado N)`; jamás se borra un destino preexistente; prueba de colisión. |
| Copia parcial o fallo de borrado deja estado incoherente. | Copiar por bloques, verificar bytes; si falla copia o borrado de `$I`, eliminar solo la copia nueva y mantener `$I`/`$R`; si el borrado de `$R` falla tras quitar `$I`, se informa restaurado (huérfano no listado). |
| Archivo bloqueado/permisos/espacio insuficiente. | Error capturado por elemento; los demás continúan; sin pánico ni aborto global. |
| Papelera de una unidad ilegible o ausente. | Directorios inexistentes se omiten; errores de lectura se recogen como aviso y se sigue con las demás; si ninguna es legible se devuelve error visible sin lista vacía falsa. |
| Carpetas conocidas redirigidas (OneDrive) o no resolubles. | Se resuelven con `SHGetKnownFolderPath`; fallo → `None` y esa ubicación no clasifica elementos; nunca se adivina por `%USERPROFILE%`. |
| Rutas largas (>260) o nombres con varios puntos/Unicode. | Se usan APIs `std::fs` (soporte de rutas largas de Rust) y sufijos antes de la última extensión; se conserva Unicode y se prueba con nombres con puntos/acentos. |
| Worker viejo pisa el estado o cambia de página a mitad. | `task_seq` + `epoch` en cada mensaje; análisis descartado al salir; restauración continúa y se reporta; reset invalida por `epoch`. |
| `reset_demo` durante una restauración parece deshacerla. | El reset solo limpia memoria e invalida mensajes; nunca borra archivos ya restaurados; textos de Configuración/toast lo explican. |
| Pruebas tocan la Papelera real o borran archivos del usuario. | `RecoveryRoots` inyectadas con directorios temporales únicos; prohibido `RecoveryRoots::production`/APIs Win32 en tests; limpieza de temporales con `Drop`; smoke manual solo con archivo desechable propio. |

## Qué **no** entra en esta spec

- Análisis de discos a bajo nivel, sectores, MFT, USN Journal, firmas o recuperación de archivos eliminados permanentemente fuera de la Papelera de reciclaje.
- Administrador/UAC, `fsutil`, herramientas forenses, acceso a `\\.\X:` o modificación de discos.
- Papeleras de otros usuarios/SID, red, ópticas, Historial de archivos, instantáneas VSS/«Versiones anteriores», OneDrive u otras nubes.
- Vaciar la Papelera, borrar elementos «Sin datos»/huérfanos o eliminar archivos desde esta página.
- Cuarentena o respaldo de archivos borrados por «Limpieza personalizada» (futura spec).
- Previsualizaciones, estimación de calidad, búsqueda por contenido, CSV de recuperación, tareas programadas.
- Speccy, licencia/preferencias u otras páginas.
