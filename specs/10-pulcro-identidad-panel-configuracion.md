# SPEC 10 — Pulcro: identidad libre, panel de salud configurable, configuración persistente, logo y splash

> **Estado:** Aprobado
> **Depende de:** SPEC 09
> **Fecha:** 2026-12-27
> **Objetivo:** Retirar toda la identidad comercial (CCleaner, «Professional Plus» y licencia/clave), renombrar la aplicación a **Pulcro** (propuesta centralizada en `src/brand.rs`), añadir un **logo vectorial** y un **splash** al abrir, hacer que el **Panel de salud** sea configurable y que la **Configuración** sea real y persistente en `%LOCALAPPDATA%\Pulcro\settings.ini`, sin crates nuevos y sin tocar el sistema fuera de ese archivo de preferencias.

## Por qué existe esta spec

La aplicación todavía se presenta como «CCleaner · Professional Plus»: el título de ventana, el sidebar (`CCleaner` / `PROFESSIONAL PLUS`, tarjeta «Professional Plus · Licencia activa»), la página Configuración (tarjeta de licencia ficticia con clave `CCPP-2026-…`, fecha y dispositivos inventados, botón «Gestionar licencia»), el «Acerca de» («Versión 1.0.0 · Edición Professional Plus»), el pie del dashboard («solo la licencia se genera en memoria»), README y textos legales. Además:

- La página **Configuración** mezcla una licencia ficticia con interruptores que no hacen nada (`auto_analyze`, `auto_update`, `notifications`, `telemetry`, `advanced_clean`); solo `registry_backup` tiene efecto real y nada se guarda al cerrar la app.
- El **Panel de salud** ya usa datos reales, pero no es configurable, el botón «Analizar equipo» solo analiza Limpieza, su pie menciona la licencia y su tarjeta de actividad usa el texto fijo «Hace un momento».
- No hay **logo** ni **pantalla de inicio**: al abrir aparece directamente el panel con una «C» roja y el nombre de otra marca.
- El proyecto va a ser una aplicación **libre y gratuita**, por lo que no debe mostrar clave, activación, edición de pago ni marcas de terceros.

Esta spec resuelve todo lo anterior: identidad propia **Pulcro**, logo vectorial reutilizable, splash breve al arrancar, preferencias reales persistidas y un Panel de salud configurable desde Configuración. Único efecto lateral nuevo permitido: escribir `%LOCALAPPDATA%\Pulcro\settings.ini` (y los datos que ya escribían los motores reales, movidos de `CCleanerPlus` a `Pulcro`). Nada de administrador/UAC, WMI, procesos externos ni escrituras en registro/servicios.

## Alcance

**Incluido:**

- **Marca centralizada (`src/brand.rs`, sin GPUI):**
  ```rust
  pub const APP_NAME: &str = "Pulcro";
  pub const APP_TAGLINE: &str = "Limpieza, rendimiento y diagnóstico para Windows";
  pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION"); // Cargo.toml → 1.0.0
  pub const APP_ID: &str = "pulcro";
  pub const DATA_DIR_NAME: &str = "Pulcro";
  pub const WINDOW_TITLE: &str = "Pulcro";
  pub const APP_LICENSE_LABEL: &str = "Software libre · licencia MIT";
  pub const ENV_PAGE: &str = "PULCRO_PAGE";
  pub const ENV_PAGE_LEGACY: &str = "CCLEANER_MOCK_PAGE"; // alias compatible
  pub const ENV_NO_SPLASH: &str = "PULCRO_NO_SPLASH";
  ```
  - `Cargo.toml`: `name = "pulcro"`, `version = "1.0.0"` (binario `pulcro.exe`; actualizar `Cargo.lock`); sin dependencias nuevas.
  - `src/main.rs`: título de ventana `Pulcro`, `app_id = Some("pulcro")`, documentación de módulo con el nombre nuevo.
  - **Retirar toda marca comercial visible**: `CCleaner`, `Professional Plus`, `Edición`, clave `CCPP-…`, «Licencia activa», «Gestionar licencia», `license_demo`, textos de licencia en dashboard/configuración/about/README/ayuda legal. El nombre visible de la página de información del sistema pasa de «Speccy» a **«Sistema»** en el sidebar (título «Información del sistema»); «Desfragmentador» y «Recuperación» se mantienen genéricos. Las specs históricas `specs/01..09` no se reescriben; los identificadores internos de tests (`CCleanerMockTests`) y el alias de entorno `CCLEANER_MOCK_PAGE` pueden permanecer por compatibilidad, pero no se muestran al usuario.
  - **Licencia libre:** añadir `LICENSE` con texto MIT y mostrarlo en «Acerca de» (`Licencia: Software libre · MIT`), en README y en el pie del splash. Sin claves, activaciones ni funciones bloqueadas.
  - **Directorios de datos**: mover los datos de producción de `%LOCALAPPDATA%\CCleanerPlus\...` a `%LOCALAPPDATA%\Pulcro\...`:
    - `Pulcro\settings.ini` (nueva configuración persistente),
    - `Pulcro\registry-backups`,
    - `Pulcro\driver-reports`,
    - `Pulcro\software-reports`,
    - `Pulcro\storage-reports`.
    Actualizar las rutas de producción y pruebas que las asserts en `src/registry_engine.rs`, `src/driver_engine.rs`, `src/software_engine.rs`, `src/storage_engine.rs`. Los datos antiguos en `%LOCALAPPDATA%\CCleanerPlus` **no se borran ni se migran automáticamente** (quedan disponibles manualmente); README lo indica.
  - **Documentación**: README pasa a titulares «Pulcro — Limpieza y diagnóstico libre para Windows», módulos, estructura (`brand.rs`, `logo.rs`, `settings_engine.rs`, `pages/splash.rs`), descripción de la configuración persistente, splash/logo/licencia MIT, y aviso legal independiente sin marcas de terceros. `AGENTS.md` y `.opencode/agents/spec-verifier.md`: actualizar nombre/identidad libre, `%LOCALAPPDATA%\Pulcro`, preferencias persistentes, splash/logo, pruebas nuevas y reglas de aislamiento (las pruebas de settings usan archivos temporales, nunca `%LOCALAPPDATA%\Pulcro`).
- **Logo vectorial reutilizable (`assets/logo.svg` + `src/logo.rs`):**
  - `assets/logo.svg` (viewBox `0 0 64 64`) como fuente de verdad: cuadrado redondeado verde azulado `#0F766E` (`rx=14`) con una hoja/pluma blanca estilizada, una línea/vena y una chispa clara (`#A7F3D0`). El logo no usa la letra «C» de la marca anterior ni rojo corporativo.
  - Nuevo `src/logo.rs` con widget GPUI `pub fn logo(size: f32) -> impl IntoElement` (o `AnyElement`) que dibuja la misma geometría con `canvas`/`PathBuilder` (como el anillo de salud de `widgets.rs`), escalable y sin depender de imágenes externas ni crates nuevos; variante/colores para fondo oscuro y claro si hace falta.
  - Usos: sidebar (sustituye el cuadro rojo «C»), splash (logo grande), tarjeta «Acerca de» en Configuración y README (`![Logo](assets/logo.svg)`). No se usa `WindowOptions.icon` para el icono nativo del `.exe`: GPUI 0.3 solo lo documenta para X11; el icono nativo de Windows queda fuera de alcance sin recursos/compilador adicional.
  - **Identidad visual**: actualizar `theme::ACCENT`/`ACCENT_HOVER`/`ACCENT_SOFT` a la paleta de marca verde azulada (`0x0F766E` / `0x0D5F59` / `0xCFFAF3`) para que botones/enlaces/acentos acompañen al logo; mantener el resto de la paleta y contrastes. Sidebar: logo + «Pulcro» + subtítulo «LIMPIEZA LIBRE»; pie del sidebar sin tarjeta de licencia («v1.0.0 · Software libre »).
- **Splash al abrir (`src/pages/splash.rs` + estado/timer en `src/app.rs`):**
  - Al iniciar la app (antes de mostrar sidebar/header/página), si el ajuste `show_splash` está activo y `PULCRO_NO_SPLASH` no es `1`/`true`, se muestra una pantalla de inicio a tamaño completo (~1,2 s) con:
    - fondo oscuro de marca (tono sidebar `#141920`), logo grande (~112 px) centrado,
    - nombre `Pulcro` (grande, blanco), tagline `Limpieza, rendimiento y diagnóstico para Windows`,
    - indicador de carga discreto y real (3–4 puntos animados por frames de temporizador, sin porcentaje ficticio),
    - pie `v1.0.0 · Software libre · licencia MIT` / «Sin cuentas ni claves».
  - Implementación: `CcleanerApp` guarda `splash_active: bool`, `splash_frame: u8`, `startup_auto_analyzed: bool` y `startup_error: Option<String>`. `CcleanerApp::new` carga primero las preferencias; si `show_splash` está activo crea/activa el splash y lanza una tarea `cx.spawn` con timers de ~300 ms (4 frames) que incrementa `splash_frame`, repinta el indicador y al terminar llama a `finish_splash`; si está desactivado (ajuste o `PULCRO_NO_SPLASH`) no hay splash y se llama a `finish_splash` de inmediato. `finish_splash` pone `splash_active = false`, `cx.notify()`, muestra el error de carga de preferencias si lo hubo y lanza **una sola vez** `clean_analyze` si `auto_analyze_on_start` está activo.
  - Mientras `splash_active` es true, `impl Render` renderiza únicamente `pages::splash::render(self.splash_frame)` (sin sidebar, header, toast ni modales); al terminar se renderiza la app normal (con la página inicial de `PULCRO_PAGE`/alias o Dashboard).
  - El splash no bloquea el hilo de GPUI ni lanza trabajos pesados durante los frames; los workers de la página inicial (p. ej. Speccy/Recuperación si se abrió con `PULCRO_PAGE`) pueden iniciarse como hoy en `new` o al terminar el splash, sin afectar la animación. `reset_demo` no muestra el splash de nuevo. `PULCRO_NO_SPLASH=1` facilita smoke tests y capturas; el alias `CCLEANER_MOCK_PAGE` sigue seleccionando la página inicial.
- **Preferencias reales y persistentes (`src/settings_engine.rs` + `src/model.rs`):**
  - Nuevo motor GPUI-free `src/settings_engine.rs`:
    ```rust
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct SettingsValues {
        pub registry_backup: bool,
        pub auto_analyze_on_start: bool,
        pub show_splash: bool,
        pub dashboard_show_advice: bool,
        pub dashboard_show_activity: bool,
    }
    impl Default for SettingsValues { /* registry_backup=true, auto_analyze_on_start=false,
        show_splash=true, dashboard_show_advice=true, dashboard_show_activity=true */ }

    pub struct SettingsRoots { pub file_path: PathBuf }
    impl SettingsRoots { pub fn production() -> Option<Self>; } // %LOCALAPPDATA%\Pulcro\settings.ini (SHGetKnownFolderPath FOLDERID_LocalAppData)

    pub fn parse_settings(text: &str) -> SettingsValues;
    pub fn serialize_settings(values: &SettingsValues) -> String;
    pub fn load_settings(roots: &SettingsRoots) -> Result<SettingsValues, String>; // archivo ausente → defaults (Ok)
    pub fn save_settings(roots: &SettingsRoots, values: &SettingsValues) -> Result<(), String>;
    pub fn reset_settings(roots: &SettingsRoots) -> Result<(), String>; // escribe defaults
    pub fn should_show_splash(values: &SettingsValues, no_splash_env: Option<&str>) -> bool;
    ```
    - Formato INI UTF-8 simple, legible: cabecera `# Pulcro settings`, `version=1` y una línea `clave=1|0` por campo (`registry_backup`, `auto_analyze_on_start`, `show_splash`, `dashboard_show_advice`, `dashboard_show_activity`).
    - `parse_settings`: ignora comentarios (`#`/`;`), líneas vacías, claves desconocidas y valores inválidos; cada campo ausente/inválido toma su default; nunca entra en pánico con texto corrupto.
    - `save_settings`: crea el directorio padre si falta, escribe en un archivo temporal en el mismo directorio y lo renombra al destino (limpiando el temporal si falla); devuelve error visible en español si no se puede crear/escribir; verifica la escritura. `reset_settings` escribe defaults de la misma forma. `load_settings`: error de E/S distinto de «no existe» devuelve `Err`; archivo ausente devuelve defaults.
    - `should_show_splash`: `false` si `no_splash_env` es `Some("1"|"true"|"TRUE")` o `values.show_splash == false`; `true` en otro caso.
    - Solo producción resuelve `%LOCALAPPDATA%`; las pruebas usan `SettingsRoots` con archivo temporal y nunca leen/escriben `%LOCALAPPDATA%\Pulcro`.
  - `src/model.rs` — nuevo `SettingsState` real (sin licencia ni interruptores ficticios):
    ```rust
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct SettingsState {
        pub registry_backup: bool,
        pub auto_analyze_on_start: bool,
        pub show_splash: bool,
        pub dashboard_show_advice: bool,
        pub dashboard_show_activity: bool,
    }
    impl Default for SettingsState { /* mismos defaults que SettingsValues */ }
    impl SettingsState {
        pub fn from_values(values: &SettingsValues) -> Self;
        pub fn to_values(&self) -> SettingsValues;
    }
    ```
    Eliminar `auto_update`, `notifications`, `telemetry`, `advanced_clean`, `license_key`, `license_until`, `license_devices`; `AppData::initial()` usa `SettingsState::default()` sin I/O de disco.
  - `src/app.rs`:
    - `CcleanerApp::new` carga `settings_engine::load_settings(SettingsRoots::production())`: si `Ok(values)` aplica a `data.settings`; si `Err(e)` mantiene defaults y guarda `startup_error = Some(e)` para mostrar toast tras el splash; si no hay `%LOCALAPPDATA%`/producción, defaults.
    - `SettingKey` pasa a `{ RegistryBackup, AutoAnalyzeOnStart, ShowSplash, DashboardShowAdvice, DashboardShowActivity }`; `toggle_setting` invierte el campo en memoria, convierte a `SettingsValues` y llama a `save_settings(production)`. Si guardar falla: revierte el cambio en memoria y muestra toast de error real («No se pudo guardar la configuración: …»); si guarda bien, `cx.notify()`. `show_splash` y `auto_analyze_on_start` se aplican en el próximo inicio (la UI lo indica); `dashboard_*` y `registry_backup` tienen efecto inmediato.
    - Eliminar `license_demo`.
    - `reset_demo`: además de resetear el estado en memoria, escribe las preferencias por defecto con `reset_settings` (si falla, toast de error); no borra los `.reg`/informes ya generados ni toca el sistema; el toast indica que también se restablecieron preferencias y que el splash no se vuelve a mostrar en esta sesión.
  - **Configuración UI (`src/pages/settings.rs`):**
    - Eliminar por completo la tarjeta de licencia, `license_key`, botón «Gestionar licencia» y cualquier texto «Professional Plus».
    - Columna izquierda:
      - Tarjeta **«Panel de salud»**: interruptores reales `dashboard_show_advice` («Mostrar recomendaciones de salud en el panel») y `dashboard_show_activity` («Mostrar actividad reciente en el panel»), con descripción de efecto inmediato.
      - Tarjeta **«Limpieza, registro e inicio»**: `registry_backup` («Copia de seguridad del registro»; aviso: sin ella no se corrige HKCU y ya bloquea la corrección), `auto_analyze_on_start` («Analizar archivos basura al abrir»; solo lectura, se ejecuta tras el splash; default desactivado) y `show_splash` («Mostrar pantalla de inicio (splash) al abrir»; se aplica al próximo inicio).
      - Cada fila mantiene `id="setting-{key:?}"`, listener `toggle_setting` y `w::toggle`, pero solo con los 5 ajustes reales; descripciones claras en español; sin «Actualizaciones automáticas», «Notificaciones», «Datos de uso anónimos» ni «Limpieza avanzada».
    - Columna derecha:
      - **«Datos de la aplicación»**: texto actualizado sin menciones a licencia (todos los módulos son reales/solo lectura cuando aplica); lista «Restablecer devuelve» añadiendo «Las preferencias y la configuración del panel (se guardan en `%LOCALAPPDATA%\Pulcro\settings.ini` como valores por defecto)» y aviso de que no recupera archivos/claves ni revierte acciones reales; botón `settings-reset` existente.
      - **«Acerca de»**: logo `logo(48)`, nombre `Pulcro`, `Versión 1.0.0 · Software libre y gratuito`, filas Interfaz/Lenguaje/Licencia (`MIT`)/Datos/Plataforma, y nota «Proyecto independiente y gratuito sin afiliación con productos comerciales de terceros». Sin «Edición Professional Plus» ni marcas ajenas.
    - Título/subtítulo de `Page::Settings`: «Configuración» / «Preferencias, panel de salud y datos de la aplicación».
- **Panel de salud configurable (`src/pages/dashboard.rs`):**
  - Leer `data.settings`:
    - Si `dashboard_show_advice`: mostrar como hoy la lista de recomendaciones reales (`pending_advice`) y el botón primario según la primera tarea pendiente. Si está desactivado: ocultar la lista de consejos y mostrar un resumen neutro («Recomendaciones ocultas desde Configuración»), manteniendo anillo, puntuación, etiqueta y botones.
    - Si `dashboard_show_activity`: mostrar la tarjeta «Actividad reciente» como hoy. Si está desactivado: no renderizar esa tarjeta y «Acciones rápidas» ocupa todo el ancho de la fila 3 (sin hueco vacío).
  - Botones: renombrar `Analizar equipo` a **«Analizar limpieza»** (su acción real es navegar a Limpieza y lanzar `clean_analyze`, no un análisis de todos los módulos); `Revisar y optimizar` sigue yendo a la primera página pendiente o a Limpieza.
  - Pie del dashboard: eliminar «solo la licencia se genera en memoria…»; texto nuevo: «Todos los módulos usan datos reales de tu usuario en solo lectura o con acciones explícitas; Pulcro es software libre y funciona en local sin cuentas ni claves».
  - El resto de tarjetas (anillo, almacenamiento real, tiles de basura/registro/inicio/actualizaciones, acciones rápidas, actividad) sigue usando los datos reales existentes sin métricas ficticias; no se cambia la fórmula de `health_score` ni `pending_advice`. Actualizar `Page::Speccy.nav_label()` a «Sistema» y el texto del pie/descripción de módulos en README para no usar la marca antigua.
  - **Auto-análisis al abrir**: cuando `auto_analyze_on_start` es true, `finish_splash` llama una sola vez a `clean_analyze` (worker real de solo lectura, sin borrar nada); el Panel/Tile de basura se actualiza al terminar. No se repite en `reset_demo` ni al navegar.
- **Pruebas aisladas y deterministas:**
  - `src/settings_engine.rs`: tests con `SettingsRoots` en directorio temporal (helpers propios `TempDir`/`Drop`) para defaults, roundtrip guardar→cargar, parseo con comentarios/claves desconocidas/valores inválidos/líneas corruptas, archivo ausente→defaults, error de E/S (padre inválido/archivo como directorio) sin pánico, `save_settings` crea directorios y no deja temporales, `reset_settings`, `should_show_splash` con combinaciones de ajuste/entorno. Nunca usa `SettingsRoots::production` ni toca `%LOCALAPPDATA%`.
  - `src/model.rs`: `SettingsState` defaults y conversión `SettingsValues`↔`SettingsState`, ausencia de campos de licencia (compilación), títulos/subtítulos nuevos (`Settings` sin «licencia», `Speccy` nav label «Sistema»), `health_score`/`pending_advice` siguen en 100/vacío; `ActivityKind` sin cambios de contrato.
  - `src/brand.rs`/`src/logo.rs`: pruebas de constantes (nombre/versión/id sin «CCleaner»/«Professional»/«Plus», `should_show_splash` si vive en brand/settings); el widget de logo es visual y se comprueba por compilación y smoke GUI.
  - Actualizar pruebas existentes de motores que afirmen rutas de producción `CCleanerPlus` a `Pulcro`; el resto de pruebas existentes (88) deben seguir pasando; actualizar conteo de pruebas en `AGENTS.md`/README.
  - `.\run.ps1 test --quiet`, `cargo build`, `cargo build --release` sin errores ni warnings; smoke GUI con `PULCRO_NO_SPLASH=1 PULCRO_PAGE=settings` y sin `PULCRO_NO_SPLASH` para ver el splash y la transición (la app permanece viva y luego muestra el panel/configuración); smoke de persistencia con archivo temporal/config real controlada (activar/desactivar un ajuste, reiniciar y comprobar que se conserva; no tocar datos del usuario fuera de `%LOCALAPPDATA%\Pulcro\settings.ini`).
- **Docs/dependencias:** actualizar `README.md`, `AGENTS.md`, `.opencode/agents/spec-verifier.md`, `docs` referencias; añadir `LICENSE` MIT y `assets/logo.svg`; sin crates nuevos; las features de `windows` 0.62 existentes siguen siendo suficientes (para `FOLDERID_LocalAppData` ya se usa `SHGetKnownFolderPath`/Com; no añadir features nuevas salvo que el compilador lo exija, nunca crates nuevos).

**Fuera de alcance (para futuras specs):**

- Licencia comercial, claves, activación, edición de pago, cuenta de usuario, nube, telemetría, auto-actualizador real o notificaciones del sistema operativo.
- Icono nativo del `.exe`/instalador de Windows, firma de código, empaquetado MSI/MSIX, recursos RC y compilación con `rc.exe` (GPUI 0.3 no expone icono de ventana en Windows).
- Migración automática de backups/informes antiguos de `%LOCALAPPDATA%\CCleanerPlus`; solo se usan los nuevos directorios `Pulcro` y los antiguos quedan intactos.
- Rediseño completo de colores/tema de todas las páginas, animaciones complejas o sonidos del splash; solo se ajustan los acentos de marca y el splash breve.
- Otros renombres internos de archivos/módulos históricos (`speccy_engine.rs`, claves de test `CCleanerMockTests`) o reescritura de specs anteriores.
- Nuevas métricas o cambios en las fórmulas de salud/avisos; funciones de red/inicio de sesión.

## Modelo de datos

`src/model.rs` reemplaza `SettingsState` y conserva `SettingsValues` en `src/settings_engine.rs` (o reexporta conversiones desde model, sin dependencia circular: `settings_engine` define `SettingsValues`/`SettingsRoots`/funciones y `model.rs` importa `crate::settings_engine::SettingsValues` como ya hace con `clean_engine`).

```rust
// src/settings_engine.rs
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsValues {
    pub registry_backup: bool,
    pub auto_analyze_on_start: bool,
    pub show_splash: bool,
    pub dashboard_show_advice: bool,
    pub dashboard_show_activity: bool,
}

impl Default for SettingsValues {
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

pub struct SettingsRoots {
    pub file_path: std::path::PathBuf,
}

impl SettingsRoots {
    pub fn production() -> Option<Self>; // %LOCALAPPDATA%\Pulcro\settings.ini
}

pub fn parse_settings(text: &str) -> SettingsValues;
pub fn serialize_settings(values: &SettingsValues) -> String;
pub fn load_settings(roots: &SettingsRoots) -> Result<SettingsValues, String>;
pub fn save_settings(roots: &SettingsRoots, values: &SettingsValues) -> Result<(), String>;
pub fn reset_settings(roots: &SettingsRoots) -> Result<(), String>;
pub fn should_show_splash(values: &SettingsValues, no_splash_env: Option<&str>) -> bool;

// src/model.rs
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsState {
    pub registry_backup: bool,
    pub auto_analyze_on_start: bool,
    pub show_splash: bool,
    pub dashboard_show_advice: bool,
    pub dashboard_show_activity: bool,
}

impl Default for SettingsState { /* igual que SettingsValues::default() */ }
impl SettingsState {
    pub fn from_values(values: &SettingsValues) -> Self;
    pub fn to_values(&self) -> SettingsValues;
}
```

Reglas del modelo/ajustes:

- Sin `license_key`, `license_until`, `license_devices`, `auto_update`, `notifications`, `telemetry` ni `advanced_clean`.
- `AppData::initial()` no hace I/O: usa `SettingsState::default()`. La carga real ocurre en `CcleanerApp::new` y un error de lectura conserva defaults y se informa tras el splash.
- Cada cambio de ajuste se persiste inmediatamente; si falla la escritura, se revierte el valor en memoria y se muestra error (la UI nunca miente sobre lo guardado).
- `registry_backup = false` mantiene el bloqueo ya existente de corrección del registro (con backup obligatorio) y su aviso; no se cambia esa regla de seguridad.
- `auto_analyze_on_start` solo lanza el análisis real de Limpieza (solo lectura) una vez tras el splash; no borra archivos ni analiza automáticamente otros módulos.
- `show_splash` y `auto_analyze_on_start` afectan al siguiente arranque; `dashboard_show_advice`, `dashboard_show_activity` y `registry_backup` son inmediatos.
- `Page::Settings.nav_label() = "Configuración"`, `title() = "Configuración"`, `subtitle() = "Preferencias, panel de salud y datos de la aplicación"`; `Page::Speccy.nav_label() = "Sistema"` (title se mantiene «Información del sistema»).

## Motor `src/settings_engine.rs`

- `SettingsRoots::production()` resuelve `SHGetKnownFolderPath(FOLDERID_LocalAppData)` (misma vía que los motores existentes, con `CoTaskMemFree`) y devuelve `Some(SettingsRoots { file_path: local.join("Pulcro").join("settings.ini") })`; si no se puede resolver `%LOCALAPPDATA%`, `None` y la app funciona con defaults en memoria + toast si intenta guardar.
- `parse_settings`: recorte de `\r`, espacios; saltos `\n`; comentarios `#`/`;`; split en el primer `=`; claves conocidas con valor `"1"`/`"true"` → true, `"0"`/`"false"` → false (case-insensitive), otro → ignora la línea; claves desconocidas ignoradas; cada campo parte del default.
- `serialize_settings`: cabecera `# Pulcro settings`, `version=1`, líneas en orden fijo `registry_backup=1\n…` con `\n` final; sin timestamps ni estado variable para que el roundtrip sea determinista.
- `load_settings`: `fs::read_to_string`; si `NotFound` → `Ok(SettingsValues::default())`; otro error → `Err("No se pudo leer la configuración: {e}")`; decodificación UTF-8 inválida se maneja con error legible o pérdida controlada (no pánico).
- `save_settings`: `create_dir_all(parent)`, escribir `file_path.with_extension("ini.tmp")` (mismo directorio) y `fs::rename` al destino; si falla, limpiar el temporal y devolver `Err("No se pudo guardar la configuración: {e}")`; nunca escribe fuera del directorio de `file_path`.
- `reset_settings`: `save_settings(roots, &SettingsValues::default())`.
- `should_show_splash(values, env)`: false si `env` es `Some("1"|"true"|"TRUE")` o `!values.show_splash`; true en otro caso.
- Las pruebas usan únicamente `SettingsRoots` con rutas temporales únicas (`std::env::temp_dir()`), nunca `%LOCALAPPDATA%` ni `%LOCALAPPDATA%\CCleanerPlus`; en Windows `TempDir`/`Drop` limpia recursivamente.

## Identidad, logo y splash

```rust
// src/brand.rs (sin GPUI)
pub const APP_NAME: &str = "Pulcro";
pub const APP_TAGLINE: &str = "Limpieza, rendimiento y diagnóstico para Windows";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const APP_ID: &str = "pulcro";
pub const DATA_DIR_NAME: &str = "Pulcro";
pub const WINDOW_TITLE: &str = "Pulcro";
pub const APP_LICENSE_LABEL: &str = "Software libre · licencia MIT";
pub const ENV_PAGE: &str = "PULCRO_PAGE";
pub const ENV_PAGE_LEGACY: &str = "CCLEANER_MOCK_PAGE";
pub const ENV_NO_SPLASH: &str = "PULCRO_NO_SPLASH";

// src/logo.rs (GPUI)
pub fn logo(size: f32) -> impl IntoElement; // cuadrado redondeado teal + hoja blanca + chispa
```

- `assets/logo.svg` (64×64): `<rect x="4" y="4" width="56" height="56" rx="14" fill="#0F766E"/>`, hoja/pluma blanca con vena y chispa `#A7F3D0`; sin letras ni marca de terceros. El widget `logo(size)` dibuja la misma composición con `canvas`/`PathBuilder` (o divs redondeados si `canvas` no es viable, manteniendo la misma silueta), soporta cualquier tamaño y fondo claro/oscuro.
- Sidebar: `brand` usa `logo(38.0)` en lugar del chip «C»; título `Pulcro`; subtítulo `LIMPIEZA LIBRE` (color de acento de marca); footer reemplaza la tarjeta de licencia por una tarjeta compacta «Pulcro v1.0.0» + «Software libre · sin cuentas ni claves» (sin `dot` verde de “Licencia activa”).
- Splash (`src/pages/splash.rs::render(frame: u8) -> AnyElement`): pantalla `size_full()` con fondo `#141920`, columna centrada: `logo(112.0)`, `Pulcro` (40–44 px, blanco, bold), `APP_TAGLINE` (13 px, `SIDEBAR_TEXT`), 3–4 puntos/indicador de carga animados según `frame % 4`, y pie `v1.0.0 · Software libre · licencia MIT` + «Sin cuentas ni claves». Sin botones ni porcentajes; `id("splash-root")`.
- Tiempo total del splash ~1.2 s (4 frames × 300 ms); la animación y el paso a la app corren en tareas GPUI con `cx.spawn` + `background_executor().timer`, guardadas por `epoch`/`splash_active`; nunca bloquean el hilo de UI. Con `PULCRO_NO_SPLASH=1/true` o `show_splash=false` no se renderiza ni se espera.
- `CcleanerApp::new`:
  1. Carga `SettingsValues` desde `SettingsRoots::production()` (error → defaults + `startup_error`).
  2. Parsea página inicial con `PULCRO_PAGE` o alias `CCLEANER_MOCK_PAGE` (mismos valores `dashboard|clean|registry|performance|drivers|software|defrag|recovery|speccy|settings`; `speccy` sigue siendo el nombre interno de la página de sistema).
  3. Decide splash con `should_show_splash`; si sí, `splash_active=true`, frame 0, lanza timers; si no, `finish_splash` inmediato.
  4. El refresco automático de la página inicial (Performance/Drivers/Software/Defrag/Recovery/Speccy) puede lanzarse en `new` como hoy; el splash solo oculta la UI, no bloquea esos workers.
  5. Al terminar el splash: muestra `startup_error` como toast si existe; si `auto_analyze_on_start` y aún no se lanzó, llama a `clean_analyze(cx)` una vez; `cx.notify()`.
- `impl Render`: si `splash_active` devuelve `pages::splash::render(self.splash_frame)`; en otro caso renderiza la app actual (sidebar/header/página/modales/toast).
- `reset_demo`: no activar splash; resetea estado y persiste defaults; no relanza `auto_analyze_on_start` en la misma sesión.

## Plan de implementación

1. Crear `src/brand.rs` con constantes de nombre/tagline/versión/id/rutas/entorno/licencia; renombrar `Cargo.toml` a `pulcro` versión `1.0.0` y actualizar `Cargo.lock`; crear `assets/logo.svg` y `LICENSE` (MIT); actualizar `main.rs` (título de ventana, `app_id`, doc) y `Page::Settings`/`Page::Speccy` labels/títulos/subtítulos en `model.rs`.
2. Crear `src/settings_engine.rs` con `SettingsValues`, `SettingsRoots::production`, parser/serializador/load/save/reset/should_show_splash y pruebas con directorios temporales; sustituir `SettingsState` en `src/model.rs` (5 booleanos reales, sin licencia ni toggles ficticios), defaults y conversiones.
3. Crear `src/logo.rs` (widget vectorial) y `src/pages/splash.rs`; registrar `pub mod splash;` en `pages/mod.rs`; conectar estado/timer del splash y carga de preferencias en `CcleanerApp::new`, `Render`, `finish_splash` y `startup_error` en `src/app.rs`.
4. Refactorizar `src/pages/settings.rs`: quitar tarjeta de licencia y `license_demo`; añadir tarjetas «Panel de salud» y «Limpieza, registro e inicio» con los 5 toggles reales y persistencia; actualizar Datos/Acerca de con logo, Pulcro, MIT y sin marcas ajenas; actualizar `SettingKey`/`toggle_setting`/`reset_demo` en `app.rs` con guardado/reversión/toast.
5. Actualizar `src/pages/dashboard.rs`: ocultar recomendaciones/actividad según ajustes, expandir acciones rápidas cuando no hay actividad, renombrar «Analizar equipo» → «Analizar limpieza», pie nuevo sin licencia; actualizar `render_sidebar` (logo, Pulcro, LIMPIEZA LIBRE, footer libre sin licencia) y `theme.rs` (acentos de marca teal).
6. Mover rutas de producción de `CCleanerPlus` a `Pulcro` en `registry_engine.rs`, `driver_engine.rs`, `software_engine.rs`, `storage_engine.rs` y actualizar sus pruebas de rutas; eliminar `license_demo`, textos «Professional Plus»/«CCleaner» visibles en UI y actualizar `docs/dashboard.png`/capturas solo si se regeneran (no dejar referencias en README; las capturas existentes pueden quedar pendientes de actualizar visualmente, pero el texto no menciona la marca antigua).
7. Actualizar README (título Pulcro, logo, licencia MIT, módulos, configuración persistente, splash, rutas `Pulcro`, alias de entorno, aviso legal libre) y `AGENTS.md`/`.opencode/agents/spec-verifier.md` (identidad libre, settings engine, splash/logo, rutas Pulcro, pruebas aisladas, conteo).
8. Escribir/actualizar pruebas (settings_engine, model, brand/settings splash, rutas de motores) y ejecutar `.\run.ps1 test --quiet`, `.\run.ps1 build`, `.\run.ps1 build --release`; smoke GUI con splash (sin `PULCRO_NO_SPLASH`) y con `PULCRO_NO_SPLASH=1 PULCRO_PAGE=settings`/`dashboard`, y smoke de persistencia (cambiar un ajuste, reiniciar y comprobar el valor en `%LOCALAPPDATA%\Pulcro\settings.ini`; restaurar defaults al terminar).

## Criterios de aceptación

- [x] Existe `src/brand.rs` con `APP_NAME = "Pulcro"`, versión `1.0.0`, id `pulcro`, tagline, env `PULCRO_PAGE`/alias `CCLEANER_MOCK_PAGE`, `PULCRO_NO_SPLASH` y etiqueta de licencia MIT; `Cargo.toml`/`Cargo.lock` usan el paquete `pulcro` 1.0.0; el título de ventana y `app_id` son Pulcro; no se añaden crates.
- [x] Toda la UI visible y los textos de la app (sidebar, header, Configuración, Acerca de, dashboard, splash, README, LICENSE) eliminan «CCleaner», «Professional Plus», «Edición», clave `CCPP-…`, «Licencia activa», «Gestionar licencia», `license_demo`, `auto_update`, `notifications`, `telemetry`, `advanced_clean` y cualquier referencia comercial; `LICENSE` MIT y fila «Licencia: MIT»/«Software libre y gratuito» visibles; el sidebar muestra logo + «Pulcro» + «LIMPIEZA LIBRE» y su pie ya no es una tarjeta de licencia.
- [x] `assets/logo.svg` y `src/logo.rs` definen el logo vectorial (cuadrado redondeado teal con hoja/pluma blanca y chispa) y se usa en el sidebar, el splash y «Acerca de»; `theme::ACCENT` y derivados usan la paleta de marca teal (`0x0F766E`/`0x0D5F59`/`0xCFFAF3`); no aparece la «C» roja ni la marca antigua.
- [x] Al abrir la app con `show_splash` activo y sin `PULCRO_NO_SPLASH`, se muestra primero el splash a tamaño completo (fondo oscuro, logo grande, Pulcro, tagline, indicador de carga animado sin porcentaje, pie de versión/licencia) durante ~1,2 s y luego la app normal; mientras dura el splash no se renderizan sidebar/header/modales/toast; con `PULCRO_NO_SPLASH=1/true` o `show_splash=false` el splash no aparece; `reset_demo` no lo relanza; la animación/transición usan timers GPUI sin bloquear la UI.
- [x] `src/settings_engine.rs` implementa `SettingsValues`/`SettingsRoots` (`%LOCALAPPDATA%\Pulcro\settings.ini`), `parse_settings` tolerante (comentarios/claves desconocidas/valores inválidos→defaults, sin pánico), `serialize_settings` determinista, `load_settings` (ausente→defaults, E/S→Err), `save_settings` con creación de directorios y temporal+rename sin dejar temporales, `reset_settings` y `should_show_splash`; las pruebas usan solo archivos temporales y nunca tocan `%LOCALAPPDATA%`.
- [x] `SettingsState` real contiene exactamente `registry_backup=true`, `auto_analyze_on_start=false`, `show_splash=true`, `dashboard_show_advice=true`, `dashboard_show_activity=true` por defecto, con conversiones `from_values`/`to_values`; `AppData::initial()` no hace I/O; `CcleanerApp::new` carga preferencias reales, falla a defaults con error honesto tras el splash; cada toggle aplica en memoria, guarda de inmediato y si falla revierte + toast de error; `registry_backup=false` sigue bloqueando la corrección del registro.
- [x] Configuración muestra solo las secciones reales: «Panel de salud» (2 toggles), «Limpieza, registro e inicio» (3 toggles: backup obligatorio, auto-análisis de solo lectura, splash), «Datos de la aplicación» (texto sin licencia, lista de reset incluye preferencias/panel, botón reset) y «Acerca de» (logo, Pulcro, versión 1.0.0, licencia MIT, datos/plataforma, nota independiente); todos los toggles tienen `id="setting-{key:?}"`, listeners y textos claros; no hay tarjeta ni botón de licencia.
- [x] Panel de salud respeta los ajustes: `dashboard_show_advice=false` oculta la lista de recomendaciones manteniendo anillo/puntuación/etiqueta/botones; `dashboard_show_activity=false` oculta la tarjeta de actividad y «Acciones rápidas» ocupa el ancho completo; «Analizar limpieza» navega a Limpieza y lanza el análisis real; el resto de datos (salud, almacenamiento, tiles, acciones, actividad) siguen siendo reales; el pie no menciona licencia; `Page::Speccy.nav_label()` es «Sistema» y el título «Información del sistema».
- [x] Con `auto_analyze_on_start=true`, tras completar el splash (o al instante si se omite) se lanza una sola vez `clean_analyze` real (solo lectura, sin borrar nada) y nunca se repite por navegar/reset en la misma sesión; con `false` no se lanza; `reset_demo` restaura estado + preferencias por defecto persistidas, no muestra splash y no deshace acciones reales.
- [x] Las rutas de producción de backups/informes y la nueva configuración usan `%LOCALAPPDATA%\Pulcro\...` (registry-backups, driver-reports, software-reports, storage-reports, settings.ini), sin tocar ni borrar `%LOCALAPPDATA%\CCleanerPlus`; pruebas de motores actualizadas; todas las pruebas automáticas (existentes + nuevas) usan directorios temporales y nunca leen/escriben la configuración real ni `%LOCALAPPDATA%\Pulcro`.
- [x] `README.md`, `AGENTS.md`, `.opencode/agents/spec-verifier.md` reflejan Pulcro, licencia MIT, logo/splash, configuración persistente, panel configurable, alias `PULCRO_PAGE`/`CCLEANER_MOCK_PAGE`, `PULCRO_NO_SPLASH`, rutas `Pulcro` y conteo de pruebas actualizado; histórico `specs/01..09` intacto.
- [x] `.\run.ps1 test --quiet`, `cargo build` y `cargo build --release` pasan sin errores ni warnings; smoke GUI con splash y con `PULCRO_NO_SPLASH=1` mantiene la app viva y navegable, y el smoke de persistencia verifica que un ajuste cambiado sobrevive a cerrar/reabrir (restaurando defaults al final).
- [x] No se añaden crates nuevos ni features innecesarias de `windows`; no se usa administrador/UAC, WMI, procesos externos, registro ni escrituras fuera de `%LOCALAPPDATA%\Pulcro` (settings/backups/informes ya existentes).

## Decisiones

- **Nombre propuesto: «Pulcro»**, con tagline «Limpieza, rendimiento y diagnóstico para Windows». Es corto, en español, descriptivo y libre de la marca anterior; todas las constantes viven en `src/brand.rs`, así que cambiarlo por otro nombre aprobado es editar un solo archivo (y README/LICENSE).
- **Licencia MIT** propuesta para el proyecto libre (`LICENSE` + About + splash/README); sin claves, ediciones ni activación. Si se prefiere otra licencia libre se cambia el texto de `LICENSE` y la etiqueta.
- **Paleta de marca verde azulada** (`#0F766E`) para acentos y logo, en lugar del rojo y la «C» asociados a la marca anterior; se mantiene la estructura visual existente.
- **Logo vectorial propio** (`assets/logo.svg` + widget GPUI `logo(size)`) reutilizado en sidebar/splash/About/README; sin depender de `image`/crates ni de icono nativo del `.exe` (fuera de alcance en GPUI 0.3 Windows).
- **Splash breve en la misma ventana** (~1,2 s) con logo/indicador animado real por frames; no es una ventana separada ni bloquea el hilo de GPUI; se desactiva con ajuste persistente o `PULCRO_NO_SPLASH=1`.
- **Configuración real y persistente**: solo 5 preferencias con efecto real y verificable; se eliminan los interruptores ficticios y la licencia; archivo INI local en `%LOCALAPPDATA%\Pulcro\settings.ini` con escritura atómica temporal+rename y reversión visible si falla.
- **Panel de salud configurable** desde Configuración (recomendaciones y actividad), con datos reales existentes y acciones honestas («Analizar limpieza» en lugar de «Analizar equipo»).
- **Auto-análisis de arranque opcional** (default desactivado): solo lectura, una vez tras el splash, sin borrar archivos.
- **Datos nuevos en `Pulcro`**; los antiguos `%LOCALAPPDATA%\CCleanerPlus` no se borran ni migran automáticamente.
- **Compatibilidad**: `PULCRO_PAGE` es el nombre nuevo; `CCLEANER_MOCK_PAGE` se mantiene como alias no visible; los módulos internos y specs históricas no se renombran masivamente.
- **No:** clave/licencia/edición de pago, telemetría, auto-updater, notificaciones SO, icono nativo `.exe`/instalador, migración destructiva de datos antiguos, nuevos crates.

## Riesgos

| Riesgo | Mitigación |
| --- | --- |
| El rename de paquete/binary (`pulcro`) rompe comandos o rutas antiguas. | Mantener alias `CCLEANER_MOCK_PAGE`, actualizar `run.ps1`/README/AGENTS, `cargo build` verifica el binario; las rutas de datos antiguas no se tocan. |
| Un ajuste se muestra cambiado pero no se guardó. | `toggle_setting` revierte en memoria si `save_settings` falla y muestra toast; pruebas de error de E/S; archivo temporal+rename. |
| Configuración corrupta o de otra versión. | Parser tolerante por clave con defaults, ignora desconocidas/inválidas, nunca pánico; error de E/S visible tras el splash con defaults. |
| Splash bloquea la UI o impide usar la app. | Timers GPUI no bloqueantes (~1,2 s), `PULCRO_NO_SPLASH=1` y ajuste persistente; reset no lo relanza; `startup_error` se muestra después. |
| El splash tapa errores de arranque o workers. | La carga de settings resuelve antes; el refresco inicial se mantiene y `finish_splash` muestra error y lanza auto-análisis una sola vez. |
| Auto-análisis al abrir parece lento o borra archivos. | Default desactivado, solo ejecuta `clean_analyze` (solo lectura) tras el splash; descripción clara en Configuración; nunca se repite por navegación/reset. |
| Logo canvas no coincide con el SVG o se ve mal en tamaños pequeños. | Definir misma geometría en `assets/logo.svg` y `logo(size)`, probar en sidebar 38 px, About 48 px y splash 112 px; fallback con divs si canvas no es viable. |
| Tema teal reduce contraste en botones/alertas. | Actualizar `ACCENT_HOVER`/`ACCENT_SOFT` y revisar contraste blanco sobre teal; no cambiar colores semánticos GREEN/AMBER/RED/BLUE. |
| Referencias a «CCleaner/Professional Plus/licencia» quedan en UI o docs. | Búsqueda global en `src/`, `README.md`, `AGENTS.md`, `.opencode`; dejar solo specs históricas y claves internas de test/alias de entorno; pruebas de constantes y revisión manual. |
| Datos antiguos del usuario parecen desaparecer. | Nuevas rutas `Pulcro` y antiguas `CCleanerPlus` intactas; README explica que los informes/backups antiguos permanecen en su carpeta anterior. |
| Pruebas de settings tocan la configuración real del host. | `SettingsRoots` inyectable en pruebas con temporales; nunca `SettingsRoots::production`/`%LOCALAPPDATA%` en tests; limpieza en `Drop`. |
| Cambios de nombres visibles rompen pruebas o selects de páginas. | Actualizar tests de labels/títulos/ajustes; mantener valores de `PULCRO_PAGE`/alias y variantes `Page`; ejecutar suite completa y smoke GUI. |

## Qué **no** entra en esta spec

- Licencia comercial, claves, activación, ediciones de pago, cuentas, nube, sincronización, telemetría, auto-actualizador ni notificaciones del sistema operativo.
- Icono nativo del `.exe`, instalador MSI/MSIX, firma de código, recursos RC o `rc.exe`; solo logo en UI/splash/assets/README.
- Migración automática/borrado de `%LOCALAPPDATA%\CCleanerPlus` o de datos históricos de otras versiones.
- Rediseño integral de todo el tema visual, animaciones complejas o sonidos del splash.
- Renombrar archivos internos históricos (`speccy_engine.rs`, claves de test `CCleanerMockTests`, variantes internas de `Page`) o reescribir specs anteriores.
- Cambios en fórmulas de salud/avisos o nuevas métricas; actualizaciones automáticas de módulos.
