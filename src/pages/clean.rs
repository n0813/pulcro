//! Custom Clean: real user-level scan and permanent deletion.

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

const CAT_COLORS: [(u32, u32); 6] = [
    (t::ACCENT, t::ACCENT_SOFT),
    (t::BLUE, t::BLUE_SOFT),
    (t::VIOLET, t::VIOLET_SOFT),
    (t::TEAL, t::TEAL_SOFT),
    (t::AMBER, t::AMBER_SOFT),
    (t::PINK, t::PINK_SOFT),
];

fn file_count_label(n: u32) -> String {
    if n == 1 {
        "1 archivo".to_string()
    } else {
        format!("{} archivos", fmt_num(n as usize))
    }
}

pub fn render(app: &PulcroApp, cx: &mut Context<PulcroApp>) -> AnyElement {
    let clean = &app.data.clean;
    let phase = clean.phase;
    let busy = matches!(phase, CleanPhase::Analyzing | CleanPhase::Cleaning);
    let (sel_items, sel_files, sel_bytes) = clean.selected();
    let checked_count = clean.checked_count();
    let remaining_items = clean.remaining_items();
    let has_scanned = clean.has_scanned();
    let failed_files = clean.total_failed_files();
    let scan_errors: u32 = clean
        .categories
        .iter()
        .flat_map(|c| c.items.iter())
        .map(|i| i.scan.scan_errors)
        .sum();
    let total_items: usize = clean.categories.iter().map(|c| c.items.len()).sum();

    let partial = failed_files > 0 || (phase == CleanPhase::Done && remaining_items > 0);
    let clean_done =
        phase == CleanPhase::Done && remaining_items == 0 && failed_files == 0;
    let scan_empty_idle = has_scanned
        && remaining_items == 0
        && failed_files == 0
        && scan_errors == 0
        && phase == CleanPhase::Idle;
    let scan_error_idle = has_scanned
        && remaining_items == 0
        && failed_files == 0
        && scan_errors > 0
        && phase == CleanPhase::Idle;
    let all_clean = clean_done || scan_empty_idle;

    // ---- status / action card ---------------------------------------------
    let (icon, fg, bg, title, subtitle): (&'static str, u32, u32, String, String) = if partial {
        if failed_files > 0 {
            (
                "⚠",
                t::AMBER,
                t::AMBER_SOFT,
                "Limpieza parcial".to_string(),
                format!(
                    "Se liberaron {} en {} archivos; {} fallidos. Revisa los elementos con error y vuelve a analizar para reintentar.",
                    fmt_bytes(clean.last_freed),
                    fmt_num(clean.last_files as usize),
                    fmt_num(failed_files as usize)
                ),
            )
        } else {
            (
                "⚠",
                t::AMBER,
                t::AMBER_SOFT,
                "Limpieza incompleta".to_string(),
                format!(
                    "Limpieza cancelada o interrumpida: quedan archivos pendientes. Se liberaron {} en {} archivos. Vuelve a analizar para continuar.",
                    fmt_bytes(clean.last_freed),
                    fmt_num(clean.last_files as usize)
                ),
            )
        }
    } else if clean_done {
        (
            "✓",
            t::GREEN,
            t::GREEN_SOFT,
            "Todo limpio".to_string(),
            if scan_errors > 0 {
                format!(
                    "Limpieza completada: no quedan elementos pendientes. Hubo {} errores de acceso durante el análisis.",
                    fmt_num(scan_errors as usize)
                )
            } else {
                "Limpieza completada: no quedan elementos pendientes del último análisis.".to_string()
            },
        )
    } else if scan_empty_idle {
        (
            "✓",
            t::GREEN,
            t::GREEN_SOFT,
            "Sin elementos que limpiar".to_string(),
            "El análisis no encontró archivos pendientes en la selección marcada.".to_string(),
        )
    } else if scan_error_idle {
        (
            "⚠",
            t::AMBER,
            t::AMBER_SOFT,
            "Análisis con errores".to_string(),
            format!(
                "No se encontraron archivos pendientes con acceso correcto, pero hubo {} errores de acceso. Revisa los elementos con error o vuelve a analizar.",
                fmt_num(scan_errors as usize)
            ),
        )
    } else {
        match phase {
            CleanPhase::Idle => (
                "✦",
                t::ACCENT,
                t::ACCENT_SOFT,
                "Listo para analizar".to_string(),
                if checked_count == 0 {
                    "Selecciona al menos un elemento para analizar.".to_string()
                } else {
                    format!(
                        "{} elementos marcados. Pulsa «Analizar» para calcular el espacio real que se puede liberar.",
                        fmt_num(checked_count)
                    )
                },
            ),
            CleanPhase::Analyzing => (
                "✦",
                t::ACCENT,
                t::ACCENT_SOFT,
                format!("Analizando archivos… {}%", clean.progress),
                "Buscando archivos reales en las reglas seleccionadas. Puedes cancelar en cualquier momento."
                    .to_string(),
            ),
            CleanPhase::Ready => (
                "✦",
                t::ACCENT,
                t::ACCENT_SOFT,
                "Análisis completado".to_string(),
                format!(
                    "{} elementos con archivos · {} archivos · {} listos para eliminar.{}",
                    fmt_num(sel_items),
                    fmt_num(sel_files as usize),
                    fmt_bytes(sel_bytes),
                    if scan_errors > 0 {
                        format!(
                            " {} errores de escaneo en elementos marcados.",
                            fmt_num(scan_errors as usize)
                        )
                    } else {
                        String::new()
                    }
                ),
            ),
            CleanPhase::Cleaning => (
                "✦",
                t::ACCENT,
                t::ACCENT_SOFT,
                format!("Limpiando… {}%", clean.progress),
                "Eliminando archivos reales seleccionados. Esta acción no se puede deshacer."
                    .to_string(),
            ),
            CleanPhase::Done => (
                "✓",
                t::GREEN,
                t::GREEN_SOFT,
                "Limpieza completada".to_string(),
                format!(
                    "Se liberaron {} en {} archivos.",
                    fmt_bytes(clean.last_freed),
                    fmt_num(clean.last_files as usize)
                ),
            ),
        }
    };

    let analyze_label = if phase == CleanPhase::Done {
        "Analizar de nuevo"
    } else {
        "Analizar"
    };
    let clean_label = if phase == CleanPhase::Cleaning {
        "Limpiando…".to_string()
    } else {
        "Ejecutar limpieza".to_string()
    };
    let can_analyze = !busy && !all_clean && checked_count > 0;
    let can_clean = phase == CleanPhase::Ready && !busy && sel_items > 0;

    let mut actions = div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .child(w::btn_secondary(
            "clean-analyze",
            analyze_label,
            can_analyze,
            cx.listener(
                |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                    this.clean_analyze(cx);
                },
            ),
        ))
        .child(w::btn_primary(
            "clean-run",
            clean_label,
            can_clean,
            cx.listener(
                |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                    this.clean_request_run(cx);
                },
            ),
        ));
    if busy {
        actions = actions.child(w::btn_secondary(
            "clean-cancel",
            "Cancelar",
            true,
            cx.listener(
                |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                    this.clean_cancel(cx);
                },
            ),
        ));
    }

    let mut action_card = w::card().flex().flex_col().gap_3().p_5().child(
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
                    .child(w::icon_chip(icon, fg, bg, 42.0))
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
                                    .text_size(px(13.))
                                    .text_color(rgb(t::TEXT_MUTED))
                                    .child(subtitle),
                            ),
                    ),
            )
            .child(actions),
    );
    if busy {
        action_card = action_card.child(w::progress_bar(clean.progress as f32 / 100.0, t::ACCENT));
    }

    // ---- categories card (left) -------------------------------------------
    let all_selected =
        total_items > 0 && clean.categories.iter().flat_map(|c| c.items.iter()).all(|i| i.checked);

    let cats_card = w::card()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(340.))
        .gap_1()
        .p_4()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px_1()
                .pb_2()
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(t::TEXT))
                        .child("Categorías"),
                )
                .child(w::btn_small_ghost(
                    "clean-toggle-all",
                    if all_selected {
                        "Quitar todo"
                    } else {
                        "Seleccionar todo"
                    },
                    !busy && total_items > 0,
                    cx.listener(
                        |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                            this.clean_toggle_all(cx);
                        },
                    ),
                )),
        )
        .children(clean.categories.iter().enumerate().map(|(ci, cat)| {
            let active = clean.selected == ci;
            let checked = clean.category_all_checked(ci);
            let remaining = clean.category_remaining(ci);
            let checked_bytes = clean.category_checked_bytes(ci);
            let checked_items = cat.items.iter().filter(|i| i.checked).count();
            let scanned_count = cat.items.iter().filter(|i| i.scan.scanned).count();
            let pending_items = clean.category_remaining_items(ci);
            let cleared = scanned_count > 0 && pending_items == 0;
            let (cfg, cbg) = CAT_COLORS[ci % CAT_COLORS.len()];

            let mut row = div()
                .id(SharedString::from(format!("clean-cat-{ci}")))
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py(px(9.))
                .rounded_lg()
                .border_1()
                .cursor_pointer()
                .on_click(cx.listener(
                    move |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                        this.clean_select_category(ci, cx);
                    },
                ));
            if active {
                row = row.bg(rgb(t::SUBTLE)).border_color(rgb(t::BORDER_STRONG));
            } else {
                row = row
                    .border_color(rgb(t::CARD))
                    .hover(|s| s.bg(rgb(t::SUBTLE)));
            }

            row.child(
                div()
                    .id(SharedString::from(format!("clean-cat-check-{ci}")))
                    .flex_none()
                    .cursor_pointer()
                    .on_click(cx.listener(
                        move |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                            this.clean_toggle_category(ci, cx);
                        },
                    ))
                    .child(w::checkbox(checked, t::ACCENT)),
            )
                .child(w::icon_chip(cat.icon, cfg, cbg, 28.0))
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
                                .text_color(rgb(t::TEXT))
                                .truncate()
                                .child(cat.name),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(if cleared { t::GREEN } else { t::TEXT_MUTED }))
                                .child(if cleared {
                                    "Limpio".to_string()
                                } else {
                                    format!(
                                        "{} de {} seleccionados",
                                        fmt_num(checked_items),
                                        fmt_num(cat.items.len())
                                    )
                                }),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .items_end()
                        .gap(px(1.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(if remaining > 0 {
                                    t::TEXT
                                } else {
                                    t::TEXT_FAINT
                                }))
                                .child(if scanned_count == 0 {
                                    "Sin analizar".to_string()
                                } else {
                                    fmt_bytes(remaining)
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(t::TEXT_FAINT))
                                .child(if scanned_count == 0 {
                                    format!(
                                        "{} de {} marcados",
                                        fmt_num(checked_items),
                                        fmt_num(cat.items.len())
                                    )
                                } else if pending_items > 0 {
                                    format!(
                                        "{} pend. · {}",
                                        fmt_num(pending_items),
                                        fmt_bytes(checked_bytes)
                                    )
                                } else {
                                    "Sin pendientes".to_string()
                                }),
                        ),
                )
                .into_any_element()
        }));

    // ---- detail card (right) ----------------------------------------------
    let cat_ci = clean.selected.min(clean.categories.len().saturating_sub(1));
    let cat = &clean.categories[cat_ci];
    let (cfg, cbg) = CAT_COLORS[cat_ci % CAT_COLORS.len()];
    let cat_all_checked = clean.category_all_checked(cat_ci);

    let detail_card = w::card()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap_1()
        .p_5()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .pb_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .min_w_0()
                        .child(w::icon_chip(cat.icon, cfg, cbg, 36.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(1.))
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(16.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(t::TEXT))
                                        .child(cat.name),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(rgb(t::TEXT_MUTED))
                                        .child(cat.description),
                                ),
                        ),
                )
                .child(w::btn_small_secondary(
                    format!("clean-cat-all-{cat_ci}"),
                    if cat_all_checked {
                        "Quitar todo"
                    } else {
                        "Seleccionar todo"
                    },
                    !busy && !cat.items.is_empty(),
                    cx.listener(
                        move |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                            this.clean_toggle_category(cat_ci, cx);
                        },
                    ),
                )),
        )
        .child(w::hline())
        .children(cat.items.iter().enumerate().map(|(ii, it)| {
            let cleaned = it.is_cleaned();
            let pending = it.is_pending();
            let scanned = it.scan.scanned;
            let failed = it.outcome.as_ref().map(|o| o.failed_files).unwrap_or(0);
            let deleted = it.outcome.as_ref().map(|o| o.deleted_files).unwrap_or(0);
            let freed = it.outcome.as_ref().map(|o| o.freed_bytes).unwrap_or(0);

            let mut row = div()
                .id(SharedString::from(format!("clean-item-{cat_ci}-{ii}")))
                .flex()
                .items_center()
                .gap_3()
                .px_2()
                .py(px(10.))
                .border_b_1()
                .border_color(rgb(t::BORDER))
                .on_click(cx.listener(
                    move |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                        this.clean_toggle_item(cat_ci, ii, cx);
                    },
                ));
            if !busy {
                row = row.cursor_pointer().hover(|s| s.bg(rgb(t::SUBTLE)));
            }

            let mut name = div()
                .text_size(px(13.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(if cleaned { t::TEXT_FAINT } else { t::TEXT }))
                .child(it.name);
            if cleaned {
                name = name.line_through();
            }

            let mut info = div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(1.))
                .child(name)
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(t::TEXT_MUTED))
                        .child(it.hint),
                );
            if let Some(warning) = it.warning {
                info = info.child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(t::AMBER))
                        .child(format!("⚠ {warning}")),
                );
            }
            if scanned && it.scan.scan_errors > 0 {
                if let Some(err) = &it.scan.last_error {
                    info = info.child(
                        div()
                            .text_size(px(10.))
                            .text_color(rgb(t::RED))
                            .max_w(px(360.))
                            .truncate()
                            .child(format!(
                                "Error de análisis ({}): {err}",
                                it.scan.scan_errors
                            )),
                    );
                }
            }
            if failed > 0 {
                if let Some(err) = it.outcome.as_ref().and_then(|o| o.last_error.as_ref()) {
                    info = info.child(
                        div()
                            .text_size(px(10.))
                            .text_color(rgb(t::RED))
                            .max_w(px(360.))
                            .truncate()
                            .child(format!("Error al eliminar: {err}")),
                    );
                }
            }

            let mut right = div()
                .flex()
                .flex_col()
                .flex_none()
                .items_end()
                .gap(px(2.));

            if !scanned {
                right = right.child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(t::TEXT_FAINT))
                        .child("Sin analizar"),
                );
            } else if cleaned {
                right = right
                    .child(w::tag("Limpiado", t::GREEN, t::GREEN_SOFT))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(t::TEXT_FAINT))
                            .child(format!(
                                "{} · {}",
                                file_count_label(deleted),
                                fmt_bytes(freed)
                            )),
                    );
            } else if failed > 0 {
                right = right
                    .child(w::tag(
                        format!("{} fallidos", fmt_num(failed as usize)),
                        t::RED,
                        t::RED_SOFT,
                    ))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(t::TEXT_MUTED))
                            .child(format!(
                                "{} eliminados · {}",
                                fmt_num(deleted as usize),
                                fmt_bytes(freed)
                            )),
                    );
            } else if pending {
                right = right
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(t::TEXT))
                            .child(fmt_bytes(it.remaining_bytes())),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(t::TEXT_FAINT))
                            .child(file_count_label(it.remaining_files())),
                    );
            } else if it.scan.scan_errors > 0 {
                right = right
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(t::AMBER))
                            .child("Error de análisis"),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(t::TEXT_FAINT))
                            .child(format!(
                                "{} errores",
                                fmt_num(it.scan.scan_errors as usize)
                            )),
                    );
            } else {
                right = right
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(t::TEXT_FAINT))
                            .child("0 B"),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(t::TEXT_FAINT))
                            .child("Sin resultados"),
                    );
            }

            row.child(w::checkbox(it.checked, t::ACCENT))
                .child(info)
                .child(right)
                .into_any_element()
        }));

    let main_row = div()
        .w_full()
        .flex()
        .gap_5()
        .items_start()
        .child(cats_card)
        .child(detail_card);

    page_col()
        .child(action_card)
        .child(main_row)
        .into_any_element()
}
