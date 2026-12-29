//! Driver inventory: real read-only device list + Windows Update detection.

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, SharedString, Window, div, px, rgb,
};

use crate::app::PulcroApp;
use crate::model::*;
use crate::pages::page_col;
use crate::theme as t;
use crate::widgets as w;

fn category_visual(category: &str) -> (&'static str, u32, u32) {
    match category {
        "Gráficos" => ("▣", t::VIOLET, t::VIOLET_SOFT),
        "Red" => ("◈", t::BLUE, t::BLUE_SOFT),
        "Audio" => ("♪", t::TEAL, t::TEAL_SOFT),
        "Bluetooth" => ("✧", t::BLUE, t::BLUE_SOFT),
        "Entrada" => ("▤", t::AMBER, t::AMBER_SOFT),
        "USB" => ("◆", t::GREEN, t::GREEN_SOFT),
        "Almacenamiento" => ("▦", t::TEAL, t::TEAL_SOFT),
        "Sistema" => ("⚙", t::TEXT_MUTED, 0xEEF1F4),
        "Monitor" => ("▣", t::PINK, t::PINK_SOFT),
        "Impresión" => ("▤", t::BLUE, t::BLUE_SOFT),
        "Cámara" => ("◉", t::PINK, t::PINK_SOFT),
        "Energía" => ("⚡", t::AMBER, t::AMBER_SOFT),
        "Procesador" => ("▩", t::VIOLET, t::VIOLET_SOFT),
        "Firmware" => ("◈", t::AMBER, t::AMBER_SOFT),
        _ => ("◆", t::TEXT_MUTED, 0xEEF1F4),
    }
}

fn section_header(
    title: &'static str,
    subtitle: &'static str,
    right: Option<String>,
) -> AnyElement {
    let mut row = div()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .px(px(20.))
        .py_4()
        .border_b_1()
        .border_color(rgb(t::BORDER))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .min_w_0()
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(t::TEXT))
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(t::TEXT_MUTED))
                        .child(subtitle),
                ),
        );
    if let Some(right) = right {
        row = row.child(w::tag(right, t::TEXT_MUTED, 0xEEF1F4));
    }
    row.into_any_element()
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

pub fn render(app: &PulcroApp, cx: &mut Context<PulcroApp>) -> AnyElement {
    let drivers = &app.data.drivers;
    let loading = drivers.phase == DriversPhase::Loading;
    let searching = drivers.phase == DriversPhase::SearchingUpdates;
    let loaded = drivers.loaded;
    let busy = loading || searching;
    let total = drivers.devices.len();
    let problems = drivers.problem_count();
    let update_count = drivers.update_count();

    // ---- header card -------------------------------------------------------
    let subtitle = if loading {
        "Analizando dispositivos y controladores reales…".to_string()
    } else if searching {
        "Consultando actualizaciones de controladores en Windows Update…".to_string()
    } else if !loaded && drivers.last_error.is_some() {
        "No se pudo completar el análisis real de dispositivos".to_string()
    } else if !loaded {
        "Sin analizar. Pulsa «Actualizar» para leer los dispositivos reales.".to_string()
    } else {
        format!(
            "{} dispositivos reales · {} con problemas · {} actualizaciones detectadas",
            fmt_num(total),
            fmt_num(problems),
            fmt_num(update_count)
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
                .child(w::icon_chip("⚙", t::BLUE, t::BLUE_SOFT, 48.0))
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
                                .child("Controladores del sistema"),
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
                                .child("Solo lectura: no se descargan, instalan ni desinstalan controladores."),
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
                    "drivers-refresh",
                    if loading { "Analizando…" } else { "Actualizar" },
                    !busy,
                    cx.listener(
                        |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                            this.drivers_refresh(cx);
                        },
                    ),
                ))
                .child(w::btn_primary(
                    "drivers-search-updates",
                    if searching {
                        "Buscando…"
                    } else if drivers.checked_at.is_some() {
                        "Buscar de nuevo"
                    } else {
                        "Buscar actualizaciones"
                    },
                    loaded && !busy,
                    cx.listener(
                        |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                            this.drivers_search_updates(cx);
                        },
                    ),
                )),
        );

    // ---- device list -------------------------------------------------------
    let mut list_card = w::card().flex().flex_col().overflow_hidden();
    list_card = list_card.child(section_header(
        "Dispositivos y controladores",
        "Inventario real de dispositivos presentes (SetupAPI, solo lectura).",
        if loaded {
            Some(format!(
                "{} dispositivos · {} con problemas",
                fmt_num(total),
                fmt_num(problems)
            ))
        } else {
            None
        },
    ));

    if loading {
        list_card = list_card.child(
            w::empty_state(
                "⚙",
                "Analizando dispositivos reales…",
                "Leyendo dispositivos y controladores de Windows. Esto puede tardar unos segundos.",
                true,
            )
            .into_any_element(),
        );
    } else if !loaded {
        list_card = list_card.child(
            div().p_6().child(w::empty_state(
                "⚙",
                "Sin dispositivos cargados",
                "Pulsa «Actualizar» para enumerar los dispositivos y controladores reales de Windows.",
                true,
            )),
        );
    } else if drivers.devices.is_empty() {
        list_card = list_card.child(
            div().p_6().child(w::empty_state(
                "⚙",
                "Sin dispositivos presentes",
                "Windows no devolvió dispositivos presentes en este análisis.",
                true,
            )),
        );
    } else {
        list_card = list_card.child(div().flex().flex_col().children(
            drivers.devices.iter().enumerate().map(|(i, d)| {
                let (icon, fg, bg) = category_visual(d.category);
                let matched_update = drivers
                    .updates
                    .iter()
                    .find(|u| u.matched_device.as_deref() == Some(d.id.as_str()));
                let manufacturer = d.manufacturer.as_deref().unwrap_or("No disponible");
                let date = d.date.as_deref().unwrap_or("No disponible");
                let version = d.version.as_deref().unwrap_or("No disponible");
                let provider = d.driver_provider.as_deref().unwrap_or("No disponible");
                let inf = d.inf.as_deref().unwrap_or("No disponible");

                let mut badges = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_none()
                    .child(if let Some(code) = d.problem_code {
                        w::tag(format!("Problema (código {code})"), t::RED, t::RED_SOFT)
                    } else {
                        w::tag("Correcto", t::GREEN, t::GREEN_SOFT)
                    });
                if d.update_available {
                    badges = badges.child(w::tag(
                        "Actualización disponible",
                        t::BLUE,
                        t::BLUE_SOFT,
                    ));
                }

                let mut details = div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(t::TEXT))
                                    .truncate()
                                    .child(d.name.clone()),
                            )
                            .child(badges),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(t::TEXT_MUTED))
                            .truncate()
                            .child(format!(
                                "{} · {} · {}",
                                manufacturer,
                                d.category,
                                date
                            )),
                    )
                    .child(
                        div()
                            .font_family("Consolas")
                            .text_size(px(11.))
                            .text_color(rgb(t::TEXT_MUTED))
                            .truncate()
                            .child(format!(
                                "Versión: {} · Proveedor: {} · INF: {}",
                                version, provider, inf
                            )),
                    )
                    .child(
                        div()
                            .font_family("Consolas")
                            .text_size(px(10.))
                            .text_color(rgb(t::TEXT_FAINT))
                            .truncate()
                            .child(format!(
                                "Clase: {} · ID: {}",
                                d.class_name, d.id
                            )),
                    );
                if let Some(u) = matched_update {
                    details = details.child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(t::BLUE))
                            .truncate()
                            .child(format!("Actualización disponible: {}", u.title)),
                    );
                }

                div()
                    .id(SharedString::from(format!("driver-device-{i}")))
                    .flex()
                    .items_center()
                    .gap_3()
                    .px(px(20.))
                    .py(px(13.))
                    .border_b_1()
                    .border_color(rgb(t::BORDER))
                    .child(w::icon_chip(icon, fg, bg, 36.0))
                    .child(details)
                    .into_any_element()
            }),
        ));
    }

    // ---- Windows Update updates card --------------------------------------
    let mut updates_card = w::card().flex().flex_col().overflow_hidden();
    updates_card = updates_card.child(section_header(
        "Actualizaciones de controladores en Windows Update",
        "Consulta real con Windows Update Agent (solo detección). La instalación se realiza en Windows Update y requiere administrador.",
        Some(match drivers.checked_at.as_deref() {
            Some(at) => format!("Última consulta: {at}"),
            None => "Sin consultar".to_string(),
        }),
    ));

    if searching {
        updates_card = updates_card.child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .px(px(20.))
                .py(px(18.))
                .border_b_1()
                .border_color(rgb(t::BORDER))
                .child(w::icon_chip("↻", t::VIOLET, t::VIOLET_SOFT, 32.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(t::TEXT))
                                .child("Consultando Windows Update…"),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(t::TEXT_MUTED))
                                .child("Buscando actualizaciones de controladores en línea. La interfaz sigue disponible."),
                        ),
                ),
        );
    }

    if let Some(error) = drivers.update_error.as_deref() {
        updates_card = updates_card.child(
            div().px(px(20.)).py(px(12.)).child(banner(
                format!(
                    "No se pudo consultar Windows Update: {error}.{}",
                    if drivers.checked_at.is_some() {
                        " Se conserva el último resultado correcto."
                    } else {
                        ""
                    }
                ),
                t::RED,
                t::RED_SOFT,
            )),
        );
    }

    if !searching {
        if !loaded {
            updates_card = updates_card.child(
                div().px(px(20.)).py(px(16.)).child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(t::TEXT_MUTED))
                        .child("Analiza primero los dispositivos para poder consultar Windows Update."),
                ),
            );
        } else if drivers.updates.is_empty() {
            let message = if drivers.checked_at.is_some() && drivers.update_error.is_none() {
                "Windows Update no ofrece actualizaciones de controladores para este equipo."
            } else if drivers.update_error.is_some() {
                "No hay actualizaciones disponibles de una consulta correcta anterior."
            } else {
                "Aún no se ha consultado Windows Update. Pulsa «Buscar actualizaciones»."
            };
            updates_card = updates_card.child(
                div().p_6().child(w::empty_state(
                    "↻",
                    if drivers.checked_at.is_none() {
                        "Sin consultar"
                    } else {
                        "Sin actualizaciones detectadas"
                    },
                    message,
                    true,
                )),
            );
        } else {
            updates_card = updates_card.child(div().flex().flex_col().children(
                drivers.updates.iter().enumerate().map(|(i, u)| {
                    let matched_name = u.matched_device.as_deref().and_then(|id| {
                        drivers
                            .devices
                            .iter()
                            .find(|d| d.id == id)
                            .map(|d| d.name.clone())
                    });
                    let mut meta = Vec::new();
                    if let Some(provider) = u.provider.as_deref() {
                        meta.push(provider.to_string());
                    }
                    if let Some(class) = u.driver_class.as_deref() {
                        meta.push(class.to_string());
                    }
                    if let Some(model) = u.model.as_deref() {
                        meta.push(model.to_string());
                    }
                    if let Some(date) = u.date.as_deref() {
                        meta.push(date.to_string());
                    }
                    let meta = if meta.is_empty() {
                        "Sin metadatos adicionales".to_string()
                    } else {
                        meta.join(" · ")
                    };
                    let mut hw_line = format!(
                        "Hardware ID: {}",
                        u.hardware_id.as_deref().unwrap_or("No disponible")
                    );
                    if let Some(size) = u.size_bytes {
                        hw_line.push_str(&format!(" · Descarga: {}", fmt_bytes(size)));
                    }
                    div()
                        .id(SharedString::from(format!("driver-update-{i}-{}", u.id)))
                        .flex()
                        .items_center()
                        .gap_3()
                        .px(px(20.))
                        .py(px(13.))
                        .border_b_1()
                        .border_color(rgb(t::BORDER))
                        .child(w::icon_chip("↻", t::VIOLET, t::VIOLET_SOFT, 36.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(t::TEXT))
                                        .truncate()
                                        .child(u.title.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(rgb(t::TEXT_MUTED))
                                        .truncate()
                                        .child(meta),
                                )
                                .child(
                                    div()
                                        .font_family("Consolas")
                                        .text_size(px(10.))
                                        .text_color(rgb(t::TEXT_FAINT))
                                        .truncate()
                                        .child(hw_line),
                                ),
                        )
                        .child(match matched_name {
                            Some(name) => w::tag(
                                format!("Coincide con: {name}"),
                                t::BLUE,
                                t::BLUE_SOFT,
                            ),
                            None => w::tag(
                                "Sin dispositivo asociado",
                                t::TEXT_MUTED,
                                0xEEF1F4,
                            ),
                        })
                        .into_any_element()
                }),
            ));
        }
    }

    // Export / open official tools actions (real user-level actions).
    let mut actions = div()
        .flex()
        .items_center()
        .gap_2()
        .px(px(20.))
        .py_4()
        .border_t_1()
        .border_color(rgb(t::BORDER))
        .child(w::btn_secondary(
            "drivers-export",
            "Exportar informe CSV",
            loaded && !busy,
            cx.listener(
                |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                    this.drivers_export(cx);
                },
            ),
        ))
        .child(w::btn_secondary(
            "drivers-open-windows-update",
            "Abrir Windows Update",
            true,
            cx.listener(
                |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                    this.drivers_open_windows_update(cx);
                },
            ),
        ))
        .child(w::btn_secondary(
            "drivers-open-device-manager",
            "Abrir Administrador de dispositivos",
            true,
            cx.listener(
                |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                    this.drivers_open_device_manager(cx);
                },
            ),
        ));
    actions = actions.child(
        div()
            .flex_1()
            .min_w_0()
            .text_size(px(11.))
            .text_color(rgb(t::TEXT_FAINT))
            .truncate()
            .child("Informe CSV en %LOCALAPPDATA%\\Pulcro\\driver-reports"),
    );
    updates_card = updates_card.child(actions);
    if let Some(path) = drivers.report_path.as_deref() {
        updates_card = updates_card.child(
            div()
                .w_full()
                .min_w_0()
                .px(px(20.))
                .pb(px(12.))
                .text_size(px(11.))
                .text_color(rgb(t::TEXT_MUTED))
                .child(format!("Último informe exportado: {path}")),
        );
    }

    // ---- page --------------------------------------------------------------
    let mut page = page_col()
        .child(header_card);

    if let Some(error) = drivers.last_error.as_deref() {
        page = page.child(
            banner(
                format!(
                    "Error al analizar los controladores: {error}.{}",
                    if loaded {
                        " Se conservan los últimos dispositivos válidos."
                    } else {
                        ""
                    }
                ),
                t::RED,
                t::RED_SOFT,
            ),
        );
    }

    if loaded {
        if let Some(scanned) = drivers.scanned_at.as_deref() {
            page = page.child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(t::TEXT_FAINT))
                    .child(format!(
                        "Último análisis real: {scanned} · Búsqueda en Windows Update: {}",
                        drivers
                            .checked_at
                            .as_deref()
                            .unwrap_or("sin consultar")
                    )),
            );
        }
    }

    page.child(list_card)
        .child(updates_card)
        .child(
            div()
                .text_size(px(11.))
                .text_color(rgb(t::TEXT_FAINT))
                .child("Solo lectura: la app enumera dispositivos reales y consulta Windows Update, pero no descarga, instala ni desinstala controladores. La instalación se realiza desde Windows Update o el Administrador de dispositivos y requiere administrador."),
        )
        .into_any_element()
}
