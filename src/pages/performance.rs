//! Performance page: real startup entries, UWP background permissions and power schemes.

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

pub fn render(app: &PulcroApp, cx: &mut Context<PulcroApp>) -> AnyElement {
    let perf = &app.data.perf;
    let loading = perf.loading;
    let loaded = perf.loaded;
    let active_startup = perf.enabled_startup();
    let total_startup = perf.startup.len();
    let allowed_bg = perf.allowed_background();
    let total_bg = perf.background.len();
    let total_power = perf.power_schemes.len();

    // ---- summary card ------------------------------------------------------
    let summary_subtitle = if loading {
        "Cargando estado real de Windows…".to_string()
    } else if !loaded {
        "Sin estado cargado. Pulsa «Actualizar» para leer Windows.".to_string()
    } else {
        format!(
            "{} programas de inicio activos · {} de {} apps permitidas · {} planes de energía",
            fmt_num(active_startup),
            fmt_num(allowed_bg),
            fmt_num(total_bg),
            fmt_num(total_power)
        )
    };

    let summary_card = w::card()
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
                .child(w::icon_chip("⚡", t::AMBER, t::AMBER_SOFT, 48.0))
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
                                .child("Rendimiento real"),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(t::TEXT_MUTED))
                                .child(summary_subtitle),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(t::TEXT_FAINT))
                                .child("Cambios de usuario (HKCU / carpeta Startup propia) y plan de energía; sin administrador."),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_6()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_end()
                        .gap(px(1.))
                        .child(
                            div()
                                .text_size(px(32.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(t::TEXT))
                                .child(if loaded {
                                    fmt_num(active_startup)
                                } else {
                                    "—".to_string()
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(t::TEXT_MUTED))
                                .child("Inicios activos"),
                        ),
                )
                .child(w::btn_secondary(
                    "perf-refresh",
                    if loading { "Cargando…" } else { "Actualizar" },
                    !loading,
                    cx.listener(
                        |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                            this.perf_refresh(cx);
                        },
                    ),
                )),
        );

    // ---- tabs ---------------------------------------------------------------
    let tabs: [(PerfTab, String); 3] = [
        (PerfTab::Startup, format!("Programas de inicio · {}", fmt_num(total_startup))),
        (PerfTab::Background, format!("Segundo plano · {}", fmt_num(total_bg))),
        (PerfTab::Power, format!("Plan de energía · {}", fmt_num(total_power))),
    ];
    let tabs_row = div()
        .flex()
        .items_center()
        .gap_2()
        .children(tabs.into_iter().map(|(tab, label)| {
            let active = perf.tab == tab;
            let mut el = div()
                .id(SharedString::from(format!("perf-tab-{tab:?}")))
                .px_4()
                .py(px(9.))
                .rounded_lg()
                .border_1()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .on_click(cx.listener(
                    move |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                        this.perf_set_tab(tab, cx);
                    },
                ))
                .child(label);
            if active {
                el = el
                    .bg(rgb(t::CARD))
                    .border_color(rgb(t::BORDER_STRONG))
                    .text_color(rgb(t::TEXT))
                    .shadow_sm();
            } else {
                el = el
                    .bg(rgb(t::CARD).alpha(0.0))
                    .border_color(rgb(t::BG))
                    .text_color(rgb(t::TEXT_MUTED))
                    .hover(|s| s.bg(rgb(t::SUBTLE)).text_color(rgb(t::TEXT)));
            }
            el.into_any_element()
        }));

    // ---- tab content --------------------------------------------------------
    let content: AnyElement = if loading {
        w::card()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .px_8()
            .py(px(44.))
            .child(
                div()
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(t::TEXT))
                    .child("Cargando estado real de Windows…"),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(t::TEXT_MUTED))
                    .child("Leyendo programas de inicio, permisos UWP de segundo plano y planes de energía."),
            )
            .into_any_element()
    } else if !loaded {
        w::card()
            .flex()
            .flex_col()
            .items_center()
            .p_6()
            .child(w::empty_state(
                "⚡",
                "Sin estado cargado",
                "Pulsa «Actualizar» para leer el estado real de inicio, segundo plano y energía de Windows.",
                false,
            ))
            .into_any_element()
    } else {
        match perf.tab {
            PerfTab::Startup => {
                let mut card = w::card().flex().flex_col().overflow_hidden();
                card = card.child(section_header(
                    "Programas de inicio",
                    "Entradas reales de HKCU/HKLM Run y carpetas Startup. Los cambios usan StartupApproved y son reversibles.",
                    Some(format!(
                        "{} activos de {}",
                        fmt_num(active_startup),
                        fmt_num(total_startup)
                    )),
                ));
                if perf.startup.is_empty() {
                    card = card.child(
                        div().p_6().child(w::empty_state(
                            "⚡",
                            "No hay programas de inicio",
                            "No se encontraron entradas en Run ni en las carpetas Startup.",
                            true,
                        )),
                    );
                } else {
                    card = card.child(div().flex().flex_col().children(
                        perf.startup.iter().enumerate().map(|(i, item)| {
                            let editable = item.editable && item.scope == StartupScope::User;
                            let (icon, fg, bg) = if item.warning.is_some() {
                                ("⚠", t::AMBER, t::AMBER_SOFT)
                            } else if editable {
                                ("◆", t::BLUE, t::BLUE_SOFT)
                            } else {
                                ("◆", t::TEXT_MUTED, 0xEEF1F4)
                            };
                            div()
                                .id(SharedString::from(item.id.clone()))
                                .flex()
                                .items_center()
                                .gap_3()
                                .px(px(20.))
                                .py(px(13.))
                                .border_b_1()
                                .border_color(rgb(t::BORDER))
                                .cursor_pointer()
                                .hover(|s| s.bg(rgb(t::SUBTLE)))
                                .on_click(cx.listener(
                                    move |this: &mut PulcroApp,
                                          _: &ClickEvent,
                                          _: &mut Window,
                                          cx| {
                                        this.perf_toggle_startup(i, cx);
                                    },
                                ))
                                .child(w::icon_chip(icon, fg, bg, 32.0))
                                .child(
                                    div()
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
                                                        .text_color(rgb(if item.enabled {
                                                            t::TEXT
                                                        } else {
                                                            t::TEXT_MUTED
                                                        }))
                                                        .truncate()
                                                        .child(item.name.clone()),
                                                )
                                                .child(if item.scope == StartupScope::User {
                                                    w::tag("Usuario", t::BLUE, t::BLUE_SOFT)
                                                } else {
                                                    w::tag(
                                                        "Solo lectura · requiere administrador",
                                                        t::TEXT_MUTED,
                                                        0xEEF1F4,
                                                    )
                                                })
                                                .child(w::tag(
                                                    match item.source {
                                                        StartupSource::RegistryRun => "Run",
                                                        StartupSource::StartupFolder => "Carpeta Startup",
                                                    },
                                                    t::TEXT_MUTED,
                                                    0xEEF1F4,
                                                )),
                                        )
                                        .child(
                                            div()
                                                .font_family("Consolas")
                                                .text_size(px(11.))
                                                .text_color(rgb(t::TEXT_MUTED))
                                                .truncate()
                                                .child(item.command.clone()),
                                        )
                                        .when(item.warning.is_some(), |col| {
                                            col.child(
                                                div()
                                                    .text_size(px(11.))
                                                    .text_color(rgb(t::AMBER))
                                                    .child(format!(
                                                        "⚠ {}",
                                                        item.warning.as_deref().unwrap_or("")
                                                    )),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_none()
                                        .flex_col()
                                        .items_end()
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(rgb(if item.enabled {
                                                    t::GREEN
                                                } else {
                                                    t::TEXT_FAINT
                                                }))
                                                .child(if item.enabled {
                                                    "Activado"
                                                } else {
                                                    "Desactivado"
                                                }),
                                        )
                                        .child(w::toggle(
                                            item.enabled,
                                            if editable { t::ACCENT } else { 0x98A2B3 },
                                        )),
                                )
                                .into_any_element()
                        }),
                    ));
                }
                card.into_any_element()
            }
            PerfTab::Background => {
                let mut card = w::card().flex().flex_col().overflow_hidden();
                card = card.child(section_header(
                    "Aplicaciones en segundo plano",
                    "Apps UWP/Store con permiso de segundo plano. No afecta a aplicaciones de escritorio tradicionales.",
                    Some(format!(
                        "{} permitidas de {}",
                        fmt_num(allowed_bg),
                        fmt_num(total_bg)
                    )),
                ));
                card = card.child(
                    div()
                        .id("perf-bg-global")
                        .flex()
                        .items_center()
                        .gap_3()
                        .px(px(20.))
                        .py(px(13.))
                        .cursor_pointer()
                        .bg(rgb(t::SUBTLE))
                        .border_b_1()
                        .border_color(rgb(t::BORDER))
                        .hover(|s| s.bg(rgb(0xEFF2F6)))
                        .on_click(cx.listener(
                            |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                                this.perf_set_global_background(cx);
                            },
                        ))
                        .child(w::icon_chip("▤", t::BLUE, t::BLUE_SOFT, 32.0))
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
                                        .child("Permitir apps en segundo plano (global)"),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(rgb(t::TEXT_MUTED))
                                        .child("Control real GlobalUserDisabled · solo apps UWP/Store"),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .flex_col()
                                .items_end()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(rgb(if perf.background_global_allowed {
                                            t::GREEN
                                        } else {
                                            t::TEXT_FAINT
                                        }))
                                        .child(if perf.background_global_allowed {
                                            "Permitido"
                                        } else {
                                            "Bloqueado"
                                        }),
                                )
                                .child(w::toggle(
                                    perf.background_global_allowed,
                                    t::GREEN,
                                )),
                        ),
                );
                if perf.background.is_empty() {
                    card = card.child(
                        div().p_6().child(w::empty_state(
                            "▤",
                            "Sin apps UWP en segundo plano",
                            "No se encontraron subclaves de paquete en BackgroundAccessApplications.",
                            true,
                        )),
                    );
                } else {
                    card = card.child(div().flex().flex_col().children(
                        perf.background.iter().enumerate().map(|(i, item)| {
                            div()
                                .id(SharedString::from(format!("perf-bg-{i}")))
                                .flex()
                                .items_center()
                                .gap_3()
                                .px(px(20.))
                                .py(px(13.))
                                .border_b_1()
                                .border_color(rgb(t::BORDER))
                                .cursor_pointer()
                                .hover(|s| s.bg(rgb(t::SUBTLE)))
                                .on_click(cx.listener(
                                    move |this: &mut PulcroApp,
                                          _: &ClickEvent,
                                          _: &mut Window,
                                          cx| {
                                        this.perf_toggle_background(i, cx);
                                    },
                                ))
                                .child(w::icon_chip(
                                    "▤",
                                    if item.allowed { t::BLUE } else { t::TEXT_MUTED },
                                    if item.allowed { t::BLUE_SOFT } else { 0xEEF1F4 },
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
                                                .text_color(rgb(if item.allowed {
                                                    t::TEXT
                                                } else {
                                                    t::TEXT_MUTED
                                                }))
                                                .truncate()
                                                .child(item.display_name.clone()),
                                        )
                                        .child(
                                            div()
                                                .font_family("Consolas")
                                                .text_size(px(11.))
                                                .text_color(rgb(t::TEXT_MUTED))
                                                .truncate()
                                                .child(item.package_family.clone()),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_none()
                                        .flex_col()
                                        .items_end()
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(rgb(if item.allowed {
                                                    t::GREEN
                                                } else {
                                                    t::TEXT_FAINT
                                                }))
                                                .child(if item.allowed {
                                                    "Permitido"
                                                } else {
                                                    "Bloqueado"
                                                }),
                                        )
                                        .child(w::toggle(item.allowed, t::GREEN)),
                                )
                                .into_any_element()
                        }),
                    ));
                }
                card.into_any_element()
            }
            PerfTab::Power => {
                let mut card = w::card().flex().flex_col().gap_4().p_5();
                let active_name = perf
                    .active_power()
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| "Sin plan activo".to_string());
                card = card.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_4()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .text_size(px(15.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(t::TEXT))
                                        .child("Planes de energía"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(rgb(t::TEXT_MUTED))
                                        .child("Planes reales instalados en Windows. Se cambia solo el plan activo; los cambios son reales y reversibles."),
                                ),
                        )
                        .child(w::tag(active_name, t::ACCENT, t::ACCENT_SOFT)),
                );
                if perf.power_schemes.is_empty() {
                    card = card.child(
                        div().p_4().child(w::empty_state(
                            "⚡",
                            "No hay planes de energía disponibles",
                            "PowerEnumerate no devolvió planes o no se pudo leer la API de energía.",
                            false,
                        )),
                    );
                } else {
                    card = card.child(
                        div().flex().flex_wrap().gap_4().children(
                            perf.power_schemes.iter().enumerate().map(|(i, scheme)| {
                                let active = scheme.active;
                                let guid = scheme.guid.clone();
                                let mut el = div()
                                    .id(SharedString::from(format!("perf-power-{i}")))
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w(px(220.))
                                    .gap_3()
                                    .p_5()
                                    .rounded_xl()
                                    .border_2()
                                    .cursor_pointer()
                                    .on_click(cx.listener(
                                        move |this: &mut PulcroApp,
                                              _: &ClickEvent,
                                              _: &mut Window,
                                              cx| {
                                            this.perf_set_power(guid.clone(), cx);
                                        },
                                    ));
                                if active {
                                    el = el
                                        .border_color(rgb(t::ACCENT))
                                        .bg(rgb(0xFFF6F6));
                                } else {
                                    el = el
                                        .border_color(rgb(t::BORDER))
                                        .bg(rgb(t::CARD))
                                        .hover(|s| {
                                            s.border_color(rgb(t::BORDER_STRONG))
                                                .bg(rgb(t::SUBTLE))
                                        });
                                }
                                el.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .flex_none()
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .size(px(18.))
                                                .rounded_full()
                                                .border_2()
                                                .border_color(rgb(if active {
                                                    t::ACCENT
                                                } else {
                                                    t::BORDER_STRONG
                                                }))
                                                .children(if active {
                                                    Some(w::dot(t::ACCENT, 8.0))
                                                } else {
                                                    None
                                                }),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(14.))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(t::TEXT))
                                                .child(scheme.name.clone()),
                                        ),
                                )
                                .child(
                                    div()
                                        .font_family("Consolas")
                                        .text_size(px(10.))
                                        .text_color(rgb(t::TEXT_FAINT))
                                        .truncate()
                                        .child(scheme.guid.clone()),
                                )
                                .when(active, |s| {
                                    s.child(w::tag("Plan activo", t::ACCENT, t::ACCENT_SOFT))
                                })
                                .into_any_element()
                            }),
                        ),
                    );
                }
                let (modern_title, modern_desc) = match perf.modern_standby {
                    Some(true) => (
                        "Modern Standby (AoAc) detectado",
                        "GetPwrCapabilities indica soporte Always On Always Connected.",
                    ),
                    Some(false) => (
                        "Modern Standby no detectado",
                        "Capacidades clásicas de suspensión o no expuestas por la API.",
                    ),
                    None => (
                        "Capacidades de energía no disponibles",
                        "No se pudo leer GetPwrCapabilities en este sistema.",
                    ),
                };
                card = card.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .p_4()
                        .rounded_lg()
                        .bg(rgb(t::SUBTLE))
                        .child(w::icon_chip("⚡", t::TEXT_MUTED, 0xE7EBF0, 30.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(1.))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(t::TEXT))
                                        .child(modern_title),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(rgb(t::TEXT_MUTED))
                                        .child(modern_desc),
                                ),
                        ),
                );
                card.into_any_element()
            }
        }
    };

    let mut page = page_col().child(summary_card).child(tabs_row);
    if let Some(err) = &perf.last_error {
        page = page.child(
            w::card()
                .flex()
                .items_center()
                .gap_3()
                .px_4()
                .py_3()
                .child(w::icon_chip("⚠", t::AMBER, t::AMBER_SOFT, 28.0))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(t::TEXT_MUTED))
                        .child(format!("Aviso de lectura real: {err}")),
                ),
        );
    }
    page.child(content).into_any_element()
}
