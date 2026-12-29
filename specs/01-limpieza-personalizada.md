# SPEC 01 — Completar Limpieza personalizada

> **Estado:** Aprobado
> **Depende de:** Ninguna
> **Fecha:** 2026-12-24
> **Objetivo:** Completar la página de Limpieza personalizada en Rust/GPUI con análisis acotado a la selección, confirmación y cancelación de tareas, estados vacíos y pruebas del modelo, manteniendo todos los datos simulados en memoria.

## Alcance

**Incluido:**

- Hacer que «Analizar» requiera al menos un elemento marcado y analice únicamente la selección actual.
- Invalidar el análisis cuando cambia la selección, obligando a volver a analizar antes de limpiar.
- Añadir un modal de confirmación antes de ejecutar la limpieza, con resumen de elementos, archivos y bytes seleccionados y aviso de que la acción es simulada.
- Permitir cancelar un análisis o una limpieza en curso sin aplicar cambios parciales.
- Completar los estados visuales de la página: sin selección, todo limpio y categorías limpias.
- Añadir pruebas del modelo para los casos límite de selección, restos pendientes y salud tras limpiar todo.
- Actualizar la documentación de ayuda dentro de la propia página (textos de estado y botones).

**Fuera de alcance (para futuras specs):**

- Leer, borrar o modificar archivos, registro, controladores o cualquier estado real del sistema.
- Persistencia entre sesiones o guardado en disco.
- Rutas personalizadas, reglas de exclusión, búsqueda, filtros o nuevas categorías/elementos mock.
- Programación de limpiezas, deshacer, atajos de teclado o accesibilidad avanzada.
- Cambios en otras páginas o en la lógica global de salud más allá de mantener la integración existente.

## Modelo de datos

Se amplía `CleanState` en `src/model.rs` y se mantiene el resto de estructuras (`CleanCategory`, `CleanItem`, `CleanPhase`).

```rust
pub struct CleanState {
    pub categories: Vec<CleanCategory>,
    pub selected: usize,
    pub phase: CleanPhase,
    pub progress: u8,
    /// Modal de confirmación de limpieza abierto.
    pub confirm_open: bool,
    /// Identificador de la tarea de análisis/limpieza actual; invalida ticks antiguos.
    pub task_seq: u64,
    pub last_freed: u64,
    pub last_files: u32,
    pub last_items: usize,
}
```

Reglas de estado:

- `Idle`: sin análisis válido para la selección actual.
- `Analyzing`: análisis en curso; la selección no se puede editar.
- `Ready`: la selección actual está analizada y se puede ejecutar la limpieza.
- `Cleaning`: limpieza en curso; los cambios reales del mock se aplican solo en el último tick.
- `Done`: última limpieza completada; si queda algo pendiente, cambiar la selección vuelve a `Idle`.
- `confirm_open` solo puede ser `true` en fase `Ready`.
- `task_seq` se incrementa al iniciar análisis, al iniciar limpieza, al cancelar y al resetear; cada tarea captura su valor y abandona si ya no coincide.

## Plan de implementación

1. Ampliar `CleanState` con `confirm_open: false` y `task_seq: 0`, inicializarlos en `AppData::initial()` y verificar que el proyecto compila y que `.\run.ps1 test` sigue pasando.
2. Hacer que `clean_analyze` solo arranque si `clean.selected().0 > 0`; capturar un nuevo `task_seq` y hacer que el tick del análisis se detenga si `phase != CleanPhase::Analyzing` o si `task_seq` cambia. Prueba manual: con todo desmarcado, invocar la acción no inicia el análisis.
3. Hacer que cualquier cambio de selección (`clean_toggle_category`, `clean_toggle_all`, `clean_toggle_item`) pase la fase `Ready` o `Done` a `Idle`, con `progress = 0`, para exigir un nuevo análisis antes de limpiar. Prueba manual: analizar, desmarcar un ítem y ver que «Ejecutar limpieza» se deshabilita.
4. Añadir `clean_cancel` en `src/app.rs`: incrementa `task_seq`, pasa `Analyzing -> Idle` y `Cleaning -> Ready`, pone `progress = 0`, cierra `confirm_open` y llama a `cx.notify()`. Añadir el botón «Cancelar» en la tarjeta de estado de `src/pages/clean.rs` cuando la fase sea `Analyzing` o `Cleaning`. Prueba manual: cancelar a mitad de progreso y comprobar que no se limpia nada.
5. Añadir los handlers de confirmación en `src/app.rs`: `clean_request_run` (solo en `Ready` con selección, abre `confirm_open`), `clean_cancel_run` (cierra el modal) y `clean_confirm_run` (cierra el modal, incrementa `task_seq` y lanza la limpieza existente desde `Ready`). En `navigate`, cerrar también `clean.confirm_open`. Prueba manual: pulsar «Ejecutar limpieza» y ver el modal sin iniciar todavía la limpieza.
6. Renderizar el modal de confirmación de limpieza en `src/app.rs` (mismo patrón visual que el modal del registro), con el resumen de `clean.selected()`, el aviso de simulación y los botones «Cancelar» / «Limpiar ahora» conectados a los handlers. Cambiar el botón «Ejecutar limpieza» de `clean.rs` para llamar a `clean_request_run` y habilitarlo solo en `Ready` con `sel_items > 0`.
7. Completar los estados visuales en `src/pages/clean.rs`: cuando `remaining_items == 0` mostrar estado verde «Todo limpio» y mantener ambos botones deshabilitados; cuando `Idle` y `sel_items == 0` mostrar la indicación «Selecciona al menos un elemento para analizar»; deshabilitar «Analizar» sin selección; mantener las etiquetas «Limpio» y «Limpiado» en categorías e ítems ya limpiados.
8. Ampliar las pruebas de `src/model.rs`: selección vacía devuelve `(0, 0, 0)`; tras marcar/desmarcar ítems los totales de selección y restos son coherentes; tras limpiar todo `remaining_items() == 0`, `remaining_bytes() == 0`, todas las categorías quedan sin pendientes y la salud alcanza el umbral existente; ajustar las aserciones de datos mock solo si cambia el modelo.

## Criterios de aceptación

- [x] Con 0 elementos marcados, «Analizar» está deshabilitado y la tarjeta indica que hay que seleccionar al menos un elemento.
- [x] Al pulsar «Analizar» con una selección parcial, el análisis solo considera los elementos marcados y al terminar muestra en `Ready` los elementos, archivos y bytes de esa selección.
- [x] Cambiar cualquier checkbox tras un análisis devuelve la fase a `Idle`, pone el progreso a 0 y deshabilita «Ejecutar limpieza» hasta volver a analizar.
- [x] «Ejecutar limpieza» solo está habilitado en `Ready` con al menos un elemento marcado.
- [x] Pulsar «Ejecutar limpieza» abre un modal con el resumen de elementos, archivos y bytes seleccionados y un aviso explícito de que la acción es simulada.
- [x] «Cancelar» en el modal no modifica el estado ni inicia la limpieza.
- [x] Confirmar el modal inicia la limpieza simulada y, al terminar, los ítems marcados quedan con `cleaned = true`, `bytes = 0` y `checked = false`; se actualizan `last_freed`, `last_files`, `last_items`, la actividad reciente y el toast.
- [x] Durante `Analyzing` o `Cleaning` aparece «Cancelar»; pulsarlo cancela la tarea, deja la fase en `Idle` o `Ready` respectivamente, pone el progreso a 0 y los ticks antiguos ya no modifican el estado.
- [x] Al limpiar todos los elementos, la tarjeta muestra «Todo limpio», las categorías muestran «Limpio» y ambos botones quedan deshabilitados.
- [x] «Restablecer datos de demostración» restaura las 6 categorías y los 28 elementos mock (~2.01 GB) y cancela cualquier tarea en curso.
- [x] `.\run.ps1 test` pasa con las pruebas nuevas o actualizadas.
- [x] Ninguna acción lee ni modifica archivos, registro, controladores, energía o hardware real.

## Decisiones

- **Sí:** analizar solo los elementos marcados. Evita mostrar trabajo que el usuario no va a ejecutar y da coherencia al flujo.
- **Sí:** invalidar el análisis al cambiar la selección. Evita limpiar elementos no analizados y estados ambiguos entre «listo» y selección actual.
- **Sí:** modal de confirmación antes de limpiar. El registro ya usa este patrón y aquí se muestra el impacto exacto de una acción destructiva simulada.
- **Sí:** cancelación cooperativa con `task_seq` en lugar de abortar tareas de GPUI. Encaja con `spawn_ticks` y evita que ticks antiguos pisen una tarea nueva.
- **Sí:** aplicar los cambios del mock solo en el último tick de limpieza. Permite cancelar sin dejar estado a medias.
- **Sí:** mantener `CleanPhase` sin nuevos estados. Los estados «sin selección» y «todo limpio» se derivan de la selección y los elementos restantes.
- **Sí:** mantener datos mock actuales (6 categorías, 28 elementos). La spec se centra en cerrar el flujo, no en ampliar datos.
- **Sí:** mantener estado solo en memoria. Respeta la naturaleza de demo mock y evita introducir persistencia sin requisito.

## Riesgos

| Riesgo | Mitigación |
| --- | --- |
| Ticks antiguos pisan una tarea nueva tras cancelar y volver a analizar. | Cada tarea captura `task_seq` y se detiene si ya no coincide. |
| La confirmación queda abierta tras navegar o resetear. | `navigate` y `reset_demo` cierran `confirm_open`; `AppData::initial()` lo recrea en `false`. |
| Cambiar el modelo rompe las aserciones de datos mock existentes. | Mantener los conteos actuales y ejecutar `.\run.ps1 test` en cada paso. |
| El modal no bloquea clics de fondo. | Usar el mismo patrón `absolute().inset_0().occlude()` que el modal de registro. |

## Qué **no** entra en esta spec

- Limpieza real del sistema ni lectura de datos reales.
- Persistencia, rutas personalizadas o reglas de exclusión.
- Nuevas categorías, nuevos ítems mock o cambios de diseño general de la aplicación.
- Programación automática, deshacer o atajos de teclado.
