# SPEC 04 — Rendimiento real (inicio, segundo plano y energía)

> **Estado:** Aprobado
> **Depende de:** SPEC 03
> **Fecha:** 2026-12-24
> **Objetivo:** Sustituir los datos simulados de Rendimiento por estado y toggles reales de nivel usuario para programas de inicio, apps UWP en segundo plano y planes de energía de Windows.

## Por qué existe esta spec

La página Rendimiento usa listas ficticias (`mock_startup`, `mock_background`), un tiempo de arranque inventado (`boot_seconds`) y tarjetas de energía estáticas; los toggles solo cambian `bool` en memoria y «Aplicar recomendaciones» no toca Windows.

Esta spec convierte las tres pestañas en funcionalidad real **solo a nivel usuario** (HKCU, sin UAC), usando cambios reversibles: activar/desactivar inicio mediante `StartupApproved`, alternar permisos de segundo plano de apps UWP y seleccionar planes de energía reales. Se eliminan las métricas y recomendaciones inventadas. El resto de páginas sigue como está definido en `AGENTS.md`.

## Alcance

**Incluido:**

- Nuevo motor `src/perf_engine.rs` separado de GPUI con:
  - `PerfRoots` inyectables: raíz de software HKCU (`Software` en producción; subclave de prueba en tests), carpeta Startup del usuario y carpeta Startup común.
  - Escaneo/toggle de programas de inicio y de apps en segundo plano; escaneo/cambio de plan de energía mediante un trait `PowerOps` (`Win32PowerOps` y `FakePowerOps`).
- **Programas de inicio reales:**
  - `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (escribible).
  - `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup` (escribible).
  - `HKLM\Software\Microsoft\Windows\CurrentVersion\Run` y `%ProgramData%\Microsoft\Windows\Start Menu\Programs\Startup` (solo lectura, etiquetados «Requiere administrador», toggle deshabilitado).
  - Estado real mediante `StartupApproved` (`HKCU\...\Explorer\StartupApproved\Run` y `\StartupFolder`): binario de 12 bytes; sin valor = activado; primer byte `02` o `06` = activado; `03` u otro impar = desactivado. Al activar se escribe `[0x02, 0..]`; al desactivar `[0x03, 0..]`; nunca se borra el valor `Run` ni el archivo de la carpeta Startup.
  - Nombre = nombre del valor `Run` o nombre de archivo del acceso directo; comando = cadena real (para Startup folder, ruta del archivo); aviso si el ejecutable/ruta no existe.
- **Segundo plano real (apps UWP):**
  - Enumerar subclaves de paquete (`PackageFamilyName`, contienen `_`) bajo `HKCU\Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications`.
  - Estado bloqueado si `Disabled == 1` o `DisabledByUser == 1`; permitido si ambos son 0/ausentes.
  - Toggle por app escribe/actualiza DWORDs `Disabled` y `DisabledByUser` a `1` (bloquear) o `0` (permitir) en la subclave del paquete.
  - Interruptor global `GlobalUserDisabled` en la raíz `BackgroundAccessApplications` (`1` = desactivado global, `0` = permitido).
  - Nombre amigable del paquete si se puede resolver por metadatos de paquete; si no, se muestra el `PackageFamilyName`. Aviso explícito de que afecta a apps UWP/Store y no a apps de escritorio tradicionales.
- **Plan de energía real:**
  - Enumerar dinámicamente los planes instalados con `PowerEnumerate` + `PowerReadFriendlyName`, obtener el activo con `PowerGetActiveScheme` y cambiarlo con `PowerSetActiveScheme`.
  - Mostrar las tarjetas reales disponibles (puede haber una sola, p. ej. Equilibrado en Modern Standby); no forzar 3 modos fijos.
  - Consultar capacidades reales (`GetPwrCapabilities`/`SYSTEM_POWER_CAPABILITIES`) para mostrar si el equipo usa Modern Standby en lugar del texto fijo.
  - Si el cambio de plan falla por permisos/API, mostrar toast y mantener el estado real anterior.
- **Quitar lo ficticio:** eliminar `mock_startup`, `mock_background`, `boot_seconds`, impacto/recomendaciones inventadas y «Aplicar recomendaciones»; los toggles reales son manuales. Actualizar tarjeta resumen, tile del dashboard, salud y avisos para usar conteos reales de inicio (no tiempos inventados).
- **Carga y refresco reales:** al abrir la página Rendimiento y con un botón «Actualizar» se carga el estado real del sistema en segundo plano (estado de carga/error visible). Los toggles aplican el cambio real y actualizan la fila solo si la escritura tiene éxito.
- **Tests aislados:** registro en subclave única `HKCU\Software\CCleanerMockTests\<id>` con limpieza en `Drop`, carpetas Startup temporales y `FakePowerOps`; nunca se usan claves Run/Background reales ni se cambia el plan activo del host en pruebas.
- Actualizar `AGENTS.md`, `README.md`, textos de Configuración/cabecera y dashboard; añadir solo la feature `Win32_System_Power` (y auxiliares si hicieran falta) al crate `windows` existente, sin crates nuevos.

**Fuera de alcance (para futuras specs):**

- Escribir en `HKLM` o en la carpeta Startup común; cualquier operación con administrador/UAC.
- `RunOnce`, `Run32`/`WOW6432Node`, claves `Policies\Explorer\Run`, tareas programadas, servicios, drivers o apps de inicio retrasado.
- Matar o suspender procesos de aplicaciones en segundo plano de escritorio; esta página solo gestiona permisos UWP.
- Tiempo real de arranque/impacto por app (ETW/Event Log), recomendaciones automáticas o «optimización» masiva.
- Crear/borrar planes de energía, modificar ajustes internos de un plan u overlays de modo de energía de Windows 11; solo se cambia el plan activo existente.
- Backup `.reg` o restauración integrada para toggles reversibles; «Restablecer datos de demostración» no revierte cambios reales.
- Otras páginas reales; persistencia, programación o filtros personalizados.

## Modelo de datos

Se reemplazan los tipos mock de Rendimiento en `src/model.rs`.

```rust
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StartupScope {
    User,
    Machine, // solo lectura en fase 1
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

#[derive(Clone)]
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
```

Reglas del motor:

```rust
pub struct PerfRoots {
    /// "Software" en producción; en tests "Software\\CCleanerMockTests\\<id>".
    pub software: String,
    pub user_startup_folder: PathBuf,
    pub common_startup_folder: PathBuf,
}

pub trait PowerOps: Send + Sync {
    fn list_schemes(&self) -> Result<Vec<PowerScheme>, String>;
    fn set_active_scheme(&self, guid: &str) -> Result<(), String>;
    fn modern_standby(&self) -> Result<bool, String>;
}
```

- `PerfRoots` construye en producción las rutas reales bajo HKCU (`Software\Microsoft\Windows\CurrentVersion\Run`, `Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run`, `...\StartupFolder`, `Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications`) y las carpetas `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Startup` / `%ProgramData%\Microsoft\Windows\Start Menu\Programs\Startup`.
- En tests se inyecta una subclave única de `HKCU\Software\CCleanerMockTests\<pid>_<nanos>` y dos carpetas temporales; las rutas anidadas imitan la estructura real dentro de esa raíz de prueba.
- `StartupItem.id` combina ámbito/fuente/nombre (estable entre recargas); `BackgroundApp.package_family` es el nombre de la subclave real.
- Reglas de estado:
  - Inicial: `loaded = false`, `loading = false`, listas vacías, `task_seq = 0`.
  - `perf_load` (al entrar en la página o «Actualizar»): `loading = true`, incrementa `task_seq`; worker en segundo plano lee inicio + segundo plano + energía; al terminar aplica todo y `loaded = true`, `loading = false`; los mensajes/resultados de un `task_seq` antiguo o de un `epoch` anterior se ignoran.
  - Lectura en solo lectura para HKLM/Startup común; si falla una fuente concreta se registra en `last_error` sin abortar las demás.
  - Toggle de inicio de usuario: escribe el binario `StartupApproved` (`02`/`03`) y actualiza `enabled` solo si la escritura fue correcta; en fallo conserva estado real previo y devuelve error a la UI (toast).
  - Toggle de `StartupItem` no editable (Machine): no escribe nada y devuelve aviso de requiere administrador.
  - Toggle de app UWP: escribe `Disabled` y `DisabledByUser` (`1`/`0`) y actualiza `allowed`; toggle global escribe `GlobalUserDisabled` (`1`/`0`). Error de escritura se reporta sin mentir en el estado.
  - Cambio de plan: llama a `PowerOps::set_active_scheme(guid)`; si tiene éxito marca el nuevo activo y desmarca el anterior; si falla mantiene el activo real y muestra error.
  - `reset_demo` cancela el token/epoch del worker de Rendimiento y limpia el estado en memoria/`loaded=false`; **no** revierte cambios reales ya escritos. Al volver a entrar/«Actualizar» se lee el estado real de Windows.
  - No existe ya estado/acción de «Aplicar recomendaciones»; los únicos cambios son toggles explícitos del usuario.

## Plan de implementación

1. Añadir la feature `Win32_System_Power` al crate `windows` en `Cargo.toml`; actualizar `AGENTS.md`/`README.md`/textos de Configuración y cabecera para declarar Rendimiento real de nivel usuario y actualizar el conteo de pruebas. Verificar `.\run.ps1 build` y `.\run.ps1 test`.
2. Crear `src/perf_engine.rs` con tipos auxiliares (`StartupItem`, `BackgroundApp`, `PowerScheme`, `PerfRoots`, `PowerOps`), helpers Win32 de registro/folders/power y parseo del binario `StartupApproved` (02/06 activo, 03/par desactivado, ausente activo). Pruebas unitarias de parseo/construcción de rutas y `FakePowerOps`.
3. Implementar escaneo real de inicio: enumerar `HKCU Run`, `HKLM Run`, carpeta Startup usuario y común; leer `StartupApproved` de cada ámbito; construir `StartupItem` reales con `scope`, `source`, `editable`, comando y aviso si falta ruta; pruebas en raíz inyectada y carpetas temporales (incluye valores existentes, estados sin/02/06/03, entradas HKLM/Startup común editables=false).
4. Implementar toggles reales de inicio: escribir `StartupApproved\Run` o `StartupApproved\StartupFolder` (nombre de valor = nombre Run o nombre de archivo) con 12 bytes `02`/`03`; rechazar entradas no editables; conservar Run/shortcut intactos; pruebas de activar/desactivar, ausencia de valor, fallo de ruta/permisos y rechazo HKLM.
5. Implementar escaneo/toggles reales de segundo plano: listar subclaves de paquete con `_`, leer `Disabled`/`DisabledByUser` y `GlobalUserDisabled`, resolver nombre amigable con fallback al `PackageFamilyName`, escribir ambos DWORDs por app y el global; pruebas en raíz inyectada con paquetes, estados permitido/bloqueado, valores no-paquete ignorados y errores de escritura.
6. Implementar `Win32PowerOps` real: enumerar planes con `PowerEnumerate`/`PowerReadFriendlyName`, activo con `PowerGetActiveScheme`, cambio con `PowerSetActiveScheme` y Modern Standby con `GetPwrCapabilities`; pruebas con `FakePowerOps` (listado, activo, set correcto, error de set no cambia el activo). No se llama a `Win32PowerOps` en tests automáticos.
7. Sustituir en `src/model.rs` los tipos mock de Rendimiento (`Impact`, `PowerMode`, `mock_startup`, `mock_background`, `boot_seconds`, `recommended_*`, `perf.optimizing`) por los tipos reales; actualizar `AppData::initial`, `health_score` (sin penalización ficticia de recomendaciones de inicio), `pending_advice`, `reset_demo` y pruebas de modelo; ajustar rango de salud inicial y dashboard (tile real de programas de inicio activos en vez de «Arranque estimado»).
8. Conectar `src/app.rs`: `perf_load`/`perf_refresh` con worker en segundo plano (`mpsc` + polling GPUI, `perf_task_seq`, `perf_cancel_token`, `epoch`), llamada al entrar en `Page::Performance` y botón Actualizar; `perf_toggle_startup`, `perf_toggle_background`, `perf_set_global_background`, `perf_set_power` aplican cambios reales vía `perf_engine`, actualizan estado solo con éxito y muestran toast/error; eliminar `perf_optimize` simulado; `reset_demo` cancela el token y limpia estado.
9. Actualizar `src/pages/performance.rs` y textos asociados: estados loading/empty/error, filas Startup reales con comando/ámbito/fuente/etiqueta solo lectura, pestaña Segundo plano con apps reales + interruptor global + aviso apps de escritorio, pestaña Energía con tarjetas dinámicas reales + estado Modern Standby real, sin tiempos/impacto/recomendaciones ficticias; actualizar Settings/README/AGENTS/header. Ejecutar `.\run.ps1 test --quiet`, `.\run.ps1 build`, `.\run.ps1 build --release` y comprobación manual de apertura/lectura sin modificar ajustes reales sin supervisión.

## Criterios de aceptación

- [x] `AGENTS.md` y `README.md` reflejan que Rendimiento es real a nivel usuario (inicio/segundo plano/energía) y el resto de páginas sigue mock; textos de UI actualizados.
- [x] Al abrir Rendimiento se carga estado real en segundo plano con indicador de carga; no aparecen las listas mock de 8 startups / 6 apps ni el texto de Modern Standby fijo.
- [x] El escaneo de inicio lista entradas reales de HKCU Run, HKLM Run, Startup usuario y Startup común, con nombre, comando, ámbito, fuente y `editable` correcto (solo usuario editables); soporta carpetas ausentes sin fallar.
- [x] El estado de inicio interpreta correctamente ausencia de valor StartupApproved, primer byte 02, 06, 03 y otros impares; pruebas cubren ausente/02/06/03.
- [x] Activar/desactivar una entrada de usuario escribe el binario StartupApproved de 12 bytes correcto (`02`/`03`), actualiza solo esa fila y conserva intactos el valor Run o el archivo de Startup; volver a alternar revierte el estado.
- [x] Intentar togglear una entrada de ámbito Machine/Startup común no escribe nada y devuelve aviso de requiere administrador; las pruebas no escriben en HKLM ni en la carpeta Startup común real.
- [x] Segundo plano enumera subclaves de paquete reales, interpreta `Disabled`/`DisabledByUser` y escribe ambos DWORDs al alternar; el toggle global escribe `GlobalUserDisabled`; valores/subclaves que no son paquetes se ignoran.
- [x] El nombre mostrado de cada app es amigable si se resuelve y `PackageFamilyName` como fallback; la UI indica que solo afecta a apps UWP/Store.
- [x] Energía enumera dinámicamente los planes reales con nombre/activo, marca el activo y cambia con `PowerSetActiveScheme` mediante `PowerOps`; un error de cambio mantiene el activo anterior y muestra error.
- [x] `FakePowerOps` permite probar listado/cambio/error sin cambiar el plan real del host; `Win32PowerOps` no se invoca en tests automáticos y Modern Standby usa capacidades reales.
- [x] Se eliminaron `boot_seconds`, impacto, recomendaciones y «Aplicar recomendaciones» ficticios; el dashboard muestra el conteo real de programas de inicio activos y salud/avisos no usan cifras inventadas.
- [x] Errores de carga/escritura se muestran en UI/toast sin mentir en el estado de las filas; una escritura fallida conserva el estado anterior.
- [x] Un worker de carga viejo (tras refrescar, cancelar o cambiar `epoch`) no pisa el estado actual (`task_seq`/`epoch`).
- [x] «Restablecer datos de demostración» deja Rendimiento sin cargar y cancela el worker, pero no revierte toggles/energía reales; al volver a abrir se lee el estado real actual.
- [x] Todas las pruebas de Rendimiento usan raíz inyectada `HKCU\Software\CCleanerMockTests\<id>`, carpetas Startup temporales y `FakePowerOps`; no tocan claves Run/Background reales ni el plan activo del host, y limpian sus claves/carpetas.
- [x] `.\run.ps1 test --quiet` pasa con las pruebas nuevas/actualizadas y `.\run.ps1 build`/`.\run.ps1 build --release` compilan sin errores.
- [x] No se escribe en HKLM, no se usa administrador/UAC, no se añaden crates nuevos y no se modifican servicios, drivers ni tareas programadas.

## Decisiones

- **Sí:** las 3 pestañas reales en una SPEC 04. La página queda coherente y todas las operaciones son reversibles y de nivel usuario.
- **Sí:** escritura solo en HKCU y carpeta Startup del usuario; HKLM y Startup común se muestran en solo lectura con aviso. Mantiene el patrón de fases sin UAC de Limpieza y Registro.
- **Sí:** Startup se gestiona con `StartupApproved` sin borrar el valor Run ni el acceso directo. Es el mecanismo nativo de Task Manager, reversible y seguro.
- **Sí:** segundo plano se gestiona con los DWORDs `Disabled`/`DisabledByUser` y `GlobalUserDisabled` de `BackgroundAccessApplications`. Es la vía real de Windows Settings; se avisa que no afecta a apps de escritorio.
- **Sí:** planes de energía dinámicos mediante `PowerOps` y no tres tarjetas fijas. En Modern Standby puede haber menos planes; es más honesto mostrar los reales.
- **Sí:** eliminar tiempo de arranque, impacto y recomendaciones ficticias en vez de mantener métricas heurísticas. Sin una medición real (ETW/Event Log) no se debe inventar una cifra.
- **Sí:** toggles reales manuales; sin «optimización automática» ni backup `.reg`. Son cambios reversibles que no borran datos.
- **Sí:** `FakePowerOps` para tests y no tocar el plan activo del host en pruebas; `Win32PowerOps` solo en la app.
- **Sí:** `reset_demo` reinicia UI/estado en memoria y no revierte cambios reales; al recargar se muestra el estado real de Windows.
- **No:** escribir HKLM, matar procesos de escritorio, crear planes de energía, tareas programadas o medir tiempo de arranque en esta fase.

## Riesgos

| Riesgo | Mitigación |
| --- | --- |
| Escribir mal el binario StartupApproved y dejar una entrada en estado incorrecto. | Helper único de codificación/lectura con pruebas de 12 bytes y valores 02/03/06; nunca se borra el Run/shortcut; alternar revierte. |
| Tests contaminan claves Run/Background o el plan de energía del host. | `PerfRoots` inyectable bajo `HKCU\Software\CCleanerMockTests\<id>` + carpetas temporales + `FakePowerOps`; limpieza en Drop; prohibido usar `Win32PowerOps` en tests. |
| Una app UWP muestra nombre técnico o falla resolución de metadatos. | Fallback explícito al `PackageFamilyName`; nunca usar el nombre como identificador de escritura (la subclave manda). |
| `PowerSetActiveScheme` rechazado o solo hay un plan. | Manejar error con toast y estado anterior; UI renderiza dinámicamente 0/1/N planes reales. |
| Escaneo lento o bloqueo de GPUI al leer registro/energía. | Lectura en worker de fondo con `mpsc` y polling ligero, `task_seq`/`epoch` para descartar resultados viejos. |
| Cambios reales confundidos con «Restablecer». | Textos claros en UI/Configuración: reset no revierte toggles ni plan de energía; recargar muestra estado real. |
| Entradas HKLM parecen editables pero no lo son. | `editable=false` calculado en motor y UI con etiqueta «Requiere administrador» y toggle deshabilitado; handler rechaza y muestra aviso. |
| Toggle falla por permisos/registro y la UI miente mostrando el estado nuevo. | Aplicar el cambio real primero y actualizar la fila solo tras éxito; si falla, conservar estado previo y mostrar error. |

## Qué **no** entra en esta spec

- Escritura en HKLM/HKCR, UAC/administrador o Startup común editable.
- `RunOnce`, `Run32`/WOW6432Node, políticas de inicio, tareas programadas, servicios/drivers o startup delay.
- Matar/suspender apps de escritorio en segundo plano; solo permisos UWP de `BackgroundAccessApplications`.
- Medición real de tiempo de arranque/impacto (ETW/Event Log), recomendaciones automáticas o optimización masiva.
- Crear/borrar planes de energía o cambiar ajustes internos/overlays de energía.
- Backup/undo integrado de toggles (son reversibles) o que «Restablecer» revierta cambios reales.
- Otras páginas reales, persistencia, filtros o programación.
