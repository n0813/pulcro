//! Dashboard (health check): overall score, pending tasks and quick actions.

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

fn soft_for_score(score: u8) -> u32 {
    if score >= 85 {
        t::GREEN_SOFT
    } else if score >= 60 {
        t::AMBER_SOFT
    } else {
        t::RED_SOFT
    }
}

fn activity_visual(kind: ActivityKind) -> (&'static str, u32, u32) {
    match kind {
        ActivityKind::Clean => ("✦", t::ACCENT, t::ACCENT_SOFT),
        ActivityKind::Registry => ("▤", t::BLUE, t::BLUE_SOFT),
        ActivityKind::Performance => ("⚡", t::AMBER, t::AMBER_SOFT),
        ActivityKind::Drivers => ("⚙", t::VIOLET, t::VIOLET_SOFT),
        ActivityKind::Software => ("↻", t::TEAL, t::TEAL_SOFT),
        ActivityKind::Defrag => ("▦", t::BLUE, t::BLUE_SOFT),
        ActivityKind::Recovery => ("⟲", t::GREEN, t::GREEN_SOFT),
        ActivityKind::Speccy => ("▣", t::VIOLET, t::VIOLET_SOFT),
    }
}

fn stat_tile(
    id: &'static str,
    icon: &'static str,
    fg: u32,
    bg: u32,
    value: String,
    label: &'static str,
    sub: String,
    target: Page,
    cx: &mut Context<PulcroApp>,
) -> AnyElement {
    div()
        .id(id)
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap_2()
        .p_5()
        .bg(rgb(t::CARD))
        .rounded_xl()
        .border_1()
        .border_color(rgb(t::BORDER))
        .shadow_sm()
        .cursor_pointer()
        .hover(|s| s.border_color(rgb(t::BORDER_STRONG)).shadow_md())
        .on_click(cx.listener(
            move |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                this.navigate(target, cx);
            },
        ))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(w::icon_chip(icon, fg, bg, 34.0))
                .child(
                    div()
                        .text_size(px(15.))
                        .text_color(rgb(t::TEXT_FAINT))
                        .child("→"),
                ),
        )
        .child(
            div()
                .text_size(px(24.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(t::TEXT))
                .whitespace_nowrap()
                .child(value),
        )
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(t::TEXT))
                .child(label),
        )
        .child(
            div()
                .text_size(px(11.))
                .text_color(rgb(t::TEXT_MUTED))
                .child(sub),
        )
        .into_any_element()
}

fn quick_action(
    id: &'static str,
    icon: &'static str,
    fg: u32,
    bg: u32,
    title: &'static str,
    desc: &'static str,
    target: Page,
    cx: &mut Context<PulcroApp>,
) -> AnyElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_3()
        .px_3()
        .py(px(9.))
        .rounded_lg()
        .cursor_pointer()
        .hover(|s| s.bg(rgb(t::SUBTLE)))
        .on_click(cx.listener(
            move |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                this.navigate(target, cx);
            },
        ))
        .child(w::icon_chip(icon, fg, bg, 34.0))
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
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(t::TEXT_MUTED))
                        .child(desc),
                ),
        )
        .child(
            div()
                .text_size(px(14.))
                .text_color(rgb(t::TEXT_FAINT))
                .child("→"),
        )
        .into_any_element()
}

pub fn render(app: &PulcroApp, cx: &mut Context<PulcroApp>) -> AnyElement {
    let data = &app.data;
    let score = data.health_score();
    let score_color = AppData::health_color(score);
    let score_soft = soft_for_score(score);
    let advice = data.pending_advice();
    let show_advice = data.settings.dashboard_show_advice;

    // ---- Row 1: health ring + storage ------------------------------------
    let advice_section = if !show_advice {
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(w::icon_chip("▤", t::TEXT_MUTED, t::SUBTLE, 22.0))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(rgb(t::TEXT_MUTED))
                    .child("Recomendaciones ocultas desde Configuración."),
            )
            .into_any_element()
    } else if advice.is_empty() {
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(w::icon_chip("✓", t::GREEN, t::GREEN_SOFT, 22.0))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(rgb(t::TEXT_MUTED))
                    .child("No hay tareas pendientes. Tu equipo está optimizado."),
            )
            .into_any_element()
    } else {
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .children(advice.iter().take(3).map(|(text, page)| {
                let page = *page;
                div()
                    .id(SharedString::from(format!("dash-advice-{page:?}")))
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(t::SUBTLE)))
                    .on_click(cx.listener(
                        move |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                            this.navigate(page, cx);
                        },
                    ))
                    .child(w::dot(t::AMBER, 6.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.))
                            .text_color(rgb(t::TEXT))
                            .child(text.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(t::TEXT_FAINT))
                            .child("→"),
                    )
            }))
            .into_any_element()
    };

    let health_card = w::card()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap(px(26.))
        .p_6()
        .child(w::ring_gauge(score, 150.0, score_color, 0xE7EBF0))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(18.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(t::TEXT))
                                .child("Salud del equipo"),
                        )
                        .child(w::tag(AppData::health_label(score), score_color, score_soft)),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(rgb(t::TEXT_MUTED))
                        .child(if !show_advice {
                            "Recomendaciones ocultas desde Configuración. Puedes activarlas de nuevo cuando quieras."
                        } else if advice.is_empty() {
                            "Todo en orden. Vuelve a revisar el equipo cuando quieras."
                        } else {
                            "Estas son las tareas que más mejorarían el rendimiento y la privacidad:"
                        }),
                )
                .child(advice_section)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .pt_1()
                        .child(w::btn_primary(
                            "dash-review",
                            if advice.is_empty() { "Ir a limpieza" } else { "Revisar y optimizar" },
                            true,
                            cx.listener(|this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                                let target = this
                                    .data
                                    .pending_advice()
                                    .first()
                                    .map(|(_, p)| *p)
                                    .unwrap_or(Page::Clean);
                                this.navigate(target, cx);
                            }),
                        ))
                        .child(w::btn_secondary(
                            "dash-scan-all",
                            "Analizar limpieza",
                            true,
                            cx.listener(|this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                                this.navigate(Page::Clean, cx);
                                this.clean_analyze(cx);
                            }),
                        )),
                ),
        );

    let mut storage_card = w::card()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(350.))
        .gap_3()
        .p_6()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(t::TEXT))
                        .child("Almacenamiento"),
                )
                .child(if data.defrag.loaded {
                    w::tag(
                        format!("{} unidades", data.defrag.volumes.len()),
                        t::TEXT_MUTED,
                        0xEEF1F4,
                    )
                } else {
                    w::tag("Sin analizar", t::TEXT_MUTED, 0xEEF1F4)
                }),
        );

    if data.defrag.loaded && !data.defrag.volumes.is_empty() {
        storage_card = storage_card.child(div().flex().flex_col().gap_3().children(
            data.defrag.volumes.iter().enumerate().map(|(i, v)| {
                let color = match v.kind {
                    VolumeKind::Ssd => t::TEAL,
                    VolumeKind::Hdd => t::BLUE,
                    VolumeKind::Removable => t::VIOLET,
                    VolumeKind::Optical => t::AMBER,
                    VolumeKind::Unknown => t::TEXT_MUTED,
                };
                let kind_icon = match v.kind {
                    VolumeKind::Ssd => "⚡",
                    VolumeKind::Hdd => "▦",
                    VolumeKind::Removable => "◈",
                    VolumeKind::Optical => "◎",
                    VolumeKind::Unknown => "◇",
                };
                let label = v.label.as_deref().unwrap_or("Sin etiqueta");
                div()
                    .id(SharedString::from(format!("dash-drive-{}", v.letter)))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .rounded_md()
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(t::SUBTLE)))
                    .on_click(cx.listener(
                        move |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                            this.data.defrag.selected = i;
                            this.navigate(Page::Defrag, cx);
                        },
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_size(px(11.))
                                            .text_color(rgb(color))
                                            .child(kind_icon),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(rgb(t::TEXT))
                                            .truncate()
                                            .child(format!("{} · {}", v.letter, label)),
                                    ),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(t::TEXT))
                                    .child(format!("{:.1} %", v.used_ratio() * 100.0)),
                            ),
                    )
                    .child(w::progress_bar(v.used_ratio(), color))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(t::TEXT_MUTED))
                            .child(format!(
                                "{} libres de {} · {}",
                                fmt_bytes(v.free_bytes),
                                fmt_bytes(v.total_bytes),
                                v.kind_label()
                            )),
                    )
            }),
        ));
    } else {
        let title = if data.defrag.loaded {
            "Sin unidades locales"
        } else if data.defrag.phase == StoragePhase::Loading {
            "Cargando unidades reales…"
        } else {
            "Sin analizar"
        };
        let message = if data.defrag.loaded {
            "Windows no devolvió unidades locales en el último análisis. Abre Desfragmentador para volver a analizar."
        } else {
            "Abre Desfragmentador para enumerar las unidades locales reales en solo lectura."
        };
        storage_card = storage_card.child(
            div()
                .id("dash-storage-open")
                .flex()
                .flex_col()
                .gap_2()
                .p_4()
                .rounded_lg()
                .bg(rgb(t::SUBTLE))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(0xE7EBF0)))
                .on_click(cx.listener(
                    |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                        this.navigate(Page::Defrag, cx);
                    },
                ))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(t::TEXT))
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(t::TEXT_MUTED))
                        .child(message),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(t::ACCENT))
                        .child("Abrir Desfragmentador →"),
                ),
        );
    }

    storage_card = storage_card.child(
        div()
            .text_size(px(11.))
            .text_color(rgb(t::TEXT_FAINT))
            .child("Solo lectura · analizar y optimizar se hace desde Optimizar unidades de Windows"),
    );

    let row1 = div()
        .w_full()
        .flex()
        .gap_5()
        .items_stretch()
        .child(health_card)
        .child(storage_card);

    // ---- Row 2: stat tiles ------------------------------------------------
    let junk = data.junk_bytes();
    let registry_n = data.registry_remaining();
    let driver_updates = data.drivers.update_count();
    let software_updates = data.software.update_count();
    let updates_subtitle = match (data.drivers.loaded, data.software.loaded) {
        (false, false) => "Controladores y programas sin analizar".to_string(),
        (true, false) => format!(
            "{} controladores · programas sin analizar",
            driver_updates
        ),
        (false, true) => format!(
            "controladores sin analizar · {} programas (winget)",
            software_updates
        ),
        (true, true) => match (
            data.drivers.checked_at.is_some(),
            data.software.checked_at.is_some(),
        ) {
            (true, true) => format!(
                "{} controladores (WU) · {} programas (winget)",
                driver_updates, software_updates
            ),
            (true, false) => format!(
                "{} controladores · programas sin consultar winget",
                driver_updates
            ),
            (false, true) => format!(
                "controladores sin consultar WU · {} programas (winget)",
                software_updates
            ),
            (false, false) => "Sin consultar actualizaciones".to_string(),
        },
    };

    let row2 = div()
        .w_full()
        .flex()
        .gap_4()
        .child(stat_tile(
            "dash-tile-clean",
            "✦",
            t::ACCENT,
            t::ACCENT_SOFT,
            fmt_bytes(junk),
            "Archivos basura",
            if data.clean.has_scanned() {
                format!(
                    "{} elementos en {} categorías",
                    fmt_num(data.clean.remaining_items()),
                    data.clean.categories.len()
                )
            } else {
                "Sin analizar · limpia archivos reales".to_string()
            },
            Page::Clean,
            cx,
        ))
        .child(stat_tile(
            "dash-tile-registry",
            "▤",
            t::BLUE,
            t::BLUE_SOFT,
            fmt_num(registry_n),
            "Problemas de registro",
            if registry_n > 0 {
                "Pendientes de corregir · HKCU".to_string()
            } else if data.registry.phase == RegistryPhase::Idle && data.registry.issues.is_empty() {
                "Sin analizar · real en HKCU".to_string()
            } else {
                "El registro está limpio".to_string()
            },
            Page::Registry,
            cx,
        ))
        .child(stat_tile(
            "dash-tile-perf",
            "⚡",
            t::AMBER,
            t::AMBER_SOFT,
            fmt_num(data.perf.enabled_startup()),
            "Programas de inicio activos",
            if data.perf.loaded {
                format!(
                    "{} entradas reales detectadas · {} planes de energía",
                    fmt_num(data.perf.startup.len()),
                    fmt_num(data.perf.power_schemes.len())
                )
            } else {
                "Sin cargar · abre Rendimiento".to_string()
            },
            Page::Performance,
            cx,
        ))
        .child(stat_tile(
            "dash-tile-updates",
            "↻",
            t::VIOLET,
            t::VIOLET_SOFT,
            format!("{}", driver_updates + software_updates),
            "Actualizaciones pendientes",
            updates_subtitle,
            Page::Drivers,
            cx,
        ));

    // ---- Row 3: quick actions + recent activity ---------------------------
    let quick_card = w::card()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap_1()
        .p_5()
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(t::TEXT))
                .pb_1()
                .child("Acciones rápidas"),
        )
        .child(quick_action(
            "dash-qa-clean",
            "✦",
            t::ACCENT,
            t::ACCENT_SOFT,
            "Análisis personalizado",
            "Elige qué archivos basura y rastros eliminar",
            Page::Clean,
            cx,
        ))
        .child(quick_action(
            "dash-qa-registry",
            "▤",
            t::BLUE,
            t::BLUE_SOFT,
            "Limpiar el registro",
            "Revisa y corrige entradas obsoletas o inválidas",
            Page::Registry,
            cx,
        ))
        .child(quick_action(
            "dash-qa-perf",
            "⚡",
            t::AMBER,
            t::AMBER_SOFT,
            "Ajustar rendimiento",
            "Inicio, segundo plano y plan de energía reales",
            Page::Performance,
            cx,
        ))
        .child(quick_action(
            "dash-qa-software",
            "↻",
            t::TEAL,
            t::TEAL_SOFT,
            "Software instalado",
            "Inventario real y actualizaciones detectadas con winget",
            Page::Software,
            cx,
        ));

    let activity_card = w::card()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(350.))
        .gap_3()
        .p_5()
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(t::TEXT))
                .child("Actividad reciente"),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_3()
                .children(data.activity.iter().take(5).map(|entry| {
                    let (icon, fg, bg) = activity_visual(entry.kind);
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(w::icon_chip(icon, fg, bg, 30.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap(px(1.))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(t::TEXT))
                                        .child(entry.text.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(rgb(t::TEXT_FAINT))
                                        .child(entry.when),
                                ),
                        )
                })),
        );

    let row3 = if data.settings.dashboard_show_activity {
        div()
            .w_full()
            .flex()
            .gap_5()
            .items_stretch()
            .child(quick_card)
            .child(activity_card)
    } else {
        div().w_full().flex().child(quick_card)
    };

    page_col()
        .child(row1)
        .child(row2)
        .child(row3)
        .child(
            div()
                .text_size(px(11.))
                .text_color(rgb(t::TEXT_FAINT))
                .child("Todos los módulos usan datos reales de tu usuario en solo lectura o con acciones explícitas; Pulcro es software libre y funciona en local sin cuentas ni claves."),
        )
        .into_any_element()
}
