//! Software: real read-only inventory of installed programs + winget query-only updates.

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, SharedString, Window, div, px, rgb,
};

use crate::app::PulcroApp;
use crate::model::*;
use crate::pages::page_col;
use crate::theme as t;
use crate::widgets as w;

const APP_PALETTE: [(u32, u32); 6] = [
    (t::VIOLET, t::VIOLET_SOFT),
    (t::BLUE, t::BLUE_SOFT),
    (t::TEAL, t::TEAL_SOFT),
    (t::AMBER, t::AMBER_SOFT),
    (t::PINK, t::PINK_SOFT),
    (t::GREEN, t::GREEN_SOFT),
];

fn app_visual(name: &str) -> (String, u32, u32) {
    let glyph = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "▣".to_string());
    let idx = name
        .bytes()
        .fold(0usize, |acc, b| acc.wrapping_add(b as usize))
        % APP_PALETTE.len();
    (glyph, APP_PALETTE[idx].0, APP_PALETTE[idx].1)
}

fn source_label(source: SoftwareSource) -> &'static str {
    match source {
        SoftwareSource::Registry64 => "Registro (64 bits)",
        SoftwareSource::Registry32 => "Registro (32 bits)",
        SoftwareSource::User => "Registro (usuario)",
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
    let software = &app.data.software;
    let loading = software.phase == SoftwarePhase::Loading;
    let searching = software.phase == SoftwarePhase::SearchingUpdates;
    let loaded = software.loaded;
    let busy = loading || searching;
    let total = software.apps.len();
    let updates_count = software.update_count();

    // ---- header card -------------------------------------------------------
    let subtitle = if loading {
        "Analizando programas instalados reales…".to_string()
    } else if searching {
        "Consultando actualizaciones con winget…".to_string()
    } else if !loaded && software.last_error.is_some() {
        "No se pudo completar el análisis real de programas".to_string()
    } else if !loaded {
        "Sin analizar. Pulsa «Actualizar» para leer los programas instalados.".to_string()
    } else {
        format!(
            "{} programas reales · {} actualizaciones detectadas por winget",
            fmt_num(total),
            fmt_num(updates_count)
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
                .child(w::icon_chip("↻", t::VIOLET, t::VIOLET_SOFT, 48.0))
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
                                .child("Software instalado"),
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
                                .child("Solo lectura: no se instala, actualiza ni desinstala software."),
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
                    "software-refresh",
                    if loading { "Analizando…" } else { "Actualizar" },
                    !busy,
                    cx.listener(
                        |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                            this.software_refresh(cx);
                        },
                    ),
                ))
                .child(w::btn_primary(
                    "software-search-updates",
                    if searching {
                        "Buscando…"
                    } else if software.checked_at.is_some() {
                        "Buscar de nuevo"
                    } else {
                        "Buscar actualizaciones"
                    },
                    loaded && !busy,
                    cx.listener(
                        |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                            this.software_search_updates(cx);
                        },
                    ),
                )),
        );

    // ---- installed programs card -------------------------------------------
    let mut apps_card = w::card().flex().flex_col().overflow_hidden();
    apps_card = apps_card.child(section_header(
        "Programas instalados",
        "Inventario real de claves Uninstall de Windows (solo lectura).",
        if loaded {
            Some(format!("{} programas", fmt_num(total)))
        } else {
            None
        },
    ));

    if loading {
        apps_card = apps_card.child(w::empty_state(
            "↻",
            "Analizando programas instalados…",
            "Leyendo las claves Uninstall de Windows. Esto puede tardar unos segundos.",
            true,
        ));
    } else if !loaded {
        apps_card = apps_card.child(
            div().p_6().child(w::empty_state(
                "↻",
                "Sin programas cargados",
                "Pulsa «Actualizar» para leer los programas instalados reales de Windows.",
                true,
            )),
        );
    } else if software.apps.is_empty() {
        apps_card = apps_card.child(
            div().p_6().child(w::empty_state(
                "↻",
                "Sin programas detectados",
                "Windows no devolvió programas clásicos instalados en las claves Uninstall.",
                true,
            )),
        );
    } else {
        apps_card = apps_card.child(div().flex().flex_col().children(
            software.apps.iter().enumerate().map(|(i, a)| {
                let (glyph, fg, bg) = app_visual(&a.name);
                let matched_update = software
                    .updates
                    .iter()
                    .find(|u| u.matched_app.as_deref() == Some(a.id.as_str()));
                let publisher = a.publisher.as_deref().unwrap_or("No disponible");
                let version = a.version.as_deref().unwrap_or("No disponible");
                let date = a.install_date.as_deref().unwrap_or("No disponible");
                let size = a
                    .size_bytes
                    .map(fmt_bytes)
                    .unwrap_or_else(|| "No disponible".to_string());
                let location = a.install_location.as_deref().unwrap_or("No disponible");

                let mut badges = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_none()
                    .child(if a.scope == SoftwareScope::User {
                        w::tag("Usuario", t::BLUE, t::BLUE_SOFT)
                    } else {
                        w::tag("Equipo", t::TEXT_MUTED, 0xEEF1F4)
                    });
                if a.update_available {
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
                                    .child(a.name.clone()),
                            )
                            .child(badges),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(t::TEXT_MUTED))
                            .truncate()
                            .child(format!(
                                "{} · Versión: {} · Fecha: {}",
                                publisher, version, date
                            )),
                    )
                    .child(
                        div()
                            .font_family("Consolas")
                            .text_size(px(10.))
                            .text_color(rgb(t::TEXT_FAINT))
                            .truncate()
                            .child(format!(
                                "Origen: {} · Tamaño: {} · Ubicación: {}",
                                source_label(a.source),
                                size,
                                location
                            )),
                    );
                if let Some(u) = matched_update {
                    details = details.child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(t::BLUE))
                            .truncate()
                            .child(format!(
                                "Actualización: {} → {} ({})",
                                u.installed_version.as_deref().unwrap_or("No disponible"),
                                u.available_version.as_deref().unwrap_or("No disponible"),
                                u.source.as_deref().unwrap_or("winget")
                            )),
                    );
                }

                div()
                    .id(SharedString::from(format!("software-app-{i}-{}", a.id)))
                    .flex()
                    .items_center()
                    .gap_3()
                    .px(px(20.))
                    .py(px(13.))
                    .border_b_1()
                    .border_color(rgb(t::BORDER))
                    .child(w::icon_chip(glyph, fg, bg, 36.0))
                    .child(details)
                    .into_any_element()
            }),
        ));
    }

    // ---- winget updates card ----------------------------------------------
    let mut updates_card = w::card().flex().flex_col().overflow_hidden();
    updates_card = updates_card.child(section_header(
        "Actualizaciones detectadas por winget",
        "Consulta real con winget (solo detección). Actualizar o instalar se hace desde winget o Aplicaciones instaladas y puede requerir administrador.",
        Some(match software.checked_at.as_deref() {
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
                                .child("Consultando winget…"),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(t::TEXT_MUTED))
                                .child("Buscando actualizaciones disponibles en línea. La interfaz sigue disponible."),
                        ),
                ),
        );
    }

    if let Some(error) = software.update_error.as_deref() {
        updates_card = updates_card.child(
            div().px(px(20.)).py(px(12.)).child(banner(
                format!(
                    "No se pudo consultar winget: {error}.{}",
                    if software.checked_at.is_some() {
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
                        .child("Analiza primero los programas instalados para poder consultar winget."),
                ),
            );
        } else if software.updates.is_empty() {
            let (title, message) = if software.checked_at.is_some() && software.update_error.is_none() {
                (
                    "Sin actualizaciones detectadas",
                    "winget no detectó actualizaciones para los programas instalados.",
                )
            } else if software.update_error.is_some() {
                (
                    if software.checked_at.is_none() {
                        "Sin consultar"
                    } else {
                        "Sin actualizaciones detectadas"
                    },
                    "No hay actualizaciones disponibles de una consulta correcta anterior.",
                )
            } else {
                (
                    "Sin consultar",
                    "Aún no se ha consultado winget. Pulsa «Buscar actualizaciones».",
                )
            };
            updates_card = updates_card.child(
                div().p_6().child(w::empty_state("↻", title, message, true)),
            );
        } else {
            updates_card = updates_card.child(div().flex().flex_col().children(
                software.updates.iter().enumerate().map(|(i, u)| {
                    let matched_name = u.matched_app.as_deref().and_then(|id| {
                        software
                            .apps
                            .iter()
                            .find(|a| a.id == id)
                            .map(|a| a.name.clone())
                    });
                    let installed = u.installed_version.as_deref().unwrap_or("No disponible");
                    let available = u.available_version.as_deref().unwrap_or("No disponible");
                    let source = u.source.as_deref().unwrap_or("winget");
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
                                        .child(u.name.clone()),
                                )
                                .child(w::tag(source, t::TEXT_MUTED, 0xEEF1F4)),
                        )
                        .child(
                            div()
                                .font_family("Consolas")
                                .text_size(px(11.))
                                .text_color(rgb(t::TEXT_MUTED))
                                .truncate()
                                .child(format!("ID: {}", u.id)),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(t::TEXT_MUTED))
                                .truncate()
                                .child(format!(
                                    "Instalada: {} → Disponible: {}",
                                    installed, available
                                )),
                        );
                    if let Some(name) = &matched_name {
                        details = details.child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(t::BLUE))
                                .truncate()
                                .child(format!("Coincide con: {name}")),
                        );
                    }
                    div()
                        .id(SharedString::from(format!("software-update-{i}-{}", u.id)))
                        .flex()
                        .items_center()
                        .gap_3()
                        .px(px(20.))
                        .py(px(13.))
                        .border_b_1()
                        .border_color(rgb(t::BORDER))
                        .child(w::icon_chip("↻", t::VIOLET, t::VIOLET_SOFT, 36.0))
                        .child(details)
                        .child(match matched_name {
                            Some(_) => w::tag(
                                "Coincide con app instalada",
                                t::BLUE,
                                t::BLUE_SOFT,
                            ),
                            None => w::tag(
                                "Sin coincidencia en el inventario de registro",
                                t::TEXT_MUTED,
                                0xEEF1F4,
                            ),
                        })
                        .into_any_element()
                }),
            ));
        }
    }

    // Export / open Windows Installed Apps actions (real user-level actions).
    let mut actions = div()
        .flex()
        .items_center()
        .gap_2()
        .px(px(20.))
        .py_4()
        .border_t_1()
        .border_color(rgb(t::BORDER))
        .child(w::btn_secondary(
            "software-export",
            "Exportar informe CSV",
            loaded && !busy,
            cx.listener(
                |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                    this.software_export(cx);
                },
            ),
        ))
        .child(w::btn_secondary(
            "software-open-installed-apps",
            "Abrir Aplicaciones instaladas",
            true,
            cx.listener(
                |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                    this.software_open_installed_apps(cx);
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
            .child("Informe CSV en %LOCALAPPDATA%\\Pulcro\\software-reports"),
    );
    updates_card = updates_card.child(actions);
    if let Some(path) = software.report_path.as_deref() {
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
    let mut page = page_col().child(header_card);

    if let Some(error) = software.last_error.as_deref() {
        page = page.child(banner(
            format!(
                "Error al analizar el software instalado: {error}.{}",
                if loaded {
                    " Se conservan los últimos programas válidos."
                } else {
                    ""
                }
            ),
            t::RED,
            t::RED_SOFT,
        ));
    }

    if loaded {
        if let Some(scanned) = software.scanned_at.as_deref() {
            page = page.child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(t::TEXT_FAINT))
                    .child(format!(
                        "Último análisis real: {scanned} · Búsqueda con winget: {}",
                        software
                            .checked_at
                            .as_deref()
                            .unwrap_or("sin consultar")
                    )),
            );
        }
    }

    page.child(apps_card)
        .child(updates_card)
        .child(
            div()
                .text_size(px(11.))
                .text_color(rgb(t::TEXT_FAINT))
                .child("Solo lectura: la app enumera programas reales del registro y consulta winget, pero no instala, actualiza ni desinstala software. La instalación, actualización o desinstalación se realiza desde winget o Aplicaciones instaladas y puede requerir administrador."),
        )
        .into_any_element()
}
