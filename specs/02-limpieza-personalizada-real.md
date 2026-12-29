# SPEC 02 — Limpieza personalizada real (nivel usuario)

> **Estado:** Aprobado
> **Depende de:** SPEC 01
> **Fecha:** 2026-12-24
> **Objetivo:** Sustituir la limpieza simulada de la página Limpieza personalizada por un motor real en Rust que escanea y elimina archivos de usuario permitidos, usando APIs de Windows para Papelera, Portapapeles y DNS.

## Por qué existe esta spec

La SPEC 01 implementó el flujo completo de Limpieza personalizada, pero todos los datos y borrados son mock en memoria. Esta spec cambia únicamente esa página a funcionamiento real a nivel de usuario: los archivos que el usuario marca en la página se escanean y eliminan de verdad dentro de reglas explícitas y seguras.

Esto **modifica el invariante actual de `AGENTS.md`** (“todo es mock, nunca tocar archivos reales”). La nueva regla será: solo Limpieza personalizada realiza operaciones reales, limitadas a rutas de usuario y APIs concretas; el resto de páginas sigue siendo demo mock y no toca el sistema.

## Alcance

**Incluido:**

- Nuevo motor de limpieza real separado de GPUI (`src/clean_engine.rs` o módulo equivalente) con catálogo de reglas reales de nivel usuario.
- Escaneo real de archivos y tamaños; eliminación permanente real de los elementos seleccionados; nombres y estadísticas reales en la UI.
- Acciones reales de sistema para Papelera de reciclaje, Portapapeles y caché DNS usando APIs de Windows.
- Ejecución en segundo plano con progreso real, cancelación cooperativa y protección contra resultados de tareas antiguas (`task_seq`).
- Manejo de archivos bloqueados, sin permisos, inexistentes o con error: no se aborta todo; se informa de fallos y resultados parciales.
- Catálogo real inicial de 6 categorías y 20 elementos (ver tabla siguiente).
- Estados visuales reales: sin analizar, analizando, listo, limpiando, limpiado, parcial/con errores y sin elementos encontrados.
- Modal de confirmación con resumen real y aviso de **borrado permanente irreversible**.
- Ajuste de salud del dashboard y del botón «Restablecer datos de demostración» para no fingir que se restauran archivos borrados.
- Actualización de `AGENTS.md`, `README.md` y textos de ayuda de la página para reflejar el comportamiento real.
- Dependencia directa del crate `windows` (ya presente de forma transitiva en `Cargo.lock` v0.62.x) con las features necesarias; el resto de dependencias se mantiene.
- Pruebas automáticas del motor únicamente contra directorios temporales de prueba inyectados.

**Catálogo real inicial (fase 1, sin administrador):**

| Categoría | Elemento | Regla real |
| --- | --- | --- |
| Explorador de Windows | Historial de documentos recientes | Archivos directos de `{APPDATA}\Microsoft\Windows\Recent` (no recursivo) |
| Explorador de Windows | Miniaturas del Explorador | Archivos `{LOCALAPPDATA}\Microsoft\Windows\Explorer\thumbcache_*.db` (bloqueados se omiten) |
| Explorador de Windows | Papelera de reciclaje | Estadísticas con `SHQueryRecycleBinW`; vaciado con `SHEmptyRecycleBinW` |
| Explorador de Windows | Portapapeles | Detectar formatos y vaciar con APIs de portapapeles (`OpenClipboard`/`EmptyClipboard`/`CloseClipboard`) |
| Sistema | Archivos temporales del usuario | Contenido recursivo de `{TEMP}` (no se borra la carpeta raíz) |
| Sistema | Archivos de volcado de memoria | Contenido de `{LOCALAPPDATA}\CrashDumps` |
| Sistema | Informes de errores del usuario | Contenido de `{LOCALAPPDATA}\Microsoft\Windows\WER\ReportArchive` y `ReportQueue` |
| Navegadores | Edge · Caché | Contenido de `{LOCALAPPDATA}\Microsoft\Edge\User Data\*\Cache\Cache_Data`, `*\Code Cache`, `*\GPUCache` |
| Navegadores | Edge · Cookies | Archivos `*\Network\Cookies` y `Cookies-journal` (desmarcado por defecto, aviso de cierre de sesión) |
| Navegadores | Google Chrome · Caché | Contenido de `{LOCALAPPDATA}\Google\Chrome\User Data\*\Cache\Cache_Data`, `*\Code Cache`, `*\GPUCache` |
| Navegadores | Google Chrome · Cookies | Archivos `*\Network\Cookies` y `Cookies-journal` (desmarcado por defecto, aviso de cierre de sesión) |
| Navegadores | Mozilla Firefox · Caché | Contenido de `{LOCALAPPDATA}\Mozilla\Firefox\Profiles\*\cache2` |
| Navegadores | Mozilla Firefox · Cookies | Archivos `{APPDATA}\Mozilla\Firefox\Profiles\*\cookies.sqlite*` (desmarcado por defecto, aviso de cierre de sesión) |
| Aplicaciones | Discord · Caché | Contenido de `{APPDATA}\discord\Cache`, `Code Cache`, `GPUCache` |
| Aplicaciones | Microsoft Teams · Caché | Contenido de `{APPDATA}\Microsoft\Teams\Cache`, `Code Cache`, `GPUCache` |
| Aplicaciones | Spotify · Caché | Contenido de `{LOCALAPPDATA}\Spotify\Cache` |
| Aplicaciones | Steam · Caché de navegador | Contenido de `{LOCALAPPDATA}\Steam\htmlcache` |
| Aplicaciones | Visual Studio Code · Caché | Contenido de `{APPDATA}\Code\Cache`, `Code Cache`, `GPUCache`, `CachedData` |
| Red e Internet | Caché de DNS | Acción `DnsFlushResolverCache` (cuenta como 1 elemento lógico, 0 bytes) |
| Avanzado | Historial de Jump Lists | Archivos de `{APPDATA}\Microsoft\Windows\Recent\AutomaticDestinations\*` y `CustomDestinations\*` |

**Fuera de alcance (para futuras specs):**

- Reglas que requieren administrador/UAC: Windows Temp, Prefetch, registros de eventos, caché de fuentes, WER de sistema, `MEMORY.DMP` de sistema, logs de firewall y cualquier clave HKLM (incluido historial de red).
- Limpiar registro de Windows desde esta página.
- Hacer reales las demás páginas (Registro, Rendimiento, Controladores, Software, Desfragmentador, Recuperación, Speccy).
- Cerrar o matar navegadores/aplicaciones automáticamente; los archivos bloqueados se omiten y se informan como fallidos.
- Enviar archivos a la Papelera de reciclaje en lugar de borrado permanente, deshacer o restaurar archivos.
- Persistencia entre sesiones, programación, rutas personalizadas, búsqueda, filtros o exclusión configurable.
- Elevación automática, servicio/helper elevado o manifiesto `requireAdministrator`.

## Modelo de datos

Se reemplaza el catálogo mock de `CleanState` en `src/model.rs`. Los datos de resultado dejan de ser tamaños fijos.

```rust
pub enum CleanPhase {
    Idle,
    Analyzing,
    Ready,
    Cleaning,
    Done,
}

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

pub struct CleanItem {
    pub id: &'static str,
    pub name: &'static str,
    pub hint: &'static str,
    pub warning: Option<&'static str>,
    pub default_checked: bool,
    pub checked: bool,
    pub scan: ScanResult,
    pub outcome: Option<CleanOutcome>,
}

pub struct CleanState {
    pub categories: Vec<CleanCategory>,
    pub selected: usize,
    pub phase: CleanPhase,
    pub progress: u8,
    pub confirm_open: bool,
    pub task_seq: u64,
    pub last_freed: u64,
    pub last_files: u32,
    pub last_items: usize,
}
```

Reglas del catálogo y del motor:

```rust
pub enum CleanAction {
    Delete(PathPatternSet), // raíces simbólicas + patrones permitidos
    EmptyRecycleBin,
    ClearClipboard,
    FlushDnsCache,
}

pub struct CleanRule {
    pub id: &'static str,
    pub category: &'static str,
    pub name: &'static str,
    pub hint: &'static str,
    pub warning: Option<&'static str>,
    pub default_checked: bool,
    pub action: CleanAction,
}

pub struct EngineRoots {
    pub roaming_appdata: PathBuf,
    pub local_appdata: PathBuf,
    pub temp: PathBuf,
}
```

- En producción `EngineRoots` se resuelve con Known Folder API de Windows (`{APPDATA}`, `{LOCALAPPDATA}`, `{TEMP}`). En pruebas se inyectan raíces dentro de un directorio temporal único de prueba.
- `SystemOps` (trait interno del motor) encapsula Papelera, Portapapeles y DNS: `Win32SystemOps` en producción y `FakeSystemOps` en pruebas; así las pruebas nunca vacían la Papelera ni limpian el portapapeles real.
- Los patrones con `*` se resuelven por segmentos (sin globs recursivos externos); `{APPDATA}`/`{LOCALAPPDATA}`/`{TEMP}` son raíces simbólicas. No se sigue ningún enlace simbólico, junction ni punto de reparse.
- Reglas de estado que sustituyen a las de SPEC 01:
  - Inicial: todos los elementos `scanned = false`, `checked = default_checked` (cookies desmarcadas), fase `Idle`.
  - `Analyzing`: solo se escanean los elementos marcados; cancelar descarta el escaneo en curso, limpia resultados de escaneo y vuelve a `Idle`.
  - `Ready`: requiere al menos un elemento marcado con resultados encontrados (`found_files > 0` o `found_bytes > 0`); acciones API disponibles cuentan como 1 elemento lógico y 0 bytes.
  - Cambiar cualquier checkbox en `Ready`/`Done` vuelve a `Idle` y pone `progress = 0`, como en SPEC 01.
  - `Cleaning`: borra realmente; cancelar detiene el borrado, conserva los resultados reales de lo ya borrado y pasa a `Done` (resultado parcial), nunca a `Ready`. No hay rollback.
  - `Done`: muestra resultados reales; si quedan archivos fallidos o sin borrar, se indica como parcial y hace falta volver a analizar.
  - `task_seq` identifica el worker de escaneo/limpieza; los mensajes de un worker antiguo se ignoran aunque lleguen después de cancelar o reiniciar.
  - `last_freed`/`last_files`/`last_items` se calculan con los resultados reales de la última limpieza.

## Plan de implementación

1. Añadir `windows` a `Cargo.toml` con las features necesarias (Shell, Clipboard, Known Folders/FileSystem) y actualizar `AGENTS.md` y `README.md` para documentar que Limpieza personalizada es real a nivel usuario y el resto sigue mock. Verificar con `.\run.ps1 build` y `.\run.ps1 test`.
2. Crear el módulo del motor con `CleanRule`, `CleanAction`, `EngineRoots`, `ScanResult`, `CleanOutcome`, resolución de raíces reales y de prueba, y utilidades de patrones/rutas seguras (normalización, rechazo de reparse points y de rutas fuera de raíz). Pruebas unitarias de matching y de rechazo de rutas externas/symlinks en un sandbox temporal.
3. Implementar escaneo real de reglas `Delete`: recorrer raíces y patrones, contar archivos y bytes reales, registrar errores sin abortar, respetar cancelación y emitir progreso. Pruebas en sandbox con directorios anidados, raíces inexistentes, archivos vacíos y enlaces/reparse points omitidos.
4. Implementar borrado real de reglas `Delete`: eliminar solo archivos que coincidan con las raíces/patrones permitidos revalidando la ruta justo antes de borrar, quitar directorios vacíos dentro de las carpetas objetivo (sin borrar las raíces), continuar ante bloqueados/sin permisos y registrar bytes liberados reales y fallos. Pruebas en sandbox de borrado selectivo, conservación de archivos no coincidentes, fallos parciales y cancelación a mitad.
5. Implementar `SystemOps` real con Win32 para Papelera (`SHQueryRecycleBinW`, `SHEmptyRecycleBinW`), Portapapeles y DNS (`DnsFlushResolverCache`), más el doble de pruebas `FakeSystemOps`. Verificar por pruebas que las acciones se planifican y contabilizan sin invocar APIs reales.
6. Sustituir en `src/model.rs` el catálogo mock por el catálogo real y los nuevos campos de `CleanState`; actualizar `selected()`, pendientes, salud (`health_score`/`pending_advice`) y `reset_demo` para usar el último escaneo real y no restaurar archivos. Ajustar las pruebas de modelo afectadas y añadir pruebas de selección/catálogo/salud.
7. Conectar `src/app.rs`: `clean_analyze` y `clean_start_run` lanzan el motor en segundo plano con `task_seq`, canal de progreso hacia la entidad y `Arc<AtomicBool>` de cancelación; `clean_cancel` activa el token; al terminar o cancelar se aplican resultados reales por elemento, actividad, toast y estado parcial. Eliminar el uso de `spawn_ticks` para esta página.
8. Actualizar `src/pages/clean.rs` y el modal de confirmación: estados sin analizar, sin elementos encontrados, parcial/con errores, avisos por elemento (cookies/cierre de navegador), totales reales y aviso de borrado permanente irreversible. Actualizar textos de «Restablecer» para aclarar que no recupera archivos borrados.
9. Actualizar las pruebas de aceptación y ejecutar `.\run.ps1 test --quiet` y `.\run.ps1 build`; hacer una comprobación manual segura creando un archivo de prueba propio en `{TEMP}` y verificando que se detecta y elimina de verdad al analizar y limpiar.

## Criterios de aceptación

- [ ] `AGENTS.md` y `README.md` reflejan que Limpieza personalizada realiza borrado real de nivel usuario; el resto de páginas sigue mock.
- [ ] Al abrir la página, el catálogo real tiene las 6 categorías y 20 elementos de la tabla, sin tamaños mock; los elementos están sin analizar y las cookies están desmarcadas por defecto.
- [ ] «Analizar» solo procesa elementos marcados, muestra archivos y bytes reales del sandbox/sistema de usuario, y deshabilita «Ejecutar limpieza» si no hay elementos marcados o encontrados.
- [ ] En pruebas con raíces inyectadas, el escaneo cuenta exactamente archivos y bytes de los patrones coincidentes, ignora enlaces/junctions y registra raíces inexistentes o errores sin entrar en pánico.
- [ ] Cambiar cualquier checkbox tras analizar vuelve a `Idle`, pone progreso a 0 y exige volver a analizar.
- [ ] La limpieza borra únicamente archivos dentro de las raíces/patrones seleccionados; conserva archivos no coincidentes y archivos de otras reglas no seleccionadas.
- [ ] Los bytes liberados y archivos borrados mostrados coinciden con los eliminados realmente; archivos bloqueados/sin permisos se cuentan como fallidos y el resto continúa, mostrando estado parcial.
- [ ] Cancelar durante `Analyzing` descarta el escaneo y vuelve a `Idle`; cancelar durante `Cleaning` detiene el borrado, conserva resultados reales de lo ya eliminado y pasa a `Done` con estado parcial si corresponde.
- [ ] Los ticks/mensajes de un worker antiguo no modifican el estado tras cancelar o iniciar una nueva tarea (`task_seq`).
- [ ] Papelera consulta y vacía mediante las APIs de Shell, Portapapeles mediante APIs de portapapeles y DNS mediante `DnsFlushResolverCache`; las pruebas usan `FakeSystemOps` y no tocan esos recursos reales.
- [ ] El modal de confirmación muestra el resumen real seleccionado y el aviso de borrado permanente irreversible; «Cancelar» no borra ni inicia la limpieza.
- [ ] Al no encontrar elementos, la tarjeta lo indica y ambos botones quedan deshabilitados; al completar una limpieza sin fallos se muestra estado limpio y, si hay fallos, se muestra parcial con el número de fallidos.
- [ ] La salud del dashboard y `pending_advice` usan los bytes reales pendientes del último escaneo (0 si aún no hay escaneo) y no los 28 elementos/2.01 GB mock.
- [ ] «Restablecer datos de demostración» deja la página en estado inicial sin analizar y aclara que no recupera archivos eliminados; no restaura archivos reales.
- [ ] `.\run.ps1 test --quiet` pasa con las pruebas nuevas/actualizadas y `.\run.ps1 build` compila sin errores.
- [ ] Ninguna prueba automática toca archivos reales del usuario, Papelera, Portapapeles ni DNS; solo el flujo manual con archivo de prueba en `{TEMP}` modifica el sistema.
- [ ] No se accede a rutas de sistema que requieren administrador ni se modifica el registro de Windows.

## Decisiones

- **Sí:** nueva SPEC 02 dependiente de SPEC 01 en lugar de reescribir la 01. Conserva el historial del flujo de UI ya implementado.
- **Sí:** solo Limpieza personalizada real; resto de módulos sigue mock. Mantiene el alcance manejable y no exige rehacer toda la aplicación.
- **Sí:** fase 1 solo nivel usuario sin UAC. Evita operaciones peligrosas y manifiestos de administrador; Windows Temp, Prefetch, eventos, firewall, HKLM y WER de sistema quedan para otra spec.
- **Sí:** añadir el crate `windows`. Da bindings seguros y mantenidos para Shell/Portapapeles/Known Folders; ya está en `Cargo.lock` como dependencia transitiva. Se permite solo este crate adicional y se actualiza `AGENTS.md`.
- **Sí:** borrado permanente con confirmación explícita. Es el comportamiento real de limpieza de basura; mover cachés a la Papelera llenaría el disco y complicaría el borrado.
- **Sí:** cookies y datos de sesión desmarcados por defecto y con aviso. Evita cerrar sesiones sin intención; el usuario puede marcarlos.
- **Sí:** motor inyectable con `EngineRoots` y `SystemOps`. Permite probar escaneo/borrado real en sandbox sin tocar recursos reales del equipo.
- **Sí:** cancelar limpieza deja resultados parciales reales y pasa a `Done`. No se puede deshacer un borrado ya ejecutado; fingir `Ready` o “0 cambios” sería incorrecto.
- **Sí:** «Restablecer datos de demostración» solo reinicia UI/estado en memoria. No debe prometer restaurar archivos eliminados.
- **Sí:** salud del dashboard usa el último escaneo real para la parte de limpieza, con contribución 0 si aún no se ha analizado.
- **No:** cerrar procesos de navegadores/aplicaciones automáticamente. Se omiten archivos bloqueados y se informa del fallo.

## Riesgos

| Riesgo | Mitigación |
| --- | --- |
| Borrar archivos equivocados por patrón demasiado amplio o ruta manipulada. | Catálogo whitelist por raíces simbólicas, revalidar ruta antes de borrar, rechazar reparse points y nunca salir de la raíz permitida. |
| Cancelar o cerrar la app a mitad de limpieza deja estado parcial. | El motor reporta progreso/resultados reales; cancelar conserva lo ya borrado y `Done` muestra el resultado parcial; no prometer rollback. |
| Archivos en uso (navegador/Explorer/TEMP) fallan al borrar. | Continuar con los demás, contar fallidos y mostrarlos; avisos de cerrar apps/navegadores antes de limpiar. |
| Pruebas tocan recursos reales del host. | `EngineRoots` y `SystemOps` inyectables; pruebas solo usan sandbox temporal y `FakeSystemOps`. |
| El worker termina tras cancelar o nueva tarea y pisa estado nuevo. | `task_seq` y comprobación de resultados; token de cancelación consultado por el motor. |
| Acciones reales de Papelera/Portapapeles/DNS difíciles de probar automáticamente sin efectos secundarios. | Separar `SystemOps`, probar planificación/contadores con fake y verificar manualmente de forma controlada. |
| Cambio de comportamiento contradice README/AGENTS que dicen “todo mock”. | Actualizar ambos documentos en el primer paso y en la checklist de aceptación. |

## Qué **no** entra en esta spec

- Limpieza real con administrador/UAC, registro de Windows, eventos, Prefetch, firewall o servicio de fuentes.
- Otras páginas reales fuera de Limpieza personalizada.
- Restauración de archivos, deshacer, envío a Papelera o rollback de limpiezas parciales.
- Persistencia, reglas configurables, búsqueda, filtros, exclusiones o programación.
- Cerrar automáticamente navegadores o aplicaciones.
