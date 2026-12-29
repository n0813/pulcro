//! Desfragmentador: inventario real de unidades locales en solo lectura y
//! acceso a «Optimizar unidades» de Windows.

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, SharedString,
    StatefulInteractiveElement, Window, div, px, rgb,
};

use crate::app::PulcroApp;
use crate::model::{fmt_bytes, fmt_num, StoragePhase, Volume, VolumeKind};
use crate::pages::page_col;
use crate::theme as t;
use crate::widgets as w;

fn volume_visual(kind: VolumeKind) -> (&'static str, u32, u32) {
    match kind {
        VolumeKind::Ssd => ("⚡", t::TEAL, t::TEAL_SOFT),
        VolumeKind::Hdd => ("▦", t::BLUE, t::BLUE_SOFT),
        VolumeKind::Removable => ("◈", t::VIOLET, t::VIOLET_SOFT),
        VolumeKind::Optical => ("◎", t::AMBER, t::AMBER_SOFT),
        VolumeKind::Unknown => ("◇", t::TEXT_MUTED, 0xEEF1F4),
    }
}

fn stat_row(label: &'static str, value: String, value_color: u32) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .py(px(7.))
        .border_b_1()
        .border_color(rgb(t::BORDER))
        .child(
            div()
                .text_size(px(12.))
                .text_color(rgb(t::TEXT_MUTED))
                .child(label),
        )
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(value_color))
                .child(value),
        )
        .into_any_element()
}

fn banner(text: String, fg: u32, bg: u32) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap_3()
        .w_full()
        .px(px(16.))
        .py(px(11.))
        .rounded_lg()
        .border_1()
        .border_color(rgb(fg))
        .bg(rgb(bg))
        .child(
            div()
                .flex_none()
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(fg))
                .child("⚠"),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.))
                .text_color(rgb(fg))
                .child(text),
        )
        .into_any_element()
}

fn trim_status(volume: &Volume) -> (&'static str, u32) {
    match volume.trim_enabled {
        Some(true) => ("Compatible", t::GREEN),
        Some(false) => ("No compatible", t::AMBER),
        None => ("No disponible", t::TEXT_MUTED),
    }
}

pub fn render(app: &PulcroApp, cx: &mut Context<PulcroApp>) -> AnyElement {
    let defrag = &app.data.defrag;
    let phase = defrag.phase;
    let loading = phase == StoragePhase::Loading;
    let loaded = defrag.loaded;
    let total_count = defrag.volumes.len();

    let subtitle = if loading {
        "Analizando unidades locales reales…".to_string()
    } else if !loaded && defrag.last_error.is_some() {
        "No se pudo completar el análisis de unidades locales".to_string()
    } else if !loaded {
        "Sin analizar. Pulsa «Actualizar» para enumerar las unidades locales reales.".to_string()
    } else {
        format!(
            "{} {} reales · inventario de solo lectura",
            fmt_num(total_count),
            if total_count == 1 {
                "unidad local"
            } else {
                "unidades locales"
            }
        )
    };

    let header_card = w::card()
        .flex()
        .items_center()
        .justify_between()
        .gap_6()
        .p_6()
        .child(
            div()
                .flex()
                .items_center()
                .gap_4()
                .min_w_0()
                .child(w::icon_chip("▦", t::BLUE, t::BLUE_SOFT, 48.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(17.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(t::TEXT))
                                .child("Desfragmentador de discos"),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(t::TEXT_MUTED))
                                .child(subtitle),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(t::TEXT_FAINT))
                                .child("Solo lectura: la app no desfragmenta, no ejecuta TRIM ni analiza fragmentación; no usa administrador/UAC."),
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
                    "defrag-refresh",
                    if loading { "Analizando…" } else { "Actualizar" },
                    !loading,
                    cx.listener(
                        |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                            this.storage_refresh(cx);
                        },
                    ),
                ))
                .child(w::btn_secondary(
                    "defrag-export",
                    "Exportar informe CSV",
                    loaded && !loading,
                    cx.listener(
                        |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                            this.storage_export(cx);
                        },
                    ),
                ))
                .child(w::btn_primary(
                    "defrag-open-optimize",
                    "Abrir Optimizar unidades",
                    !loading,
                    cx.listener(
                        |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                            this.storage_open_optimize_drives(cx);
                        },
                    ),
                )),
        );

    let mut page = page_col().child(header_card);

    if let Some(error) = defrag.last_error.as_deref() {
        page = page.child(banner(
            format!(
                "Error al analizar las unidades locales: {error}.{}",
                if loaded {
                    " Se conservan las últimas unidades válidas."
                } else {
                    ""
                }
            ),
            t::RED,
            t::RED_SOFT,
        ));
    }

    if let Some(path) = defrag.report_path.as_deref() {
        page = page.child(banner(
            format!("Informe exportado: {path}"),
            t::GREEN,
            0xECFDF5,
        ));
    }

    if loaded {
        if let Some(scanned) = defrag.scanned_at.as_deref() {
            page = page.child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(t::TEXT_FAINT))
                    .child(format!(
                        "Último análisis real: {scanned} · informe CSV en %LOCALAPPDATA%\\Pulcro\\storage-reports"
                    )),
            );
        }
    }

    if loading {
        page = page.child(
            w::card().child(
                div().p_6().child(w::empty_state(
                    "▦",
                    "Analizando unidades locales…",
                    "Leyendo capacidad, espacio libre, tipo de medio, bus y compatibilidad TRIM con APIs de solo lectura de Windows.",
                    true,
                )),
            ),
        );
    } else if !loaded {
        page = page.child(
            w::card().child(
                div().p_6().child(w::empty_state(
                    "▦",
                    "Sin analizar",
                    "Pulsa «Actualizar» para enumerar las unidades fijas, extraíbles y ópticas con medio presente.",
                    true,
                )),
            ),
        );
    } else if defrag.volumes.is_empty() {
        page = page.child(
            w::card().child(
                div().p_6().child(w::empty_state(
                    "▦",
                    "Sin unidades locales",
                    "Windows no devolvió unidades fijas, extraíbles u ópticas con medio presente en este análisis.",
                    true,
                )),
            ),
        );
    } else {
        let selected = defrag.selected.min(defrag.volumes.len() - 1);

        let cards = div().flex().gap_4().children(defrag.volumes.iter().enumerate().map(
            |(i, v)| {
                let is_selected = i == selected;
                let (icon, fg, bg) = volume_visual(v.kind);
                let label = v.label.as_deref().unwrap_or("Sin etiqueta");
                let mut card = div()
                    .id(SharedString::from(format!("defrag-volume-{}", v.id)))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap_3()
                    .p_5()
                    .bg(rgb(t::CARD))
                    .rounded_xl()
                    .border_2()
                    .shadow_sm()
                    .cursor_pointer()
                    .on_click(cx.listener(
                        move |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                            this.defrag_select(i, cx);
                        },
                    ));
                card = if is_selected {
                    card.border_color(rgb(t::ACCENT))
                } else {
                    card.border_color(rgb(t::BORDER))
                        .hover(|s| s.border_color(rgb(t::BORDER_STRONG)))
                };

                card.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(w::icon_chip(icon, fg, bg, 38.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap(px(1.))
                                .child(
                                    div()
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(t::TEXT))
                                        .truncate()
                                        .child(format!("{} · {}", v.letter, label)),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(rgb(t::TEXT_MUTED))
                                        .child(v.kind_label()),
                                ),
                        )
                        .when(is_selected, |s| {
                            s.child(w::tag("Seleccionada", t::ACCENT, t::ACCENT_SOFT))
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(rgb(t::TEXT_MUTED))
                                        .child("Espacio usado"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(t::TEXT))
                                        .child(format!("{:.1} %", v.used_ratio() * 100.0)),
                                ),
                        )
                        .child(w::progress_bar(v.used_ratio(), fg))
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(t::TEXT_MUTED))
                                .child(format!(
                                    "{} libres de {} · {} usados",
                                    fmt_bytes(v.free_bytes),
                                    fmt_bytes(v.total_bytes),
                                    fmt_bytes(v.used_bytes)
                                )),
                        ),
                )
                .into_any_element()
            },
        ));

        let volume = &defrag.volumes[selected];
        let (icon, fg, bg) = volume_visual(volume.kind);
        let label = volume.label.as_deref().unwrap_or("Sin etiqueta");
        let fs = volume.fs.as_deref().unwrap_or("No disponible");
        let bus = volume.bus.as_deref().unwrap_or("No disponible");
        let (trim_text, trim_color) = trim_status(volume);

        let detail_panel = w::card()
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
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
                                    .child(format!("Unidad {} · {}", volume.letter, label)),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(t::TEXT_MUTED))
                                    .child(format!("{} · {}", volume.kind_label(), fs)),
                            ),
                    ),
            )
            .child(w::hline())
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_6()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(stat_row(
                                "Capacidad total",
                                fmt_bytes(volume.total_bytes),
                                t::TEXT,
                            ))
                            .child(stat_row(
                                "Espacio usado",
                                format!(
                                    "{} ({:.1} %)",
                                    fmt_bytes(volume.used_bytes),
                                    volume.used_ratio() * 100.0
                                ),
                                t::TEXT,
                            ))
                            .child(stat_row(
                                "Espacio libre",
                                fmt_bytes(volume.free_bytes),
                                t::GREEN,
                            ))
                            .child(stat_row(
                                "Sistema de archivos",
                                fs.to_string(),
                                t::TEXT,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(stat_row(
                                "Tipo de unidad",
                                volume.kind_label().to_string(),
                                t::TEXT,
                            ))
                            .child(stat_row("Bus", bus.to_string(), t::TEXT))
                            .child(stat_row(
                                "Compatibilidad TRIM",
                                trim_text.to_string(),
                                trim_color,
                            ))
                            .child(stat_row(
                                "Raíz",
                                volume.root.clone(),
                                t::TEXT,
                            )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_3()
                    .p_4()
                    .rounded_lg()
                    .bg(rgb(t::SUBTLE))
                    .child(w::icon_chip("i", t::TEXT_MUTED, 0xE7EBF0, 28.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .text_size(px(12.))
                            .text_color(rgb(t::TEXT_MUTED))
                            .child("Analizar, desfragmentar u optimizar con TRIM se realiza desde «Optimizar unidades» de Windows y puede requerir permisos de administrador.")
                            .child("Esta aplicación solo enumera las unidades locales en modo lectura y no muestra porcentajes de fragmentación ni mapas de bloques porque Windows no los expone sin administrador."),
                    ),
            );

        page = page.child(cards).child(detail_panel);
    }

    page.child(
        div()
            .text_size(px(11.))
            .text_color(rgb(t::TEXT_FAINT))
            .child("Solo lectura: la app consulta propiedades reales de las unidades locales y abre «Optimizar unidades» de Windows; nunca desfragmenta, ejecuta TRIM ni eleva privilegios."),
    )
    .into_any_element()
}
