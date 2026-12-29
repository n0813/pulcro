//! Real recovery from the current user's Recycle Bin: filter real deleted
//! entries and restore them to their original location or %USERPROFILE%\Recuperados.

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, SharedString,
    StatefulInteractiveElement, Window, div, px, rgb,
};

use crate::app::PulcroApp;
use crate::model::*;
use crate::pages::page_col;
use crate::theme as t;
use crate::widgets as w;

const TYPE_FILTERS: [(Option<FileKind>, &str); 6] = [
    (None, "Todos"),
    (Some(FileKind::Image), "Imágenes"),
    (Some(FileKind::Document), "Documentos"),
    (Some(FileKind::Video), "Vídeos"),
    (Some(FileKind::Audio), "Audio"),
    (Some(FileKind::Archive), "Archivos"),
];

const DESTINATIONS: [RecoveryDestination; 2] = [
    RecoveryDestination::Original,
    RecoveryDestination::RecoveredFolder,
];

fn destination_summary(destination: RecoveryDestination) -> &'static str {
    match destination {
        RecoveryDestination::Original => "Ubicación original",
        RecoveryDestination::RecoveredFolder => "%USERPROFILE%\\Recuperados",
    }
}

pub fn render(app: &PulcroApp, cx: &mut Context<PulcroApp>) -> AnyElement {
    let rec = &app.data.recovery;
    let phase = rec.phase;
    let busy = rec.is_busy();
    let (sel_count, sel_bytes) = rec.selected_totals();
    let pending_count = rec.visible_pending_count();
    let pending_bytes = rec.visible_pending_bytes();
    let unavailable_count = rec.visible_unavailable_count();

    // ---- configuration card --------------------------------------------------
    let mut location_chips = div().flex().flex_wrap().gap_2();
    for location in RecoveryLocation::ALL {
        let active = rec.location == location;
        let mut chip = div()
            .id(SharedString::from(format!("rec-loc-{location:?}")))
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py(px(8.))
            .rounded_lg()
            .border_1()
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .on_click(cx.listener(
                move |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                    this.recovery_set_location(location, cx);
                },
            ))
            .child(div().text_size(px(12.)).child(location.icon()))
            .child(location.label());
        if active {
            chip = chip
                .bg(rgb(t::ACCENT))
                .border_color(rgb(t::ACCENT))
                .text_color(rgb(0xFFFFFF));
        } else {
            chip = chip
                .bg(rgb(t::CARD))
                .border_color(rgb(t::BORDER_STRONG))
                .text_color(rgb(t::TEXT))
                .hover(|s| s.border_color(rgb(t::ACCENT)).bg(rgb(t::ACCENT_SOFT)));
        }
        if busy {
            chip = chip.opacity(0.55);
        }
        location_chips = location_chips.child(chip);
    }

    let mut filter_chips = div().flex().flex_wrap().gap_2();
    for (kind, label) in TYPE_FILTERS {
        let active = rec.filter == kind;
        let mut chip = div()
            .id(SharedString::from(format!("rec-filter-{kind:?}")))
            .px_3()
            .py(px(6.))
            .rounded_full()
            .border_1()
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .cursor_pointer()
            .on_click(cx.listener(
                move |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                    this.recovery_set_filter(kind, cx);
                },
            ))
            .child(label);
        if active {
            chip = chip
                .bg(rgb(t::TEXT))
                .border_color(rgb(t::TEXT))
                .text_color(rgb(0xFFFFFF));
        } else {
            chip = chip
                .bg(rgb(t::SUBTLE))
                .border_color(rgb(t::BORDER))
                .text_color(rgb(t::TEXT_MUTED))
                .hover(|s| s.bg(rgb(0xECEFF3)).text_color(rgb(t::TEXT)));
        }
        if busy {
            chip = chip.opacity(0.55);
        }
        filter_chips = filter_chips.child(chip);
    }

    let mut destination_chips = div().flex().flex_wrap().gap_2();
    for destination in DESTINATIONS {
        let active = rec.destination == destination;
        let mut chip = div()
            .id(SharedString::from(match destination {
                RecoveryDestination::Original => "rec-dest-original",
                RecoveryDestination::RecoveredFolder => "rec-dest-folder",
            }))
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py(px(8.))
            .rounded_lg()
            .border_1()
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .on_click(cx.listener(
                move |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                    this.recovery_set_destination(destination, cx);
                },
            ))
            .child(destination.label());
        if active {
            chip = chip
                .bg(rgb(t::ACCENT))
                .border_color(rgb(t::ACCENT))
                .text_color(rgb(0xFFFFFF));
        } else {
            chip = chip
                .bg(rgb(t::CARD))
                .border_color(rgb(t::BORDER_STRONG))
                .text_color(rgb(t::TEXT))
                .hover(|s| s.border_color(rgb(t::ACCENT)).bg(rgb(t::ACCENT_SOFT)));
        }
        if busy {
            chip = chip.opacity(0.55);
        }
        destination_chips = destination_chips.child(chip);
    }

    let config_card = w::card()
        .flex()
        .flex_col()
        .gap_4()
        .p_5()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(t::TEXT_MUTED))
                        .child("UBICACIÓN DE BÚSQUEDA (CARPETA ORIGINAL)"),
                )
                .child(location_chips),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(t::TEXT_MUTED))
                        .child("TIPO DE ARCHIVO"),
                )
                .child(filter_chips),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(t::TEXT_MUTED))
                        .child("DESTINO AL RESTAURAR"),
                )
                .child(destination_chips)
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(t::TEXT_MUTED))
                        .child(format!(
                            "{} {}",
                            RecoveryDestination::Original.hint(),
                            RecoveryDestination::RecoveredFolder.hint()
                        )),
                ),
        );

    // ---- status card ---------------------------------------------------------
    let status_card: AnyElement = match phase {
        RecoveryPhase::Idle => {
            let has_error = rec.last_error.is_some();
            let (icon, color, soft) = if has_error {
                ("!", t::RED, t::RED_SOFT)
            } else {
                ("⟲", t::TEAL, t::TEAL_SOFT)
            };
            let title = if has_error {
                "No se pudo analizar la Papelera de reciclaje"
            } else {
                "Listo para analizar la Papelera de reciclaje"
            };
            let description = match &rec.last_error {
                Some(error) => error.clone(),
                None => {
                    "Se leerán los archivos eliminados de tu usuario que aún conservan sus datos. \
                     No se modifica nada hasta que pulses Restaurar."
                        .to_string()
                }
            };
            w::card()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .p_5()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .min_w_0()
                        .child(w::icon_chip(icon, color, soft, 42.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(16.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(t::TEXT))
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(rgb(t::TEXT_MUTED))
                                        .child(description),
                                ),
                        ),
                )
                .child(w::btn_primary(
                    "rec-scan",
                    if has_error { "Reintentar" } else { "Analizar" },
                    true,
                    cx.listener(|this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                        this.recovery_refresh(cx);
                    }),
                ))
                .into_any_element()
        }
        RecoveryPhase::Scanning => w::card()
            .flex()
            .flex_col()
            .gap_3()
            .p_5()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(w::icon_chip("⟲", t::TEAL, t::TEAL_SOFT, 42.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(t::TEXT))
                                    .child("Analizando la Papelera de reciclaje…"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(t::TEXT_MUTED))
                                    .child(
                                        "Leyendo la Papelera de reciclaje de tu usuario en las \
                                         unidades locales. No se modifica ningún archivo.",
                                    ),
                            ),
                    ),
            )
            .into_any_element(),
        RecoveryPhase::Results => {
            let mut card = w::card().flex().flex_col().gap_3().p_5();
            let title = if rec.items.is_empty() {
                "La Papelera de reciclaje está vacía".to_string()
            } else if pending_count == 0 && unavailable_count == 0 {
                "No hay archivos en esta ubicación o tipo".to_string()
            } else if pending_count == 0 {
                format!(
                    "{} sin datos (no recuperables)",
                    fmt_num(unavailable_count)
                )
            } else if unavailable_count > 0 {
                format!(
                    "{} archivos recuperables ({}) · {} sin datos",
                    fmt_num(pending_count),
                    fmt_bytes(pending_bytes),
                    fmt_num(unavailable_count)
                )
            } else {
                format!(
                    "{} archivos recuperables ({})",
                    fmt_num(pending_count),
                    fmt_bytes(pending_bytes)
                )
            };
            let mut subtitle = format!(
                "Destino: {} · {} seleccionados ({})",
                destination_summary(rec.destination),
                fmt_num(sel_count),
                fmt_bytes(sel_bytes)
            );
            if let Some(scanned_at) = &rec.scanned_at {
                subtitle = format!("Analizado: {scanned_at} · {subtitle}");
            }
            card = card.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .min_w_0()
                            .child(w::icon_chip("⟲", t::TEAL, t::TEAL_SOFT, 42.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(px(16.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(t::TEXT))
                                            .child(title),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(rgb(t::TEXT_MUTED))
                                            .child(subtitle),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap_2()
                            .child(w::btn_secondary(
                                "rec-rescan",
                                "Volver a analizar",
                                true,
                                cx.listener(
                                    |this: &mut PulcroApp,
                                     _: &ClickEvent,
                                     _: &mut Window,
                                     cx| {
                                        this.recovery_refresh(cx);
                                    },
                                ),
                            ))
                            .child(w::btn_primary(
                                "rec-recover",
                                format!("Restaurar ({})", fmt_num(sel_count)),
                                sel_count > 0,
                                cx.listener(
                                    |this: &mut PulcroApp,
                                     _: &ClickEvent,
                                     _: &mut Window,
                                     cx| {
                                        this.recovery_restore(cx);
                                    },
                                ),
                            )),
                    ),
            );
            if let Some(warning) = &rec.scan_warning {
                card = card.child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(t::AMBER))
                        .child(format!("Aviso: {warning}")),
                );
            }
            if let Some(error) = &rec.last_error {
                card = card.child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(t::RED))
                        .child(format!("Error al restaurar: {error}")),
                );
            }
            card.into_any_element()
        }
        RecoveryPhase::Restoring => {
            let (done, total) = rec.restore_progress;
            let ratio = if total == 0 {
                0.0
            } else {
                (done as f32 / total as f32).clamp(0.0, 1.0)
            };
            w::card()
                .flex()
                .flex_col()
                .gap_3()
                .p_5()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_4()
                        .child(
                            div()
                                .text_size(px(16.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(t::TEXT))
                                .child(format!(
                                    "Restaurando archivos… {} de {}",
                                    fmt_num(done),
                                    fmt_num(total)
                                )),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(t::TEXT_MUTED))
                                .child(format!(
                                    "Destino: {}",
                                    destination_summary(rec.destination)
                                )),
                        ),
                )
                .child(w::progress_bar(ratio, t::GREEN))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(t::TEXT_MUTED))
                        .child(
                            "Copiando desde la Papelera de reciclaje; no se sobrescriben archivos existentes.",
                        ),
                )
                .into_any_element()
        }
        RecoveryPhase::Done => {
            let failed = rec.last_failed;
            let restored = rec.last_restored;
            let (icon, color, soft) = if failed == 0 {
                ("✓", t::GREEN, t::GREEN_SOFT)
            } else if restored > 0 {
                ("!", t::AMBER, t::AMBER_SOFT)
            } else {
                ("!", t::RED, t::RED_SOFT)
            };
            let title = if failed == 0 {
                "Recuperación completada"
            } else if restored > 0 {
                "Recuperación completada con errores"
            } else {
                "No se pudo restaurar ningún archivo"
            };
            let description = if failed == 0 {
                format!(
                    "Se restauraron {} archivos ({}). Revisa la lista para ver la ruta final de cada uno.",
                    fmt_num(restored),
                    fmt_bytes(rec.last_bytes)
                )
            } else {
                format!(
                    "Se restauraron {} archivos ({}) y {} con error. Consulta el motivo en cada fila.",
                    fmt_num(restored),
                    fmt_bytes(rec.last_bytes),
                    fmt_num(failed)
                )
            };
            w::card()
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .p_5()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .min_w_0()
                        .child(w::icon_chip(icon, color, soft, 42.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(16.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(t::TEXT))
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(rgb(t::TEXT_MUTED))
                                        .child(description),
                                ),
                        ),
                )
                .child(w::btn_ghost(
                    "rec-rescan",
                    "Volver a analizar",
                    true,
                    cx.listener(|this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                        this.recovery_refresh(cx);
                    }),
                ))
                .into_any_element()
        }
    };

    // ---- results list --------------------------------------------------------
    let results_card: Option<AnyElement> = if matches!(
        phase,
        RecoveryPhase::Results | RecoveryPhase::Restoring | RecoveryPhase::Done
    ) {
        let visible: Vec<(usize, &RecoveryItem)> = rec
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| rec.is_visible(item))
            .collect();
        let selectable_visible = visible
            .iter()
            .filter(|(_, item)| RecoveryState::is_selectable(item))
            .count();
        let can_toggle = phase == RecoveryPhase::Results && selectable_visible > 0;
        let all_checked = can_toggle
            && visible
                .iter()
                .filter(|(_, item)| RecoveryState::is_selectable(item))
                .all(|(_, item)| item.checked);

        let mut header = div()
            .id("rec-toggle-all")
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .px_4()
            .py_3()
            .bg(rgb(t::SUBTLE))
            .border_b_1()
            .border_color(rgb(t::BORDER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(w::checkbox(all_checked, t::ACCENT))
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(if can_toggle {
                                t::TEXT
                            } else {
                                t::TEXT_FAINT
                            }))
                            .child(if all_checked {
                                "Quitar selección"
                            } else {
                                "Seleccionar todo"
                            }),
                    ),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(t::TEXT_MUTED))
                    .child(format!(
                        "{} seleccionados · {}",
                        fmt_num(sel_count),
                        fmt_bytes(sel_bytes)
                    )),
            );
        if can_toggle {
            header = header
                .cursor_pointer()
                .hover(|s| s.bg(rgb(0xEFF2F6)))
                .on_click(cx.listener(
                    |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                        this.recovery_toggle_all(cx);
                    },
                ));
        }

        let mut card = w::card().flex().flex_col().overflow_hidden().child(header);
        if visible.is_empty() {
            let (title, description) = if rec.items.is_empty() {
                (
                    "La Papelera de reciclaje está vacía",
                    "No hay archivos eliminados de tu usuario en la Papelera de reciclaje.",
                )
            } else {
                (
                    "No hay archivos en esta ubicación o tipo",
                    "Cambia la ubicación o el tipo de archivo, o vuelve a analizar la Papelera de reciclaje.",
                )
            };
            card = card.child(w::empty_state("⟲", title, description, false));
        } else {
            card = card.child(div().flex().flex_col().children(visible.into_iter().map(
                |(index, item)| {
                    let selectable =
                        phase == RecoveryPhase::Results && RecoveryState::is_selectable(item);
                    let mut row = div()
                        .id(SharedString::from(format!("rec-row-{index}")))
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_4()
                        .py(px(13.))
                        .border_b_1()
                        .border_color(rgb(t::BORDER))
                        .on_click(cx.listener(
                            move |this: &mut PulcroApp,
                                  _: &ClickEvent,
                                  _: &mut Window,
                                  cx| {
                                this.recovery_toggle_file(index, cx);
                            },
                        ));
                    if selectable {
                        row = row.cursor_pointer().hover(|s| s.bg(rgb(t::SUBTLE)));
                    }

                    let selector: AnyElement = match &item.status {
                        RecoveryItemStatus::Restored { .. } => div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(18.))
                            .rounded_md()
                            .bg(rgb(t::GREEN_SOFT))
                            .text_color(rgb(t::GREEN))
                            .text_size(px(11.))
                            .font_weight(FontWeight::BOLD)
                            .child("✓")
                            .into_any_element(),
                        RecoveryItemStatus::Failed(_) => div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(18.))
                            .rounded_md()
                            .bg(rgb(t::RED_SOFT))
                            .text_color(rgb(t::RED))
                            .text_size(px(11.))
                            .font_weight(FontWeight::BOLD)
                            .child("!")
                            .into_any_element(),
                        RecoveryItemStatus::Pending if !item.available => div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(18.))
                            .rounded_md()
                            .border_1()
                            .border_color(rgb(t::BORDER))
                            .bg(rgb(t::SUBTLE))
                            .text_color(rgb(t::TEXT_FAINT))
                            .text_size(px(11.))
                            .font_weight(FontWeight::BOLD)
                            .child("–")
                            .into_any_element(),
                        RecoveryItemStatus::Pending => {
                            w::checkbox(item.checked, t::ACCENT).into_any_element()
                        }
                    };

                    let extra_line: AnyElement = match &item.status {
                        RecoveryItemStatus::Restored { destination } => div()
                            .text_size(px(11.))
                            .text_color(rgb(t::GREEN))
                            .truncate()
                            .child(format!("Restaurado en: {destination}"))
                            .into_any_element(),
                        RecoveryItemStatus::Failed(error) => div()
                            .text_size(px(11.))
                            .text_color(rgb(t::RED))
                            .child(format!("Error: {error}"))
                            .into_any_element(),
                        RecoveryItemStatus::Pending if !item.available => div()
                            .text_size(px(11.))
                            .text_color(rgb(t::AMBER))
                            .child("Los datos ($R) ya no están en la Papelera de reciclaje")
                            .into_any_element(),
                        RecoveryItemStatus::Pending => div().into_any_element(),
                    };

                    let (tag_label, tag_color, tag_soft) = match &item.status {
                        RecoveryItemStatus::Restored { .. } => {
                            ("Restaurado", t::GREEN, t::GREEN_SOFT)
                        }
                        RecoveryItemStatus::Failed(_) => ("Error", t::RED, t::RED_SOFT),
                        RecoveryItemStatus::Pending if !item.available => {
                            ("Sin datos", t::AMBER, t::AMBER_SOFT)
                        }
                        RecoveryItemStatus::Pending => ("Recuperable", t::BLUE, t::BLUE_SOFT),
                    };

                    row.child(selector)
                        .child(w::icon_chip(
                            item.kind.icon(),
                            item.kind.color(),
                            item.kind.soft_color(),
                            32.0,
                        ))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap(px(1.))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(if item.available
                                            || matches!(
                                                item.status,
                                                RecoveryItemStatus::Restored { .. }
                                                    | RecoveryItemStatus::Failed(_)
                                            ) {
                                            t::TEXT
                                        } else {
                                            t::TEXT_MUTED
                                        }))
                                        .truncate()
                                        .child(item.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(rgb(t::TEXT_MUTED))
                                        .truncate()
                                        .child(item.original_path.clone()),
                                )
                                .child(extra_line),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_none()
                                .items_end()
                                .gap(px(1.))
                                .w(px(140.))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(t::TEXT))
                                        .child(fmt_bytes(item.size)),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(rgb(t::TEXT_FAINT))
                                        .child(
                                            item.deleted_at
                                                .clone()
                                                .unwrap_or_else(|| "No disponible".to_string()),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .justify_end()
                                .w(px(108.))
                                .child(w::tag(tag_label, tag_color, tag_soft)),
                        )
                        .into_any_element()
                },
            )));
        }
        Some(card.into_any_element())
    } else {
        None
    };

    let mut col = page_col().child(config_card).child(status_card);
    if let Some(card) = results_card {
        col = col.child(card);
    }
    col.child(
        div()
            .text_size(px(11.))
            .text_color(rgb(t::TEXT_FAINT))
            .child(
                "Recuperación real sobre la Papelera de reciclaje de tu usuario en unidades locales. \
                 Los archivos eliminados permanentemente (Mayús+Supr, otros programas o Limpieza \
                 personalizada) no se pueden recuperar desde esta página: requieren herramientas \
                 forenses con administrador. La app no analiza sectores del disco ni pide administrador.",
            ),
    )
    .into_any_element()
}
