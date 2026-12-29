# Pulcro — Limpieza y diagnóstico libre para Windows

![Logo](assets/logo.svg)

Aplicación de escritorio **libre y gratuita** para Windows (licencia MIT) construida con **Rust + [GPUI 0.3](https://gpui.rs/)**. Las páginas **Limpieza personalizada**, **Limpiador de registro**, **Rendimiento**, **Controladores**, **Software**, **Desfragmentador**, **Recuperación** y **Sistema (información del sistema)** funcionan de verdad a nivel de usuario (archivos reales, claves HKCU whitelisted, estado real de inicio/segundo plano/energía, inventario real de dispositivos con detección de actualizaciones en Windows Update, inventario real de programas con detección de actualizaciones vía winget, inventario real de unidades locales en solo lectura con apertura de «Optimizar unidades», restauración real de archivos desde la Papelera de reciclaje del usuario e información real en vivo del sistema operativo, CPU, memoria, BIOS/placa, gráficos, red y monitores). **Configuración** guarda preferencias reales en `%LOCALAPPDATA%\Pulcro\settings.ini` y el **Panel de salud** es configurable. Sin cuentas, claves ni licencias comerciales.

> ⚠️ **Aviso importante:** **Limpieza personalizada** analiza y **borra permanentemente** archivos reales de tu usuario dentro de reglas explícitas; **Limpiador de registro** modifica realmente claves HKCU whitelisted tras exportar una copia `.reg` obligatoria; **Rendimiento** lee y cambia de verdad programas de inicio de usuario (`StartupApproved`), permisos UWP de segundo plano y el plan de energía activo; **Controladores** enumera dispositivos y controladores reales (SetupAPI, solo lectura), consulta actualizaciones de controladores en Windows Update (solo detección), exporta un informe CSV en `%LOCALAPPDATA%\Pulcro` y abre Windows Update o el Administrador de dispositivos, pero **nunca descarga, instala ni desinstala controladores**; **Software** enumera programas clásicos instalados (claves `Uninstall`, solo lectura), consulta actualizaciones con winget (solo detección), exporta un informe CSV y abre Aplicaciones instaladas, pero **nunca instala, actualiza ni desinstala programas**; **Desfragmentador** enumera las unidades locales reales en solo lectura (capacidad, uso, etiqueta, sistema de archivos, tipo SSD/HDD/extraíble/óptica, bus y TRIM), exporta un informe CSV y abre «Optimizar unidades» de Windows, pero **nunca desfragmenta, ejecuta TRIM ni analiza fragmentación por su cuenta**; **Recuperación** analiza en solo lectura la Papelera de reciclaje real de tu usuario (`$Recycle.Bin\<SID>` en unidades locales fijas/extraíbles) y restaura los archivos seleccionados a su ubicación original o a `%USERPROFILE%\Recuperados` sin sobrescribir nada, retirándolos después de la Papelera, pero **nunca analiza sectores del disco, recupera archivos eliminados permanentemente ni vacía la Papelera**; **Sistema** lee en vivo y en solo lectura datos reales del equipo (sistema operativo, CPU, memoria, BIOS/placa base, gráficos, unidades locales, red y monitores) desde APIs Win32 y claves del registro local, sin administrador/UAC, WMI ni procesos externos; **Configuración** solo escribe `%LOCALAPPDATA%\Pulcro\settings.ini` para tus 5 preferencias locales. Ninguna página usa administrador/UAC ni escribe HKLM, servicios, hardware o discos (las entradas de inicio de HKLM/Startup común se muestran solo lectura). «Restablecer datos de la aplicación» no recupera archivos/claves eliminados, no deshace restauraciones ya realizadas, no revierte toggles de Rendimiento o el plan de energía y no toca los controladores, programas ni discos reales; restablece también las preferencias por defecto y los datos de Sistema se vuelven a leer al entrar.

![Panel de salud](docs/dashboard.png)

## Módulos incluidos

| Módulo | Qué hace |
| --- | --- |
| **Panel de salud** | Puntuación 0–100 calculada a partir de las tareas pendientes, anillo de progreso dibujado con `canvas`, resumen de almacenamiento, accesos rápidos y actividad reciente. |
| **Limpieza personalizada** | **Real (nivel usuario):** 6 categorías y 20 reglas que escanean y eliminan archivos reales de tu usuario (temporales, cachés, miniaturas, Jump Lists, Papelera, Portapapeles, cookies opcionales y DNS). Clica «Analizar» para ver tamaños reales y confirma antes de borrar. |
| **Limpiador de registro** | **Real solo HKCU (nivel usuario):** 4 reglas conservadoras (`Run`/`RunOnce`, `App Paths`, `MuiCache`, `Uninstall`). Escaneo real de solo lectura, backup `.reg` obligatorio antes de corregir y borrado real de valores/claves seleccionados. |
| **Optimizador de rendimiento** | **Real (nivel usuario):** programas de inicio reales (HKCU/HKLM Run + Startup; toggles en HKCU vía `StartupApproved`), apps UWP en segundo plano (`BackgroundAccessApplications`) y planes de energía reales dinámicos con Modern Standby detectado. HKLM/Startup común en solo lectura. |
| **Actualizador de controladores** | **Real solo lectura (nivel usuario):** enumera dispositivos/controladores reales con SetupAPI (nombre, fabricante, categoría, versión, fecha, proveedor, INF, estado/problema), detecta actualizaciones de controladores en Windows Update (WUA, solo consulta), exporta un informe CSV y abre Windows Update o el Administrador de dispositivos. Nunca instala, descarga ni desinstala controladores. |
| **Actualizador de software** | **Real solo lectura (nivel usuario):** enumera programas clásicos instalados desde las claves `Uninstall` (HKCU, HKLM 64 y HKLM 32 bits) con nombre, fabricante, versión, fecha, tamaño, ubicación y ámbito; detecta actualizaciones reales con winget (solo consulta), exporta un informe CSV y abre Aplicaciones instaladas. Nunca instala, actualiza ni desinstala programas. |
| **Desfragmentador** | **Real solo lectura (nivel usuario):** enumera unidades locales reales (fijas, extraíbles y ópticas con medio) con capacidad, espacio usado/libre, etiqueta, sistema de archivos, tipo (SSD/HDD/extraíble/óptica/desconocido), bus y compatibilidad TRIM; exporta un informe CSV y abre «Optimizar unidades» de Windows (`dfrgui.exe`). Nunca desfragmenta, ejecuta TRIM, analiza fragmentación ni usa administrador/UAC. |
| **Recuperación de archivos** | **Real (nivel usuario):** analiza en solo lectura la Papelera de reciclaje real de tu usuario en unidades locales fijas/extraíbles (`$I`/`$R`), filtra por carpeta original y tipo, y restaura los archivos seleccionados a la ubicación original o a `%USERPROFILE%\Recuperados` sin sobrescribir (sufijo ` (recuperado)`), retirándolos de la Papelera. Los elementos sin datos se muestran como «Sin datos»; no recupera eliminados permanentes ni analiza sectores ni usa administrador. |
| **Sistema (información del sistema)** | **Real solo lectura (nivel usuario, datos en vivo):** lee el sistema operativo, hostname/usuario, arquitectura y tiempo encendido; CPU (modelo, núcleos/hilos, frecuencia, caché y uso real muestreado), memoria instalada/utilizable/usada, equipo/placa base/BIOS, adaptadores gráficos, unidades locales reales, adaptadores de red (estado, velocidad, MAC, IPv4) y monitores (resolución y frecuencia). Sin temperaturas, SMART, velocidad de RAM ni GPU en tiempo real inventados; sin administrador/UAC, WMI ni procesos externos. |
| **Configuración persistente** | **Real y local (nivel usuario):** 5 preferencias con efecto real guardadas en `%LOCALAPPDATA%\Pulcro\settings.ini` (copia de seguridad del registro, analizar limpieza al abrir, splash y secciones del Panel de salud), «Acerca de» con logo y licencia MIT, y **Restablecer datos de la aplicación** (reinicia estado y preferencias; no recupera archivos/claves eliminados, no revierte Rendimiento y no toca controladores ni programas reales). |

### Limpieza personalizada real

- **Escaneo y borrado real** dentro de reglas de usuario en `src/clean_engine.rs`: Explorer (Recent, miniaturas, Jump Lists), Papelera (`SHQueryRecycleBinW`/`SHEmptyRecycleBinW`), Portapapeles, `%TEMP%`, CrashDumps/WER de usuario, cachés y cookies de Edge/Chrome/Firefox, cachés de Discord/Teams/Spotify/Steam/VS Code y caché DNS (`DnsFlushResolverCache`).
- **Seguridad:** solo rutas whitelisted, sin seguir enlaces simbólicos/junctions/reparse points, sin borrar las carpetas raíz, sin administrador, sin registro ni rutas de sistema. Archivos bloqueados o sin permisos se cuentan como fallidos y el resto continúa.
- **Cookies desmarcadas por defecto** con aviso de cierre de sesión. Los archivos bloqueados por navegadores/aplicaciones abiertos se omiten y se informan.
- **Borrado permanente e irreversible** con modal de confirmación y resumen real. Cancelar durante el análisis vuelve a `Idle`; cancelar durante la limpieza conserva lo ya borrado y pasa a estado parcial.
- **Nota:** el botón «Restablecer datos de la aplicación» solo reinicia el estado en memoria; no recupera archivos eliminados.
- **Límite de fase 1:** no incluye reglas que requieren administrador/UAC (Windows Temp, Prefetch, registros de eventos, firewall, HKLM, WER de sistema, etc.).

### Limpiador de registro real (HKCU)

- **Solo HKCU, sin administrador/UAC:** escanea referencias obsoletas reales en `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` y `RunOnce`, `App Paths`, `MuiCache` y `Uninstall` de usuario.
- **Reglas conservadoras:** omite comandos indirectos (`rundll32`, `cmd`, `powershell`, etc.), MSI, `SystemComponent`, `ParentKeyName` y `MsiExec`; las entradas `Uninstall` salen desmarcadas por defecto con aviso.
- **Copia de seguridad obligatoria:** antes de corregir exporta las claves afectadas a un `.reg` real en `%LOCALAPPDATA%\Pulcro\registry-backups\` con `reg.exe export`. Si el backup falla no se borra nada; si el ajuste «Copia de seguridad del registro» está desactivado no se puede corregir.
- **Corrección real y trazable:** borra únicamente los valores (`RegDeleteValueW`) o claves (`RegDeleteTreeW`/`RegDeleteKeyW`) seleccionados; conserva el resto, registra errores por incidencia, muestra «Corregido»/«Error» y estado parcial. La copia `.reg` se puede restaurar manualmente (`reg import` o doble clic).
- **Restablecer datos de la aplicación** solo reinicia el estado en memoria del Registro; no restaura claves ni borra los backups `.reg`.
- **Límite de fase 1:** no incluye HKLM, COM/ActiveX, DLL compartidas, extensiones de archivo, vista 32 bits ni restauración integrada.

### Rendimiento real (nivel usuario)

- **Programas de inicio:** lee `HKCU/HKLM\Software\Microsoft\Windows\CurrentVersion\Run` y las carpetas Startup de usuario y común; el estado real se lee de `StartupApproved` (`02`/`06` activo, `03`/impar desactivado, ausente activo). Activar/desactivar una entrada de usuario escribe el binario `StartupApproved` de 12 bytes sin borrar el valor `Run` ni el acceso directo. Las entradas HKLM/Startup común son de solo lectura («Requiere administrador»).
- **Segundo plano (UWP):** enumera subclaves reales de `HKCU\Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications`, lee/escribe `Disabled` y `DisabledByUser` por app y `GlobalUserDisabled` global; resuelve nombres desde el repositorio de paquetes con fallback al `PackageFamilyName`. Aviso: no afecta a apps de escritorio tradicionales.
- **Energía:** enumera dinámicamente los planes reales (`PowerEnumerate`/`PowerReadFriendlyName`), marca el activo (`PowerGetActiveScheme`), cambia solo el plan activo (`PowerSetActiveScheme`) y detecta Modern Standby con `GetPwrCapabilities`.
- **Sin métricas inventadas:** se eliminaron tiempo de arranque, impacto y recomendaciones ficticias; el dashboard muestra el conteo real de programas de inicio activos y los toggles son manuales y reversibles.
- **Carga real:** al entrar en Rendimiento o pulsar «Actualizar» se lee el estado real en segundo plano; errores de lectura/escritura se muestran sin mentir en las filas. «Restablecer datos de la aplicación» limpia la UI y cancela el worker, pero no revierte toggles ni el plan de energía (al volver a abrir se lee el estado real).

### Controladores real (solo lectura + Windows Update)

- **Inventario real (SetupAPI, solo lectura):** enumera los dispositivos presentes con `SetupDiGetClassDevsW`/`SetupDiEnumDeviceInfo` y lee propiedades reales (`SetupDiGetDevicePropertyW`/`SetupDiGetDeviceRegistryPropertyW`): nombre, fabricante, clase Windows, categoría en español, versión y fecha del controlador, proveedor, INF, ID de instancia, hardware IDs y código de problema real. Si una propiedad falta se muestra «No disponible»; si la enumeración falla se muestra el error sin inventar datos.
- **Estado y orden reales:** cada dispositivo aparece como «Correcto» o «Problema (código N)» según `DEVPKEY_Device_ProblemCode`, y la lista se ordena por gravedad (problemas > actualización disponible > nombre).
- **Detección real de actualizaciones (solo consulta):** «Buscar actualizaciones» consulta Windows Update Agent con `IsInstalled=0 and Type='Driver'`, comprueba `ResultCode` y muestra título, proveedor, clase, hardware ID, tamaño de descarga (si WUA lo informa) y fecha reales. Las actualizaciones se correlacionan con dispositivos por hardware ID normalizado; las que no coinciden (p. ej. firmware UEFI) se muestran como «Sin dispositivo asociado». Sin consulta correcta no se muestra «Todo al día».
- **Sin descarga ni instalación:** no se usan `IUpdateDownloader`/`IUpdateInstaller`, `pnputil`, `devcon` ni escrituras en DriverStore/HKLM/servicios; no requiere administrador/UAC. Los errores de red/servicio se muestran como error de búsqueda y conservan el último resultado correcto.
- **Acciones reales de nivel usuario:** «Exportar informe CSV» escribe un CSV UTF-8 con BOM en `%LOCALAPPDATA%\Pulcro\driver-reports\controladores-AAAAMMDD-HHMMSS.csv` (escape RFC 4180, dispositivos + actualizaciones no asociadas) y muestra la ruta; «Abrir Windows Update» lanza `ms-settings:windowsupdate`; «Abrir Administrador de dispositivos» lanza `devmgmt.msc` mediante `ShellExecuteW`.
- **Carga real:** al entrar en Controladores o pulsar «Actualizar» se enumeran los dispositivos reales en segundo plano; «Buscar actualizaciones» consulta WUA en otro worker sin bloquear la UI; resultados de workers antiguos se descartan con `task_seq`/`epoch`. «Restablecer datos de la aplicación» limpia la UI y no toca dispositivos ni controladores reales.

### Software real (solo lectura + winget)

- **Inventario real (registro, solo lectura):** lee las claves `Uninstall` de `HKCU`, `HKLM` 64 bits y `HKLM\Software\WOW6432Node`; muestra nombre, fabricante, versión, fecha de instalación, tamaño estimado, ubicación, ámbito (`Usuario`/`Equipo`) y origen. Filtra entradas sin `DisplayName`, `SystemComponent=1` y `ParentKeyName`; los valores ausentes se muestran como «No disponible» y una clave ilegible no aborta el resto.
- **Detección real de actualizaciones (winget, solo consulta):** ejecuta `winget upgrade --include-unknown --disable-interactivity --accept-source-agreements` en segundo plano, sin ventana de consola y con timeout. Muestra nombre, ID, versión instalada, versión disponible y origen (`winget`/`msstore`); correlaciona por nombre normalizado (prefiriendo misma versión instalada) y las actualizaciones sin coincidencia (p. ej. Store) se listan como «Sin coincidencia en el inventario de registro». Si winget falla o no se entiende la salida se muestra un error honesto; sin consulta correcta no se muestra «sin actualizaciones».
- **Sin instalar, actualizar ni desinstalar:** no se usan `winget install`/`uninstall`/`upgrade --id`/`--all`/`--silent`, MSI ni `pnputil`; la app no requiere administrador/UAC. La actualización o desinstalación se hace desde winget o Aplicaciones instaladas y puede requerir administrador.
- **Acciones reales de nivel usuario:** «Exportar informe CSV» escribe un CSV UTF-8 con BOM en `%LOCALAPPDATA%\Pulcro\software-reports\software-AAAAMMDD-HHMMSS.csv` (escape RFC 4180, apps + actualizaciones sin coincidencia) y muestra la ruta; «Abrir Aplicaciones instaladas» lanza `ms-settings:appsfeatures` mediante `ShellExecuteW`.
- **Carga real:** al entrar en Software o pulsar «Actualizar» se enumera el inventario en segundo plano; «Buscar actualizaciones» consulta winget en otro worker; resultados de workers antiguos se descartan con `task_seq`/`epoch`. «Restablecer datos de la aplicación» limpia la UI y no toca los programas instalados.

### Desfragmentador real (solo lectura + Optimizar unidades)

- **Inventario real de unidades locales (solo lectura):** enumera letras con `GetLogicalDriveStringsW`/`GetDriveTypeW` y lee etiqueta y sistema de archivos con `GetVolumeInformationW` y capacidad/libre con `GetDiskFreeSpaceExW`. Incluye unidades fijas, extraíbles y ópticas con medio presente; omite unidades de red, raíces inexistentes y unidades sin medio. Una unidad ilegible no aborta el resto.
- **Tipo de medio, bus y TRIM reales:** abre `\\.\X:` con `CreateFileW` (acceso 0, handle RAII con `CloseHandle`) y consulta `DeviceIoControl(IOCTL_STORAGE_QUERY_PROPERTY)` para `StorageDeviceProperty` (bus: NVMe, SATA, USB, ATA, SAS, RAID, Virtual, Storage Spaces, etc.), `StorageDeviceSeekPenaltyProperty` (SSD si no hay penalización de búsqueda, HDD si la hay) y `StorageDeviceTrimProperty` (TRIM compatible). Si una consulta no está soportada o falla, el dato queda en `None`/«Tipo desconocido»/«No disponible»; nunca se adivina por letra ni tamaño.
- **Sin desfragmentar, TRIM ni administrador:** la app nunca llama a `defrag.exe`, `Optimize-Volume`, `fsutil`, `FSCTL_MOVE_FILE`, `IOCTL_STORAGE_MANAGE_DATA_SET_ATTRIBUTES`, IOCTLs de escritura ni `ShellExecuteW` con `runas`/UAC. No muestra porcentajes de fragmentación ni mapas de bloques porque Windows no los expone sin administrador.
- **Acciones reales de nivel usuario:** «Exportar informe CSV» escribe un CSV UTF-8 con BOM en `%LOCALAPPDATA%\Pulcro\storage-reports\unidades-AAAAMMDD-HHMMSS.csv` (escape RFC 4180, una fila por unidad, columnas `unidad,etiqueta,sistema_archivos,tipo,bus,capacidad_bytes,usado_bytes,libre_bytes,porcentaje_usado,trim_compatible`) y muestra la ruta; «Abrir Optimizar unidades» lanza `dfrgui.exe` mediante `ShellExecuteW` (acción explícita del usuario; Windows puede solicitar administrador en su propia ventana). Si el lanzamiento o la escritura fallan se muestra el error sin fingir éxito.
- **Carga real:** al entrar en Desfragmentador (incluido `PULCRO_PAGE=defrag`) o pulsar «Actualizar» se enumeran las unidades reales en segundo plano; «Actualizar» conserva la unidad seleccionada por ID si sigue existiendo, y si falla muestra el error sin sustituir las unidades previas por una lista vacía falsa. Resultados de workers antiguos se descartan con `task_seq`/`epoch` (incluido al salir de la página). «Restablecer datos de la aplicación» limpia las unidades en memoria y no modifica discos reales.

### Capturas

| Limpieza personalizada | Registro |
| --- | --- |
| ![Limpieza](docs/limpieza.png) | ![Registro](docs/registro.png) |

| Rendimiento | Desfragmentador |
| --- | --- |
| ![Rendimiento](docs/rendimiento.png) | ![Desfragmentador](docs/desfragmentador.png) |

| Recuperación | Sistema |
| --- | --- |
| ![Recuperación](docs/recuperacion.png) | ![Sistema](docs/speccy.png) |

## Requisitos (Windows)

- **Rust** con `rustup` (probado con Rust 1.101, edición 2024). La primera vez `rustup` descargará el toolchain fijado en `rust-toolchain.toml`.
- **Un enlazador para Windows.** Este proyecto está fijado al toolchain **GNU** (`stable-x86_64-pc-windows-gnu`), que usa **MinGW-w64** (no necesita Visual Studio ni Windows SDK):

  ```powershell
  winget install --id BrechtSanders.WinLibs.POSIX.UCRT -e
  ```

  > Alternativa MSVC: si prefieres `stable-x86_64-pc-windows-msvc` y tienes Visual Studio con el SDK de Windows instalado, cambia `rust-toolchain.toml` a ese canal. Los shaders precompilados de `.gpui-shaders` también sirven en MSVC.

- **No hace falta el Windows SDK** para compilar con GNU: los shaders HLSL que GPUI necesita para su renderizador D3D11 ya vienen compilados en `.gpui-shaders/` (ver más abajo).

## Cómo ejecutar

Desde la raíz del proyecto:

```powershell
.\run.ps1          # PowerShell: localiza MinGW, compila y ejecuta
run.bat            # CMD: lo mismo
```

`run.ps1` y `run.bat` añaden `%USERPROFILE%\.cargo\bin` y la carpeta `bin` de MinGW al `PATH` si hace falta, y aceptan argumentos de Cargo:

```powershell
.\run.ps1 build              # solo compilar (debug)
.\run.ps1 test               # ejecutar pruebas
.\run.ps1 build --release
```

Si MinGW ya está en tu `PATH` (por ejemplo tras abrir una terminal nueva después de instalarlo con winget), también funciona directamente:

```powershell
cargo run
cargo test
```

### Abrir una página concreta al iniciar y splash

Variable de entorno opcional `PULCRO_PAGE` (se conserva el alias histórico `CCLEANER_MOCK_PAGE`):

```powershell
$env:PULCRO_PAGE = "defrag"; .\run.ps1
# Omitir el splash de inicio (también configurable en Configuración):
$env:PULCRO_NO_SPLASH = "1"; .\run.ps1
```

Valores: `dashboard`, `clean`, `registry`, `performance`, `drivers`, `software`, `defrag`, `recovery`, `speccy`, `settings`.

Al abrir la aplicación se muestra brevemente (~1,2 s) el **splash** con el logo y la identidad de Pulcro; se puede desactivar con el ajuste persistente «Mostrar pantalla de inicio (splash) al abrir» o con `PULCRO_NO_SPLASH=1/true`.

## Estructura del proyecto

```text
.cargo/config.toml          GPUI_SHADERS_DIR y silenciado del aviso del enlazador GNU
.gpui-shaders/              shaders D3D11 precompilados (.cso)
assets/logo.svg             logo vectorial de Pulcro (también embebido en la UI)
LICENSE                     licencia MIT del proyecto libre
docs/                       capturas usadas en este README
src/main.rs                 arranque de GPUI, título Pulcro, tamaño/posición de ventana según DPI
src/brand.rs                constantes de identidad libre (nombre, tagline, versión, id, rutas, entorno)
src/logo.rs                 widget GPUI del logo vectorial embebido
src/app.rs                  entidad de la aplicación: estado, splash, workers reales, sidebar, cabecera, toast y modal
src/settings_engine.rs      preferencias locales persistentes en %LOCALAPPDATA%\Pulcro\settings.ini
src/clean_engine.rs         motor real de reglas, escaneo/borrado seguro y APIs Win32 (Papelera, Portapapeles, DNS)
src/registry_engine.rs      motor real de registro HKCU: reglas, escaneo solo lectura, backup .reg y borrado
src/perf_engine.rs          motor real de Rendimiento: inicio StartupApproved, segundo plano UWP y energía
src/driver_engine.rs        motor real de Controladores: inventario SetupAPI, detección WUA, CSV y apertura de herramientas
src/software_engine.rs      motor real de Software: inventario Uninstall, detección winget, CSV y apertura de Aplicaciones instaladas
src/storage_engine.rs       motor real de Desfragmentador: inventario de unidades solo lectura, CSV y apertura de Optimizar unidades
src/recovery_engine.rs      motor real de Recuperación: Papelera de reciclaje del usuario ($I/$R), restauración verificada y sin sobrescrituras
src/speccy_engine.rs        motor real de Sistema: sistema operativo, CPU, RAM, BIOS, GPU, red y monitores en vivo y solo lectura
src/model.rs                estado real de todos los módulos y preferencias, lógica pura y pruebas de modelo
src/theme.rs                paleta de colores con acento de marca teal
src/widgets.rs              botones, tarjetas, checkbox, interruptores, barras de progreso y anillo de salud
src/pages/mod.rs            registro de páginas
src/pages/splash.rs         pantalla de inicio con logo, nombre, tagline y pie de licencia
src/pages/dashboard.rs      panel de salud configurable
src/pages/clean.rs          limpieza personalizada
src/pages/registry.rs       limpiador de registro
src/pages/performance.rs    optimizador de rendimiento
src/pages/drivers.rs        controladores (solo lectura + Windows Update)
src/pages/software.rs       software instalado (solo lectura + winget)
src/pages/defrag.rs         desfragmentador (unidades reales solo lectura + Optimizar unidades + CSV)
src/pages/recovery.rs       recuperación de archivos (Papelera de reciclaje real del usuario)
src/pages/speccy.rs         información real en vivo del sistema (solo lectura)
src/pages/settings.rs       configuración persistente, panel de salud, datos y «Acerca de»
tools/compile_shaders.c     compilador offline de shaders (D3DCompile)
run.bat / run.ps1           lanzadores que localizan MinGW y llaman a cargo
```

## Detalles técnicos

- **GPUI 0.3.0** (`gpui` + `gpui_platform`): la aplicación es una entidad `PulcroApp` que implementa `Render`. Los botones, toggles y tarjetas se construyen con el API de elementos (`div`, `Styled`, `InteractiveElement`), con `hover`, `on_click` y listeners de `Context::listener`.
- **Limpieza personalizada real:** `src/clean_engine.rs` trabaja en un hilo en segundo plano con canal `mpsc`, progreso real, cancelación cooperativa y `task_seq` para ignorar workers antiguos. Las raíces (`{APPDATA}`, `{LOCALAPPDATA}`, `{TEMP}`) se resuelven con Known Folders y son inyectables en pruebas; las APIs de Papelera/Portapapeles/DNS están detrás del trait `SystemOps` (`Win32SystemOps` en producción y `FakeSystemOps` en tests).
- **Limpiador de registro real:** `src/registry_engine.rs` escanea HKCU en solo lectura con APIs Win32 (`RegOpenKeyExW`, `RegEnumKeyExW`, `RegEnumValueW`, `RegQueryValueExW`), agrupa las claves afectadas, crea un `.reg` UTF-16LE con `reg.exe export` (fallando en seco si algo no cuadra) y luego borra solo valores/claves seleccionados (`RegDeleteValueW`, `RegDeleteTreeW`, `RegDeleteKeyW`). Usa otro worker `std::thread`+`mpsc` con `registry_task_seq`/`registry_cancel_token`. Las pruebas usan una subclave aislada `HKCU\Software\CCleanerMockTests\<id>` y backup temporal.
- **Rendimiento real:** `src/perf_engine.rs` lee inicio (Run HKCU/HKLM + carpetas Startup; HKLM solo en raíz de producción), `StartupApproved`, `BackgroundAccessApplications` y planes de energía. El worker de carga corre en un hilo con canal `mpsc` y se controla con `perf_task_seq`/`perf_cancel_token`/`epoch`; los toggles de inicio/segundo plano y el cambio de plan se escriben de verdad y solo actualizan la UI si la API tiene éxito. Pruebas en raíz inyectada `HKCU\Software\CCleanerMockTests\<id>` + carpetas Startup temporales + `FakePowerOps` (nunca tocan el plan real del host).
- **Controladores real (solo lectura):** `src/driver_engine.rs` separa el inventario SetupAPI y la consulta WUA detrás de los traits `DeviceOps`/`UpdateOps` (`Win32DeviceOps`/`Win32UpdateOps` solo en producción; `FakeDeviceOps`/`FakeUpdateOps` en tests). Normaliza propiedades reales (nombre con fallbacks, categoría por clase Windows, fechas FILETIME/OLE, código de problema, hardware IDs), correlaciona actualizaciones por hardware ID normalizado sin emparejar firmware/UEFI, ordena por gravedad y exporta CSV RFC 4180 con BOM a un `DriverRoots.report_dir` inyectable (producción `%LOCALAPPDATA%\Pulcro\driver-reports`; tests en directorio temporal). Los botones de herramientas externas usan `ShellExecuteW`; nunca se usan descargadores/instaladores WUA ni escrituras de drivers.
- **Software real (solo lectura):** `src/software_engine.rs` lee las claves `Uninstall` con APIs de registro de solo lectura y consulta winget con una allowlist fija de argumentos (`upgrade --include-unknown --disable-interactivity --accept-source-agreements`), snapshot/timeout y parser de tabla por columnas. `UninstallOps`/`UpdateOps` (`Win32UninstallOps`/`Win32WingetOps` en producción; `FakeUninstallOps`/`FakeUpdateOps` en tests) permiten probar filtros, normalización, correlación por nombre/versión, parser winget, sandbox `HKCU\Software\CCleanerMockTests\<id>` y CSV RFC 4180 con BOM en directorio temporal. Producción escribe informes en `%LOCALAPPDATA%\Pulcro\software-reports` y abre `ms-settings:appsfeatures` con `ShellExecuteW`; nunca instala, actualiza ni desinstala programas.
- **Desfragmentador real (solo lectura):** `src/storage_engine.rs` separa el inventario de unidades detrás del trait `VolumeOps` (`Win32VolumeOps` solo en producción; `FakeVolumeOps` en pruebas), clasifica por `GetDriveTypeW`/seek penalty sin adivinar, traduce `BusType` a nombres legibles, normaliza con `usado = total - libre` saturado y exporta CSV RFC 4180 con BOM a un `StorageRoots.report_dir` inyectable (producción `%LOCALAPPDATA%\Pulcro\storage-reports`; tests en directorio temporal). El worker `std::thread` + `mpsc` + polling GPUI se controla con `DefragState.task_seq`/`epoch` y se invalida al salir de la página; los botones externos usan `ShellExecuteW` solo para `dfrgui.exe`. Nunca se usan APIs de escritura de disco, `defrag.exe`, `Optimize-Volume`, `fsutil`, UAC ni administrador.
- **Recuperación real (Papelera de reciclaje del usuario):** `src/recovery_engine.rs` descubre el SID del usuario actual (`OpenProcessToken`/`GetTokenInformation`/`ConvertSidToStringSidW`) y solo las papeleras `<unidad>:\$Recycle.Bin\<SID>` de unidades locales fijas/extraíbles; resuelve carpetas conocidas y `%USERPROFILE%\Recuperados` con `SHGetKnownFolderPath`. El análisis es solo lectura: parsea `$I` v1/v2 con validación de límites, UTF-16 y ruta local, empareja `$R` real y lista «Sin datos» los `$I` sin `$R` (no seleccionables), ignorando `$R` huérfanos, entradas inválidas y puntos de reanálisis. Restaurar re-analiza y re-valida los orígenes, copia `$R` por bloques verificando bytes a un nombre único con `create_new(true)` (sufijos ` (recuperado)`/` (recuperado N)`, nunca sobrescribe), revierte la copia nueva si falla el borrado de `$I` y solo entonces retira `$I` y `$R` restaurados; los errores son por elemento y los fatales solo por configuración de carpeta inválida antes de procesar. El worker `std::thread` + `mpsc` + polling GPUI se controla con `RecoveryState.task_seq`/`epoch`; `RecoveryRoots` es inyectable y las pruebas usan papeleras temporales con `$I`/`$R` sintéticos sin tocar la Papelera real. Sin administrador/UAC, sin análisis de sectores/MFT y sin `ShellExecuteW`.
- **Speccy real (datos en vivo, solo lectura) / página Sistema:** `src/speccy_engine.rs` separa la recolección real detrás del trait `SpeccyOps` (`Win32SpeccyOps` solo en producción; `FakeSpeccyOps` en pruebas) y la normalización pura. Lee de solo lectura: SO y build desde `HKLM\...\CurrentVersion` + `GetComputerNameExW`/`GetUserNameW`/`GetNativeSystemInfo`/`GetTickCount64`; CPU desde `HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0`, `GetLogicalProcessorInformationEx` (núcleos/caché), `GetActiveProcessorCount`, `CallNtPowerInformation(ProcessorInformation)` y doble muestra de `GetSystemTimes` (250 ms) en el hilo de fondo; RAM con `GlobalMemoryStatusEx`/`GetPhysicallyInstalledSystemMemory`; BIOS/placa desde `HKLM\HARDWARE\DESCRIPTION\System\BIOS`; GPU desde las subclaves numéricas de la clase de adaptadores gráficos; red con `GetAdaptersAddresses`; monitores con `EnumDisplayMonitors`/`GetMonitorInfoW`/`EnumDisplaySettingsW`; y reutiliza `storage_engine::list_volumes(&Win32VolumeOps)` para los volúmenes (un error de unidades queda aislado en `storage_error`). Cada campo ausente/vacío queda en `None`/lista vacía («No disponible»/estado vacío) y nunca se inventan temperaturas, SMART, velocidad/ranuras de RAM ni uso de GPU. El worker `std::thread` + `mpsc` + polling GPUI se controla con `SpeccyState.task_seq`/`epoch`; las pruebas usan `FakeSpeccyOps`, snapshots crudos sintéticos y helpers puros sin tocar el host.
- **Identidad libre, logo y splash:** `src/brand.rs` centraliza nombre (`Pulcro`), tagline, versión (`1.0.0`), id (`pulcro`), rutas y variables de entorno; `assets/logo.svg` + `src/logo.rs` dibujan el logo vectorial embebido en sidebar, splash y «Acerca de». Al abrir la app se muestra un splash breve (~1,2 s, 4 frames × 300 ms) con logo, nombre, tagline, puntos animados y pie de versión/licencia MIT; se controla con `show_splash` y `PULCRO_NO_SPLASH=1`. La app es libre y gratuita bajo licencia MIT (`LICENSE`), sin claves, cuentas ni activaciones.
- **Configuración persistente y panel configurable:** `src/settings_engine.rs` guarda 5 preferencias reales (`registry_backup`, `auto_analyze_on_start`, `show_splash`, `dashboard_show_advice`, `dashboard_show_activity`) en `%LOCALAPPDATA%\Pulcro\settings.ini` con INI UTF-8 tolerante y guardado atómico temporal+rename; si guardar falla, el toggle se revierte y se avisa. El Panel de salud oculta recomendaciones/actividad según los ajustes, «Acciones rápidas» se expande sin actividad y «Analizar limpieza» ejecuta el análisis real de Limpieza. Si `auto_analyze_on_start` está activo, se lanza un único análisis real de solo lectura tras el splash. Los datos nuevos de backups/informes viven en `%LOCALAPPDATA%\Pulcro\...`; los antiguos `%LOCALAPPDATA%\CCleanerPlus` no se borran ni migran.
- **Puntuación de salud dinámica:** se recalcula en cada render a partir de los bytes reales pendientes del último análisis de limpieza, las incidencias reales no corregidas del registro, problemas/actualizaciones reales de Controladores y actualizaciones reales de Software detectadas por winget. Las insignias de la barra lateral y las recomendaciones del panel también son dinámicas; no se usan recomendaciones ficticias de inicio, fragmentación ni cifras ficticias de controladores o software. La salud inicial es 100 hasta que existan análisis/búsquedas reales.
- **Anillo de salud:** dibujado con el API de bajo nivel `canvas` + `PathBuilder::stroke` + `Window::paint_path`.
- **Ventana adaptativa:** `main.rs` consulta el área de trabajo y el DPI del sistema (`SystemParametersInfoW` / `GetDpiForSystem`) para abrir la ventana centrada y ajustada a pantallas con escalado (probado al 125 %).
- **Dependencias:** `gpui`, `gpui_platform` y el crate `windows` 0.62 (features Win32 para Shell/Portapapeles/Known Folders/FileSystem/Registry/Security/Authorization/Threading/Time/Power/Memory/Ioctl/IO/SetupAPI/Properties/UpdateAgent/SystemInformation/WindowsProgramming/NetworkManagement IpHelper y Ndis/WinSock/Graphics Gdi/Ole/Variant/WindowsAndMessaging).
- **Pruebas:** `.\run.ps1 test --quiet` ejecuta 95 pruebas: modelo (salud inicial 100, selección, avisos con datos reales, volúmenes reales sin penalización de fragmentación, filtros/selección de Recuperación, uso de almacenamiento fijo de Speccy, preferencias persistentes y etiquetas de Pulcro), constantes de identidad (`brand.rs`), motor de preferencias (`settings_engine.rs`: defaults, roundtrip, parser tolerante, carga/guardado/reset en temporales, errores de E/S, visibilidad del splash), motor de limpieza en sandbox temporal, motor de registro en subclave `HKCU\Software\CCleanerMockTests\<id>` con backups temporales, motor de Rendimiento en subclave aislada + carpetas Startup temporales + `FakePowerOps` (StartupApproved, inicio/segundo plano reales con raíces inyectadas, planes de energía fake, validaciones), motor de Controladores con `FakeDeviceOps`/`FakeUpdateOps` + helpers puros + directorio temporal (categorías, fechas, normalización, correlación por hardware ID, orden, CSV RFC 4180 con BOM y errores), motor de Software con `FakeUninstallOps`/`FakeUpdateOps` + sandbox `HKCU\Software\CCleanerMockTests\<id>` + directorio temporal (filtros, fechas/tamaños, parser winget, argumentos de solo lectura, correlación, CSV RFC 4180 con BOM y errores), motor de Desfragmentador con `FakeVolumeOps` + helpers puros + directorio temporal (clasificación SSD/HDD/extraíble/óptica/desconocida, bus, normalización, errores, CSV RFC 4180 con BOM, fechas locales), motor de Recuperación con `RecoveryRoots` temporales + `$I`/`$R` sintéticos (parseo v1/v2, validación de rutas, clasificación, análisis, restauración original/carpeta, sufijos sin sobrescritura, copia binaria verificada, rollback, errores aislados, progreso) y motor de Speccy con `FakeSpeccyOps` + snapshots crudos y `Volume` sintéticos + helpers puros (SO/arquitectura/uptime/fechas, uso de CPU, media MHz/caché, RAM, MAC/velocidad/IPv4/adaptadores, monitores, error de almacenamiento aislado). Ninguna prueba automática vacía la Papelera, toca la Papelera real del host, Portapapeles/DNS reales, claves Run/Background reales, cambia el plan activo del host ni invoca `RecoveryRoots::production`, `Win32SpeccyOps`/`collect_live_system`, APIs Win32/registro reales de Speccy, `SettingsRoots::production`/`%LOCALAPPDATA%\Pulcro`, SetupAPI/WUA/winget/`ShellExecuteW`/`Win32VolumeOps` reales, instala controladores, modifica programas o toca discos.

### Sobre los shaders D3D11

El build script de `gpui_renderer_d3d11` intenta compilar `shaders.hlsl` con `fxc.exe` (Windows SDK). Para que el proyecto compile sin ese SDK, los 16 shaders se precompilaron con `D3DCompile` (desde `d3dcompiler_47.dll`, incluida en Windows) y se guardaron en `.gpui-shaders/`. `.cargo/config.toml` define `GPUI_SHADERS_DIR` apuntando a esa carpeta.

Si actualizas GPUI y cambian los shaders, regenera los `.cso` con `tools/compile_shaders.c`:

```powershell
gcc -O2 -o tools/shader_compiler.exe tools/compile_shaders.c -ld3dcompiler_47
# ruta al shaders.hlsl de la versión de gpui_renderer_d3d11 que uses:
.\tools\shader_compiler.exe "$env:USERPROFILE\.cargo\registry\src\<registro>\gpui_renderer_d3d11-0.3.0\src\shaders.hlsl" .gpui-shaders 0
```

El último argumento (`0`) compila con optimizaciones; usa `1` para incluir información de depuración.

## Aviso legal y licencia

**Pulcro** es un proyecto independiente y gratuito publicado bajo **licencia MIT** (ver [`LICENSE`](LICENSE)); no está afiliado ni patrocinado por productos comerciales de terceros. Funciona en local, sin cuentas, claves ni telemetría.

La aplicación escribe únicamente en `%LOCALAPPDATA%\Pulcro` (configuración, backups `.reg` e informes CSV) y ejecuta acciones explícitas sobre archivos reales de tu usuario (Limpieza personalizada, Limpiador de registro HKCU con copia `.reg` obligatoria, Rendimiento, Recuperación de la Papelera del usuario, exportación CSV y apertura de herramientas oficiales de Windows). El resto de módulos leen datos reales en solo lectura (Controladores, Software, Desfragmentador, Sistema) o preferencias locales (Configuración). Los datos antiguos de versiones anteriores en `%LOCALAPPDATA%\CCleanerPlus` permanecen intactos y no se borran ni migran automáticamente. Úsala bajo tu responsabilidad y revisa la selección antes de confirmar acciones destructivas.
