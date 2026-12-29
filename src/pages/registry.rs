//! Registry cleaner: real read-only HKCU scan, mandatory .reg backup and whitelisted fixes.

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, SharedString,
    StatefulInteractiveElement, Window, div, px, rgb,
};

use crate::app::PulcroApp;
use crate::model::*;
use crate::pages::page_col;
use crate::registry_engine;
use crate::theme as t;
use crate::widgets as w;

fn unique_rule_categories() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for rule in registry_engine::all_rules() {
        if !out.contains(&rule.category) {
            out.push(rule.category);
        }
    }
    out
}

pub fn render(app: &PulcroApp, cx: &mut Context<PulcroApp>) -> AnyElement {
    let reg = &app.data.registry;
    let phase = reg.phase;
    let busy = matches!(phase, RegistryPhase::Scanning | RegistryPhase::Fixing);
    let total = reg.issues.len();
    let pending = reg.pending_count();
    let selected = reg.selected_count();
    let fixed = total.saturating_sub(pending);
    let backup_enabled = app.data.settings.registry_backup;
    let has_failed = reg.issues.iter().any(|i| i.error().is_some());
    let has_outcomes = reg.issues.iter().any(|i| i.outcome.is_some());
    let has_fatal = phase == RegistryPhase::Done
        && reg.last_error.is_some()
        && reg.backup_path.is_none()
        && !has_outcomes;
    let canceled_done = phase == RegistryPhase::Done
        && reg.backup_path.is_some()
        && reg.last_error.is_some()
        && !has_failed
        && pending > 0;
    let partial = has_failed || canceled_done;

    // ---- status card -------------------------------------------------------
    let (icon, fg, bg, title, subtitle): (&'static str, u32, u32, String, String) = if has_fatal {
        (
            "⚠",
            t::RED,
            t::RED_SOFT,
            "Error al preparar la corrección".to_string(),
            format!(
                "No se modificó el registro: {}",
                reg.last_error
                    .as_deref()
                    .unwrap_or("falló la copia de seguridad")
            ),
        )
    } else if partial {
        (
            "⚠",
            t::AMBER,
            t::AMBER_SOFT,
            if canceled_done {
                "Corrección incompleta".to_string()
            } else {
                "Corrección parcial".to_string()
            },
            format!(
                "Se corrigieron {} problemas; quedan {} pendientes. Revisa los errores/incidencias y vuelve a analizar o reintenta.",
                fmt_num(fixed),
                fmt_num(pending)
            ),
        )
    } else {
        match phase {
            RegistryPhase::Idle => (
                "▤",
                t::BLUE,
                t::BLUE_SOFT,
                "Listo para analizar el registro".to_string(),
                format!(
                    "Se revisarán {} áreas reales de HKCU (sin administrador).",
                    unique_rule_categories().len()
                ),
            ),
            RegistryPhase::Scanning => (
                "▤",
                t::BLUE,
                t::BLUE_SOFT,
                format!("Analizando el registro… {}%", reg.progress),
                "Revisando claves reales de usuario (HKEY_CURRENT_USER). Puedes cancelar en cualquier momento."
                    .to_string(),
            ),
            RegistryPhase::Ready => {
                if total == 0 {
                    (
                        "✓",
                        t::GREEN,
                        t::GREEN_SOFT,
                        "El registro está limpio".to_string(),
                        "No se encontraron referencias obsoletas en las 4 áreas de HKCU."
                            .to_string(),
                    )
                } else {
                    (
                        "▤",
                        t::BLUE,
                        t::BLUE_SOFT,
                        "Análisis completado".to_string(),
                        format!(
                            "{} problemas encontrados · {} seleccionados para corregir{}",
                            fmt_num(total),
                            fmt_num(selected),
                            if let Some(err) = &reg.last_error {
                                format!(" · aviso de lectura: {err}")
                            } else {
                                String::new()
                            }
                        ),
                    )
                }
            }
            RegistryPhase::Fixing => (
                "▤",
                t::BLUE,
                t::BLUE_SOFT,
                format!("Corrigiendo el registro… {}%", reg.progress),
                "Creando copia de seguridad .reg y aplicando correcciones reales en HKCU."
                    .to_string(),
            ),
            RegistryPhase::Done => {
                if pending == 0 {
                    (
                        "✓",
                        t::GREEN,
                        t::GREEN_SOFT,
                        "Registro corregido".to_string(),
                        format!(
                            "Se corrigieron {} problemas. No quedan incidencias pendientes.",
                            fmt_num(fixed)
                        ),
                    )
                } else {
                    (
                        "✓",
                        t::GREEN,
                        t::GREEN_SOFT,
                        "Corrección completada".to_string(),
                        format!(
                            "Se corrigieron {} problemas. Quedan {} entradas sin corregir.",
                            fmt_num(fixed),
                            fmt_num(pending)
                        ),
                    )
                }
            }
        }
    };

    let mut actions = div().flex().flex_none().items_center().gap_2();
    match phase {
        RegistryPhase::Idle => {
            actions = actions.child(w::btn_primary(
                "reg-scan",
                "Analizar registro",
                true,
                cx.listener(
                    |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                        this.registry_scan(cx);
                    },
                ),
            ));
        }
        RegistryPhase::Scanning => {
            actions = actions
                .child(w::btn_primary(
                    "reg-scan",
                    format!("Analizando… {}%", reg.progress),
                    false,
                    cx.listener(
                        |_: &mut PulcroApp, _: &ClickEvent, _: &mut Window, _| {},
                    ),
                ))
                .child(w::btn_secondary(
                    "reg-cancel",
                    "Cancelar",
                    true,
                    cx.listener(
                        |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                            this.registry_cancel(cx);
                        },
                    ),
                ));
        }
        RegistryPhase::Fixing => {
            actions = actions
                .child(w::btn_primary(
                    "reg-fix",
                    format!("Corrigiendo… {}%", reg.progress),
                    false,
                    cx.listener(
                        |_: &mut PulcroApp, _: &ClickEvent, _: &mut Window, _| {},
                    ),
                ))
                .child(w::btn_secondary(
                    "reg-cancel",
                    "Cancelar",
                    true,
                    cx.listener(
                        |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                            this.registry_cancel(cx);
                        },
                    ),
                ));
        }
        RegistryPhase::Ready | RegistryPhase::Done => {
            if pending > 0 {
                actions = actions.child(w::btn_primary(
                    "reg-fix",
                    format!("Corregir seleccionados ({})", fmt_num(selected)),
                    selected > 0 && backup_enabled,
                    cx.listener(
                        |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                            this.registry_request_fix(cx);
                        },
                    ),
                ));
            }
            actions = actions.child(w::btn_secondary(
                "reg-rescan",
                "Analizar de nuevo",
                !busy,
                cx.listener(
                    |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                        this.registry_scan(cx);
                    },
                ),
            ));
        }
    }

    let mut status_card = w::card().flex().flex_col().gap_3().p_5().child(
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
        let color = if phase == RegistryPhase::Fixing {
            t::GREEN
        } else {
            t::BLUE
        };
        status_card = status_card.child(w::progress_bar(reg.progress as f32 / 100.0, color));
    }
    if let Some(path) = &reg.backup_path {
        status_card = status_card.child(
            div()
                .text_size(px(11.))
                .text_color(rgb(t::TEXT_MUTED))
                .child(format!("Copia de seguridad: {path}")),
        );
    }
    if matches!(phase, RegistryPhase::Ready | RegistryPhase::Done)
        && pending > 0
        && !backup_enabled
    {
        status_card = status_card.child(
            div()
                .text_size(px(12.))
                .text_color(rgb(t::AMBER))
                .child("Activa «Copia de seguridad del registro» en Configuración para poder corregir."),
        );
    }

    // ---- body --------------------------------------------------------------
    let body: AnyElement = match phase {
        RegistryPhase::Idle => {
            let categories = unique_rule_categories();
            let mut tags_row = div().flex().flex_wrap().justify_center().gap_2();
            for cat in &categories {
                tags_row = tags_row.child(w::tag(*cat, t::TEXT_MUTED, 0xEEF1F4));
            }
            w::card()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .p_6()
                .child(w::empty_state(
                    "▤",
                    "Comprueba el registro real de tu usuario",
                    "Se analizan solo claves HKCU (sin administrador). Antes de corregir se exporta una copia .reg obligatoria; si falla, no se borra nada.",
                    false,
                ))
                .child(tags_row)
                .into_any_element()
        }
        RegistryPhase::Scanning => w::card()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap_4()
            .px_8()
            .py(px(44.))
            .child(
                div()
                    .text_size(px(42.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(t::BLUE))
                    .child(format!("{}%", reg.progress)),
            )
            .child(
                div()
                    .w(px(420.))
                    .max_w_full()
                    .child(w::progress_bar(reg.progress as f32 / 100.0, t::BLUE)),
            )
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(t::TEXT))
                    .child("Revisando claves reales de HKCU"),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(t::TEXT_MUTED))
                    .child("Solo lectura · sin administrador · el registro no se modifica en este paso"),
            )
            .into_any_element(),
        RegistryPhase::Ready | RegistryPhase::Fixing | RegistryPhase::Done => {
            if total == 0 {
                w::card()
                    .flex()
                    .flex_col()
                    .items_center()
                    .p_6()
                    .child(w::empty_state(
                        "✓",
                        "El registro está limpio",
                        "No se encontraron referencias obsoletas en HKCU. Vuelve a analizar cuando instales o desinstales programas.",
                        true,
                    ))
                    .into_any_element()
            } else {
                let can_toggle = matches!(phase, RegistryPhase::Ready | RegistryPhase::Done)
                    && pending > 0
                    && !busy;
                let all_checked = reg.all_checked();

                let mut list = w::card().flex().flex_col().overflow_hidden();

                let mut header = div()
                    .id("reg-toggle-all")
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
                                    .text_color(rgb(t::TEXT))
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
                                "{} de {} pendientes seleccionados{}",
                                fmt_num(selected),
                                fmt_num(pending),
                                if fixed > 0 {
                                    format!(" · {} corregidos", fmt_num(fixed))
                                } else {
                                    String::new()
                                }
                            )),
                    );
                if can_toggle {
                    header = header
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(0xEFF2F6)))
                        .on_click(cx.listener(
                            |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                                this.registry_toggle_all(cx);
                            },
                        ));
                }
                list = list.child(header);

                list = list.child(div().flex().flex_col().children(
                    reg.issues.iter().enumerate().map(|(idx, issue)| {
                        let fixed_issue = issue.is_fixed();
                        let error = issue.error().map(|s| s.to_string());
                        let clickable = can_toggle && !fixed_issue;
                        let location = match &issue.target {
                            RegistryTarget::Key => format!("HKCU\\{}", issue.key_path),
                            RegistryTarget::Value { name } => {
                                format!("HKCU\\{}\\{}", issue.key_path, name)
                            }
                        };
                        let mut row = div()
                            .id(SharedString::from(format!("reg-row-{idx}")))
                            .flex()
                            .items_center()
                            .gap_3()
                            .px_4()
                            .py(px(10.))
                            .border_b_1()
                            .border_color(rgb(t::BORDER))
                            .on_click(cx.listener(
                                move |this: &mut PulcroApp,
                                      _: &ClickEvent,
                                      _: &mut Window,
                                      cx| {
                                    this.registry_toggle(idx, cx);
                                },
                            ));
                        if clickable {
                            row = row.cursor_pointer().hover(|s| s.bg(rgb(t::SUBTLE)));
                        }

                        let mut info = div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.));

                        info = info.child(
                            div()
                                .font_family("Consolas")
                                .text_size(px(12.))
                                .text_color(rgb(t::TEXT))
                                .truncate()
                                .child(location),
                        );
                        info = info.child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(t::TEXT_MUTED))
                                .child(issue.problem.clone()),
                        );
                        if let Some(warning) = issue.warning {
                            info = info.child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(t::AMBER))
                                    .child(format!("⚠ {warning}")),
                            );
                        }
                        if let Some(err) = &error {
                            info = info.child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(t::RED))
                                    .child(format!("Error: {err}")),
                            );
                        }

                        let right = div()
                            .flex()
                            .flex_none()
                            .flex_col()
                            .items_end()
                            .gap_1()
                            .when(fixed_issue, |col| {
                                col.child(w::tag("Corregido", t::GREEN, t::GREEN_SOFT))
                            })
                            .when(error.is_some(), |col| {
                                col.child(w::tag("Error", t::RED, t::RED_SOFT))
                            })
                            .child(w::tag(issue.category, t::BLUE, t::BLUE_SOFT));

                        row.child(w::checkbox(
                            fixed_issue || issue.checked,
                            if fixed_issue { t::GREEN } else { t::ACCENT },
                        ))
                        .child(info)
                        .child(right)
                        .into_any_element()
                    }),
                ));
                list.into_any_element()
            }
        }
    };

    page_col().child(status_card).child(body).into_any_element()
}
