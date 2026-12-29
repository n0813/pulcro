# SPEC 03 — Limpiador de registro real (HKCU y copia de seguridad)

> **Estado:** Aprobado
> **Depende de:** SPEC 02
> **Fecha:** 2026-12-24
> **Objetivo:** Sustituir el limpiador de registro simulado por un motor real de solo usuario (HKCU) que detecta referencias obsoletas, exporta una copia `.reg` obligatoria y elimina únicamente los valores o claves seleccionados.

## Por qué existe esta spec

El apartado Registro usa hoy 79 incidencias ficticias generadas en `mock_registry_issues()` y corrige eliminando elementos de un `Vec` en memoria. Esta spec convierte **solo** esa página en funcionalidad real a nivel de usuario (HKCU, sin administrador), con reglas conservadoras, copia de seguridad real previa y corrección real de valores/claves dentro de una whitelist.

Modifica el invariante actual de `AGENTS.md`: pasan a ser reales **Limpieza personalizada** y **Limpiador de registro (solo HKCU, con backup obligatorio)**. El resto de módulos sigue mock y nunca se tocan claves HKLM, servicios, drivers ni configuración del sistema.

## Alcance

**Incluido:**

- Nuevo motor real `src/registry_engine.rs` para HKCU (`HKEY_CURRENT_USER`) con catálogo de 4 reglas reales y conservadoras.
- Escaneo real en **solo lectura** con APIs Win32 (`RegOpenKeyExW`, `RegEnumKeyExW`, `RegEnumValueW`, `RegQueryValueExW`).
- Corrección real de valores (`RegDeleteValueW`) y claves (`RegDeleteTreeW`/`RegDeleteKeyW`) solo sobre los objetivos seleccionados y validados.
- Copia de seguridad `.reg` obligatoria antes de cualquier corrección, mediante exportación real a `%LOCALAPPDATA%\CCleanerMock\registry-backups\` y comprobación de que el archivo se creó correctamente. Si el backup falla, se aborta toda corrección sin borrar nada.
- Progreso real, cancelación cooperativa y `task_seq` para ignorar workers antiguos, igual que en Limpieza personalizada.
- Estados reales de UI: sin analizar, analizando, sin incidencias, listo, corrigiendo, corregido/parcial, error de backup, errores por elemento.
- Lista real de incidencias con categoría, ruta de clave/valor, motivo, aviso y estado (pendiente, corregido, error).
- Modal de confirmación con resumen real, aviso de modificación real del registro, ruta de backup y bloqueo si el ajuste «Copia de seguridad del registro» está desactivado.
- Integrar el ajuste existente `registry_backup` (Configuración) como requisito real: si está desactivado no se puede corregir.
- Actualizar salud del dashboard, `pending_advice`, insignia de la barra lateral y «Restablecer datos de demostración» para usar incidencias reales del último escaneo (0 antes de escanear) y no restaurar claves borradas.
- Actualizar `AGENTS.md`, `README.md`, textos de Configuración/cabecera y pruebas.
- Añadir solo la feature `Win32_System_Registry` (y las auxiliares que requiera) al crate `windows` ya existente; sin crates nuevos.

**Catálogo real inicial (fase 1, solo HKCU):**

| ID | Categoría | Clave/objetivo real | Detección conservadora | Acción | Marcado por defecto |
| --- | --- | --- | --- | --- | --- |
| `startup-obsolete` | Entradas de inicio obsoletas | `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` y `RunOnce` | Valores `REG_SZ`/`REG_EXPAND_SZ` cuyo ejecutable directo (expandido y sin argumentos) es una ruta absoluta que no existe. Se omiten comandos indirectos (`rundll32`, `cmd`, `powershell`, etc.) y valores no interpretables | Borrar valor | Sí |
| `app-paths-invalid` | Rutas de aplicaciones inválidas | `HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths\*` | Subclave cuyo valor predeterminado es una ruta absoluta a ejecutable inexistente; si falta el valor o está vacío se omite | Borrar subclave | Sí |
| `muicache-obsolete` | Caché de MUI obsoleta | `HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache` | Valores cuyo nombre termina en `.FriendlyAppName` o `.ApplicationCompany`, prefijo de ruta absoluta expandida inexistente; nombres no-ruta se omiten | Borrar valor | Sí |
| `uninstall-missing` | Aplicaciones faltantes | `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\*` | Solo si `InstallLocation` no está vacío y no existe **y** `UninstallString` falta o su ejecutable directo tampoco existe; se omiten `WindowsInstaller=1`, `SystemComponent=1`, `ParentKeyName` y `MsiExec` | Borrar subclave | No (aviso) |

**Fuera de alcance (para futuras specs):**

- Cualquier escritura o borrado en `HKLM`, `HKCR` combinado, servicios, drivers, políticas o claves protegidas; todo lo que requiera administrador/UAC.
- Escaneo de vistas WOW6432Node/32 bits (fase 1 usa la vista nativa por defecto); se puede añadir en otra spec.
- Reglas de alto riesgo: COM/ActiveX, DLL compartidas, extensiones de archivo, iconos/ayuda, barras de herramientas/plugins, MSI/instaladores y optimización genérica del registro.
- Limpiar el historial o privacidad del registro (MRU, RecentDocs, etc.); esta página solo detecta referencias obsoletas/inválidas.
- Restauración integrada en la aplicación del backup; el `.reg` se podrá importar manualmente (doble clic o `reg import`).
- Otras páginas reales; persistencia, programación, reglas configurables o búsqueda/filtros.
- Exportar claves no afectadas o hacer copias del registro completo del sistema.

## Modelo de datos

Se reemplaza el catálogo mock de `src/model.rs` y se añaden tipos reales.

```rust
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RegistryPhase {
    Idle,
    Scanning,
    Ready,
    Fixing,
    Done,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RegistryTarget {
    Key,
    Value { name: String },
}

#[derive(Clone, Default)]
pub struct RegistryOutcome {
    pub fixed: bool,
    pub error: Option<String>,
}

#[derive(Clone)]
pub struct RegistryIssue {
    /// Identificador estable derivado de ruta + valor.
    pub id: String,
    pub category: &'static str,
    /// Ruta relativa a HKEY_CURRENT_USER, p. ej. "Software\\Microsoft\\...\\Run".
    pub key_path: String,
    pub target: RegistryTarget,
    pub problem: String,
    pub warning: Option<&'static str>,
    pub checked: bool,
    pub outcome: Option<RegistryOutcome>,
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
```

Reglas del motor:

```rust
pub struct RegistryRule {
    pub id: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    pub default_checked: bool,
    pub warning: Option<&'static str>,
}

pub struct RegistryRoots {
    /// "Software" en producción; en pruebas "Software\\CCleanerMockTests\\<id>".
    pub software: String,
    /// Directorio de backups; en producción %LOCALAPPDATA%\CCleanerMock\registry-backups.
    pub backup_dir: PathBuf,
}
```

- En producción `RegistryRoots` usa `software = "Software"` y el directorio de backups en `%LOCALAPPDATA%`. En pruebas se inyecta una subclave única bajo `HKCU\Software\CCleanerMockTests\<pid>_<nanos>` y un directorio temporal de backups; nunca se usan las rutas reales de reglas.
- `RegistryIssue::id` se forma con `HKCU\{key_path}` más el nombre del valor si aplica; no se usan índices de posición para identificar incidencias entre workers.
- Reglas de estado:
  - Inicial: `issues` vacío, fase `Idle`, `total_found = 0`.
  - `Scanning`: ejecuta solo lectura sobre las 4 reglas; cancelar descarta resultados, limpia `issues`, `backup_path` y vuelve a `Idle`.
  - `Ready`: escaneo completado (aunque `total_found == 0`); todas las incidencias con `checked = default_checked` (Uninstall desmarcadas). `outcome = None`.
  - `Fixing`: requiere `Ready`/`Done`, al menos una incidencia pendiente marcada y `settings.registry_backup == true`; primero crea el backup y solo si tiene éxito empieza a borrar.
  - `Done`: conserva las incidencias con `outcome = Some(...)` (`fixed = true` en verde o `error = Some(...)` en rojo). Las corregidas quedan con `checked = false`; las fallidas conservan el error. `last_fixed` cuenta las corregidas de la última pasada y `last_error` guarda el error global si el backup falló o la tarea se interrumpió.
  - Cambiar checkboxes en `Ready`/`Done` solo está permitido en incidencias no corregidas; no reinicia el escaneo por sí solo. Volver a analizar vuelve a escanear desde cero y limpia resultados.
  - `task_seq` identifica al worker de escaneo/corrección; mensajes de workers antiguos se ignoran. Cancelar `Scanning` → `Idle`; cancelar `Fixing` detiene entre objetivos, conserva correcciones reales ya aplicadas y pasa a `Done` parcial, nunca a `Ready`.
  - `backup_path` guarda la ruta del último `.reg` creado con éxito y se muestra en modal, estado y toast. El `.reg` es un volcado estándar de las claves afectadas (agrupadas y sin duplicar claves padre); si una clave ya no existe al exportar, se aborta la corrección.

## Plan de implementación

1. Añadir la feature `Win32_System_Registry` (y las auxiliares necesarias) al crate `windows` en `Cargo.toml`; actualizar `AGENTS.md` y `README.md` para declarar Registro real HKCU con backup obligatorio y actualizar textos de Configuración/cabecera. Verificar con `.\run.ps1 build` y `.\run.ps1 test`.
2. Crear `src/registry_engine.rs` con `RegistryRule`, catálogo de las 4 reglas, `RegistryRoots` (producción y prueba inyectada), helpers Win32 de apertura/enumeración/lectura y normalización de rutas de valores/claves. Añadir pruebas unitarias de construcción de rutas y parseo de ejecutables.
3. Implementar el escaneo real de solo lectura para las 4 reglas: `startup-obsolete`, `app-paths-invalid`, `muicache-obsolete` y `uninstall-missing`, con expansión de variables de entorno, omisión de comandos indirectos y condiciones conservadoras de Uninstall. Pruebas con subclave HKCU de prueba aislada: detecta solo objetivos inexistentes, ignora existentes/no-ruta/MSI/SystemComponent y no modifica el registro.
4. Implementar la creación real del backup `.reg`: crear `backup_dir`, agrupar claves padre afectadas, exportar cada clave con `%SystemRoot%\System32\reg.exe export "HKCU\<clave>" "<archivo>" /y`, comprobar código de salida y archivo no vacío; si falla cualquier export, devolver error y no continuar. Pruebas en raíz inyectada: archivo creado, cabecera `Windows Registry Editor Version 5.00`, restaurable con `reg import` sobre la subclave de prueba, y aborto cuando el directorio de backup no es escribible.
5. Implementar la corrección real en el motor: borrar valores con `RegDeleteValueW` y claves con `RegDeleteTreeW` + `RegDeleteKeyW`, comprobar cada resultado, continuar con el resto si uno falla, respetar cancelación entre objetivos y devolver por incidencia `fixed`/`error` más `backup_path` y contadores reales. Pruebas sobre subclave HKCU aislada: borra solo lo seleccionado, conserva valores/claves no seleccionados y otros valores de la misma clave, registra errores si el objetivo desaparece y conserva lo corregido al cancelar.
6. Sustituir en `src/model.rs` `mock_registry_issues()` por el estado real (`RegistryIssue`/`RegistryOutcome`/`RegistryState`), inicializando `issues` vacío; actualizar `registry_remaining`, `health_score`, `pending_advice`, `reset_demo` y pruebas de modelo. Ajustar el rango esperado de salud inicial (sin problemas de registro inventados) y verificar que la salud/avisos cambian solo con incidencias reales escaneadas.
7. Conectar `src/app.rs`: workers en segundo plano con hilo + canal `mpsc` + polling GPUI, `registry_task_seq`, token de cancelación y `epoch`; handlers `registry_scan`, `registry_cancel`, `registry_toggle*`, `registry_request_fix`, `registry_cancel_fix`, `registry_confirm_fix`; comprobar `settings.registry_backup` antes de corregir y bloquear si está desactivado; actualizar modal con resumen real, aviso irreversible y ruta de backup, además de actividad/toast/estado parcial.
8. Actualizar `src/pages/registry.rs` y textos relacionados: mostrar las 4 categorías reales en `Idle`, progreso real con botón «Cancelar», lista real con ruta/valor/motivo/aviso/etiquetas «Corregido»/«Error», ruta del backup, estados vacío/sin incidencias/parcial/error de backup y botones deshabilitados correctamente; actualizar Configuración/README/AGENTS.
9. Actualizar y ampliar pruebas de aceptación; ejecutar `.\run.ps1 test --quiet` y `.\run.ps1 build`; hacer comprobación manual de solo lectura en la UI (abrir Registro, analizar y revisar incidencias/cancelar modal sin corregir claves reales sin supervisión).

## Criterios de aceptación

- [x] `AGENTS.md` y `README.md` reflejan que Registro es real solo en HKCU con backup obligatorio; el resto de páginas sigue mock.
- [x] Al abrir la página se muestran las 4 categorías reales sin las 79 incidencias mock; el estado inicial está sin analizar y la lista está vacía.
- [x] «Analizar registro» ejecuta un escaneo real de solo lectura, informa progreso real y no modifica el registro.
- [x] En pruebas con raíz inyectada, `startup-obsolete` detecta solo valores `Run`/`RunOnce` con ejecutable directo absoluto inexistente y omite comandos indirectos y destinos existentes.
- [x] `app-paths-invalid` detecta solo subclaves `App Paths` cuyo valor predeterminado apunta a un ejecutable inexistente; omite valores vacíos/ausentes y no toca destinos existentes.
- [x] `muicache-obsolete` detecta solo valores `.FriendlyAppName`/`.ApplicationCompany` con ruta absoluta inexistente y omite nombres que no son ruta.
- [x] `uninstall-missing` detecta solo entradas con `InstallLocation` inexistente y `UninstallString` ausente o con ejecutable directo inexistente; omite `WindowsInstaller`, `SystemComponent`, `ParentKeyName` y `MsiExec`; sus incidencias salen desmarcadas por defecto y con aviso.
- [x] Cambiar de estado a `Ready` conserva todas las incidencias con su categoría, ruta relativa, objetivo y motivo reales; una nueva pasada limpia resultados anteriores.
- [x] Con el ajuste «Copia de seguridad del registro» desactivado, «Corregir seleccionados» queda bloqueado y se indica activarlo; con el ajuste activo, el modal muestra el resumen real y el aviso de modificación real del registro.
- [x] «Cancelar» en el modal no crea backup, no modifica el registro y no inicia la corrección.
- [x] Confirmar crea primero un archivo `.reg` real en `backup_dir` con las claves afectadas; si la creación/exportación falla se aborta sin borrar ninguna clave y se muestra el error.
- [x] El archivo `.reg` generado en sandbox tiene cabecera válida, es importable con `reg import` y restaura las claves/valores del sandbox eliminados.
- [x] La corrección borra únicamente los valores/claves seleccionados dentro de la raíz permitida; conserva valores no seleccionados de la misma clave y claves ajenas.
- [x] Las incidencias corregidas se muestran como «Corregido» y actualizan `last_fixed`; las fallidas se muestran con su error, no abortan el resto y el estado general refleja corrección parcial.
- [x] Cancelar durante `Scanning` vuelve a `Idle` sin resultados; cancelar durante `Fixing` conserva las correcciones reales ya aplicadas y pasa a `Done` parcial.
- [x] Mensajes de workers antiguos no modifican el estado tras cancelar o iniciar una nueva tarea (`task_seq`/`epoch`).
- [x] `registry_remaining`, salud del dashboard, `pending_advice` e insignia lateral usan las incidencias reales no corregidas (0 antes de escanear) y no las 79 mock.
- [x] «Restablecer datos de demostración» vuelve el Registro a `Idle` sin incidencias, cancela el worker y aclara que no restaura claves eliminadas (el backup `.reg` permanece en disco).
- [x] `.\run.ps1 test --quiet` pasa con las pruebas nuevas/actualizadas y `.\run.ps1 build` compila sin errores.
- [x] Todas las pruebas de registro trabajan únicamente en `HKCU\Software\CCleanerMockTests\<único>` creado y limpiado por el test y en un directorio temporal de backups; no tocan claves reales del usuario ni usan `HKLM`/administrador.

## Decisiones

- **Sí:** solo HKCU en fase 1, sin UAC. Reduce riesgo y permite backup/corrección consistente sin elevación; HKLM queda para otra spec.
- **Sí:** 4 reglas conservadoras en lugar de mantener las 9 categorías mock. Es preferible detectar pocos casos reales que borrar claves válidas por heurísticas amplias.
- **Sí:** Uninstall desmarcada por defecto y con condiciones estrictas + aviso. Es la regla con más riesgo de falsos positivos.
- **Sí:** backup `.reg` obligatorio antes de corregir, usando `reg.exe export` por clave afectada. Estandariza el formato, cubre todos los tipos de valor y permite restaurar manualmente; si falla, no se borra nada.
- **Sí:** impedir corregir si `registry_backup` está desactivado. Convierte el ajuste en una protección real y evita borrados sin copia.
- **Sí:** conservar incidencias corregidas/fallidas en la lista con etiqueta de estado. Da trazabilidad real del resultado y permite ver errores parciales.
- **Sí:** motor con raíces de registro inyectables (`software` + `backup_dir`) y pruebas en subclave HKCU aislada. Valida APIs Win32 reales sin acercarse a claves del usuario.
- **Sí:** worker en segundo plano con `task_seq`/cancelación y patrón de mensajes heredado de SPEC 02. Evita bloquear GPUI y workers obsoletos.
- **Sí:** salud/avisos usan incidencias reales del último escaneo (0 antes de escanear). Coherente con SPEC 02; se actualizan pruebas de salud inicial.
- **Sí:** «Restablecer datos de demostración» solo reinicia estado en memoria; no restaura claves y no borra backups.
- **No:** restauración integrada en la app en esta fase. Restaurar manualmente con doble clic/`reg import` es estándar y suficiente.
- **No:** escaneo de `WOW6432Node`/vista 32 bits en esta fase; se documenta como fuera de alcance.
- **No:** borrar claves padre completas cuando la incidencia es un valor. Se borra el valor exacto para minimizar impacto.

## Riesgos

| Riesgo | Mitigación |
| --- | --- |
| Falso positivo en Uninstall u otra regla borra una entrada válida. | Condiciones estrictas, Uninstall desmarcada con aviso, backup `.reg` obligatorio y revisión explícita en modal. |
| Borrado de una clave o valor equivocado por ruta manipulada o duplicada. | Rutas construidas desde catálogo whitelist relativo a HKCU; objetivo tipado (`Key`/`Value`), resolución relativa a `RegistryRoots.software` y verificación antes de borrar. |
| Fallo a mitad de corrección. | Backup previo obligatorio; se registra resultado por incidencia, se continúa con el resto y se muestra estado parcial; nunca se finge éxito. |
| `reg.exe export` falla o el directorio de backup no es escribible. | Comprobar directorio, código de salida y archivo generado; abortar toda corrección antes de cualquier borrado. |
| `task_seq`/workers antiguos pisan estado nuevo o reset. | Token de cancelación, `task_seq` y `epoch` comprobados en cada mensaje; reset cancela el token. |
| Pruebas tocan claves reales del usuario. | `RegistryRoots` inyectable con subclave `HKCU\Software\CCleanerMockTests\<único>` y backup temp; limpieza con `RegDeleteTreeW` en Drop; verificación explícita en revisión. |
| Bloqueo de la UI o del editor de registro por concurrencia. | Operaciones en hilo de fondo con progreso por sondeo ligero (como Limpieza), nunca en el hilo GPUI. |
| Restaurar un `.reg` antiguo sobrescribe cambios posteriores de la misma clave. | Backup limitado a claves afectadas y aviso en modal de que es un snapshot restaurable manualmente. |

## Qué **no** entra en esta spec

- Limpieza real de HKLM, servicios, drivers, tareas o cualquier operación con administrador/UAC.
- Reglas COM/ActiveX, DLL compartidas, extensiones de archivo, iconos, ayuda, plugins o MSI.
- Limpieza de historial/privacidad del registro o “optimización” genérica.
- Restauración integrada, deshacer en la app o backups automáticos programados.
- Otras páginas reales fuera de Registro.
- Persistencia entre sesiones, filtros, búsqueda o reglas configurables.
