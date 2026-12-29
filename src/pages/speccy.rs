//! Real Speccy-style live system information (read-only OS/CPU/RAM/BIOS/GPU/network/monitors).

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, Window, div, px, rgb,
};

use crate::app::PulcroApp;
use crate::model::*;
use crate::pages::page_col;
use crate::speccy_engine;
use crate::theme as t;
use crate::widgets as w;

const NA: &str = "No disponible";

fn value_text(value: Option<&str>) -> String {
    value
        .filter(|text| !text.trim().is_empty())
        .unwrap_or(NA)
        .to_string()
}

fn kv(label: &'static str, value: String) -> AnyElement {
    div()
        .flex()
        .items_start()
        .gap_3()
        .py(px(7.))
        .border_b_1()
        .border_color(rgb(t::BORDER))
        .child(
            div()
                .flex_none()
                .w(px(170.))
                .text_size(px(12.))
                .text_color(rgb(t::TEXT_MUTED))
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(t::TEXT))
                .child(value),
        )
        .into_any_element()
}

fn card_header(title: &'static str, icon: &'static str, fg: u32, bg: u32) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap_3()
        .pb_2()
        .child(w::icon_chip(icon, fg, bg, 30.0))
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(t::TEXT))
                .child(title),
        )
        .into_any_element()
}

fn spec_card(
    title: &'static str,
    icon: &'static str,
    fg: u32,
    bg: u32,
    rows: Vec<(&'static str, String)>,
) -> AnyElement {
    w::card()
        .flex()
        .flex_col()
        .gap_1()
        .p_5()
        .child(card_header(title, icon, fg, bg))
        .child(
            div()
                .flex()
                .flex_col()
                .children(rows.into_iter().map(|(label, value)| kv(label, value))),
        )
        .into_any_element()
}

fn list_card(
    title: &'static str,
    icon: &'static str,
    fg: u32,
    bg: u32,
    children: Vec<AnyElement>,
) -> AnyElement {
    w::card()
        .flex()
        .flex_col()
        .gap_3()
        .p_5()
        .child(card_header(title, icon, fg, bg))
        .children(children)
        .into_any_element()
}

fn metric_tile(
    icon: &'static str,
    fg: u32,
    bg: u32,
    label: &'static str,
    value: String,
    ratio: Option<f32>,
    bar_color: u32,
    detail: String,
) -> AnyElement {
    let mut tile = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap_3()
        .p_5()
        .bg(rgb(t::CARD))
        .rounded_xl()
        .border_1()
        .border_color(rgb(t::BORDER))
        .shadow_sm()
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(w::icon_chip(icon, fg, bg, 32.0))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(t::TEXT_MUTED))
                        .child(label),
                ),
        )
        .child(
            div()
                .text_size(px(22.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(t::TEXT))
                .child(value),
        );
    if let Some(ratio) = ratio {
        tile = tile.child(w::progress_bar(ratio.clamp(0.0, 1.0), bar_color));
    }
    tile.child(
        div()
            .text_size(px(11.))
            .text_color(rgb(t::TEXT_MUTED))
            .child(detail),
    )
    .into_any_element()
}

fn joined_optional(first: Option<&str>, second: Option<&str>) -> String {
    match (first.filter(|s| !s.trim().is_empty()), second.filter(|s| !s.trim().is_empty())) {
        (Some(a), Some(b)) => format!("{a} {b}"),
        (Some(a), None) => a.to_string(),
        (None, Some(b)) => b.to_string(),
        (None, None) => NA.to_string(),
    }
}

fn cores_text(physical: Option<u32>, logical: Option<u32>) -> String {
    match (physical, logical) {
        (Some(p), Some(l)) => format!("{p} núcleos · {l} hilos"),
        (Some(p), None) => format!("{p} núcleos"),
        (None, Some(l)) => format!("{l} hilos"),
        (None, None) => NA.to_string(),
    }
}

fn mhz_text(value: Option<u32>) -> String {
    value
        .map(|mhz| format!("{mhz} MHz"))
        .unwrap_or_else(|| NA.to_string())
}

pub fn render(app: &PulcroApp, cx: &mut Context<PulcroApp>) -> AnyElement {
    let sp = &app.data.speccy;
    let info = sp.info.as_ref();
    let loading = sp.phase == SpeccyPhase::Loading;

    // ---- header -----------------------------------------------------------------
    let hostname = info
        .and_then(|info| info.os.hostname.as_deref())
        .unwrap_or("Equipo local")
        .to_string();
    let subtitle = match info {
        Some(info) => {
            let mut parts = Vec::new();
            parts.push(value_text(info.os.name.as_deref()));
            if let Some(version) = info.os.version.as_deref() {
                parts.push(format!("versión {version}"));
            }
            if let Some(build) = info.os.build.as_deref() {
                parts.push(format!("compilación {build}"));
            }
            if let Some(arch) = info.os.architecture.as_deref() {
                parts.push(arch.to_string());
            }
            parts.join(" · ")
        }
        None if loading => "Leyendo información del sistema…".to_string(),
        None => "Información del sistema sin actualizar".to_string(),
    };

    let right_area: AnyElement = if loading {
        div()
            .flex()
            .items_center()
            .gap_3()
            .flex_none()
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(t::TEXT_MUTED))
                    .child("Leyendo información del sistema…"),
            )
            .child(w::btn_secondary(
                "speccy-refresh",
                "Actualizando…",
                false,
                cx.listener(|this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                    this.speccy_refresh(cx);
                }),
            ))
            .into_any_element()
    } else if info.is_some() {
        let refreshed = sp
            .refreshed_at
            .as_deref()
            .map(|value| format!("Última actualización: {value}"))
            .unwrap_or_else(|| "Sin actualización registrada".to_string());
        div()
            .flex()
            .items_center()
            .gap_3()
            .flex_none()
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(t::TEXT_MUTED))
                    .child(refreshed),
            )
            .child(w::btn_secondary(
                "speccy-refresh",
                "Actualizar información",
                true,
                cx.listener(|this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                    this.speccy_refresh(cx);
                }),
            ))
            .into_any_element()
    } else {
        div().into_any_element()
    };

    let header_card = w::card()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .p_6()
        .child(
            div()
                .flex()
                .items_center()
                .gap_4()
                .min_w_0()
                .child(w::icon_chip("▣", t::TEAL, t::TEAL_SOFT, 48.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(19.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(t::TEXT))
                                .child(hostname),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(t::TEXT_MUTED))
                                .child(subtitle),
                        ),
                ),
        )
        .child(right_area);

    let mut col = page_col().child(header_card);

    let Some(info) = info else {
        // ---- loading / idle without data --------------------------------------
        let (icon, fg, bg, title, description, retry) = if loading {
            (
                "⟲",
                t::TEAL,
                t::TEAL_SOFT,
                "Leyendo información del sistema…",
                "Consultando en solo lectura el sistema operativo, la CPU, la memoria, la BIOS, los gráficos, la red y los monitores.".to_string(),
                false,
            )
        } else if let Some(error) = sp.last_error.as_deref() {
            (
                "!",
                t::RED,
                t::RED_SOFT,
                "No se pudo leer la información del sistema",
                error.to_string(),
                true,
            )
        } else {
            (
                "▣",
                t::TEAL,
                t::TEAL_SOFT,
                "Información del sistema sin actualizar",
                "Pulsa Analizar para leer en vivo los datos reales del equipo en solo lectura.".to_string(),
                false,
            )
        };
        let mut card = w::card()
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
                                    .text_size(px(12.))
                                    .text_color(rgb(t::TEXT_MUTED))
                                    .child(description),
                            ),
                    ),
            );
        if !loading {
            card = card.child(w::btn_primary(
                if retry { "speccy-retry" } else { "speccy-refresh" },
                if retry { "Reintentar" } else { "Analizar" },
                true,
                cx.listener(|this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                    this.speccy_refresh(cx);
                }),
            ));
        }
        col = col.child(card);
        return col
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(t::TEXT_FAINT))
                    .child("Datos leídos en vivo de Windows en solo lectura; nunca se modifica el sistema ni se usa administrador/UAC, WMI o procesos externos."),
            )
            .into_any_element();
    };

    // ---- error banner over previous data ---------------------------------------
    if let Some(error) = sp.last_error.as_deref() {
        col = col.child(
            w::card()
                .flex()
                .items_center()
                .gap_3()
                .p_4()
                .child(w::icon_chip("!", t::RED, t::RED_SOFT, 30.0))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(t::RED))
                        .child(format!(
                            "No se pudo actualizar: {error}. Se muestran los últimos datos leídos."
                        )),
                ),
        );
    }

    // ---- summary tiles ----------------------------------------------------------
    let cpu_value = info
        .cpu
        .usage_percent
        .map(|percent| format!("{percent} %"))
        .unwrap_or_else(|| NA.to_string());
    let cpu_detail = match info.cpu.name.as_deref() {
        Some(name) => format!(
            "{name} · {}",
            cores_text(info.cpu.physical_cores, info.cpu.logical_cores)
        ),
        None => "Modelo no disponible".to_string(),
    };

    let ram_value = info
        .ram
        .usage_percent
        .map(|percent| format!("{percent} %"))
        .unwrap_or_else(|| NA.to_string());
    let ram_detail = match (info.ram.used_bytes, info.ram.total_bytes) {
        (Some(used), Some(total)) => format!("{} de {}", fmt_bytes(used), fmt_bytes(total)),
        _ => NA.to_string(),
    };

    let storage_usage = info.fixed_storage_usage();
    let (storage_value, storage_ratio, storage_detail) = match storage_usage {
        Some((used, total)) => {
            let percent = ((used as f64 / total as f64) * 100.0).round() as u8;
            (
                format!("{percent} %"),
                Some(used as f32 / total as f32),
                format!(
                    "{} usados de {} en volúmenes fijos",
                    fmt_bytes(used),
                    fmt_bytes(total)
                ),
            )
        }
        None => (
            "Sin datos".to_string(),
            None,
            if info.storage_error.is_some() {
                "No se pudieron leer las unidades locales".to_string()
            } else {
                NA.to_string()
            },
        ),
    };

    let uptime_value = info
        .os
        .uptime
        .clone()
        .unwrap_or_else(|| NA.to_string());

    let sensors = div()
        .flex()
        .gap_4()
        .child(metric_tile(
            "▣",
            t::VIOLET,
            t::VIOLET_SOFT,
            "Procesador",
            cpu_value,
            info.cpu.usage_percent.map(|percent| percent as f32 / 100.0),
            t::VIOLET,
            cpu_detail,
        ))
        .child(metric_tile(
            "▤",
            t::BLUE,
            t::BLUE_SOFT,
            "Memoria RAM",
            ram_value,
            info.ram.usage_percent.map(|percent| percent as f32 / 100.0),
            t::BLUE,
            ram_detail,
        ))
        .child(metric_tile(
            "◈",
            t::TEAL,
            t::TEAL_SOFT,
            "Almacenamiento",
            storage_value,
            storage_ratio,
            t::TEAL,
            storage_detail,
        ))
        .child(metric_tile(
            "◷",
            t::AMBER,
            t::AMBER_SOFT,
            "Tiempo encendido",
            uptime_value,
            None,
            t::AMBER,
            "Desde el último arranque de Windows".to_string(),
        ));
    col = col.child(sensors);

    // ---- OS / CPU / RAM / firmware cards ----------------------------------------
    let os_card = spec_card(
        "Sistema operativo",
        "▣",
        t::BLUE,
        t::BLUE_SOFT,
        vec![
            ("Edición", value_text(info.os.name.as_deref())),
            ("Versión", value_text(info.os.version.as_deref())),
            ("Compilación", value_text(info.os.build.as_deref())),
            ("Nombre del equipo", value_text(info.os.hostname.as_deref())),
            ("Usuario", value_text(info.os.user.as_deref())),
            ("Arquitectura", value_text(info.os.architecture.as_deref())),
            ("Fecha de instalación", value_text(info.os.installed_at.as_deref())),
            ("Tiempo encendido", value_text(info.os.uptime.as_deref())),
        ],
    );

    let cpu_card = spec_card(
        "Procesador",
        "▣",
        t::VIOLET,
        t::VIOLET_SOFT,
        vec![
            ("Modelo", value_text(info.cpu.name.as_deref())),
            ("Fabricante", value_text(info.cpu.vendor.as_deref())),
            (
                "Núcleos / hilos",
                cores_text(info.cpu.physical_cores, info.cpu.logical_cores),
            ),
            ("Frecuencia actual", mhz_text(info.cpu.current_mhz)),
            ("Frecuencia máxima", mhz_text(info.cpu.max_mhz)),
            (
                "Caché L1",
                info.cpu
                    .cache_l1_bytes
                    .map(fmt_bytes)
                    .unwrap_or_else(|| NA.to_string()),
            ),
            (
                "Caché L2",
                info.cpu
                    .cache_l2_bytes
                    .map(fmt_bytes)
                    .unwrap_or_else(|| NA.to_string()),
            ),
            (
                "Caché L3",
                info.cpu
                    .cache_l3_bytes
                    .map(fmt_bytes)
                    .unwrap_or_else(|| NA.to_string()),
            ),
            (
                "Uso actual",
                info.cpu
                    .usage_percent
                    .map(|percent| format!("{percent} %"))
                    .unwrap_or_else(|| NA.to_string()),
            ),
        ],
    );

    let ram_card = spec_card(
        "Memoria",
        "▤",
        t::BLUE,
        t::BLUE_SOFT,
        vec![
            (
                "Memoria instalada",
                info.ram
                    .installed_bytes
                    .map(fmt_bytes)
                    .unwrap_or_else(|| NA.to_string()),
            ),
            (
                "Memoria utilizable",
                info.ram
                    .total_bytes
                    .map(fmt_bytes)
                    .unwrap_or_else(|| NA.to_string()),
            ),
            (
                "En uso",
                info.ram
                    .used_bytes
                    .map(fmt_bytes)
                    .unwrap_or_else(|| NA.to_string()),
            ),
            (
                "Disponible",
                info.ram
                    .available_bytes
                    .map(fmt_bytes)
                    .unwrap_or_else(|| NA.to_string()),
            ),
            (
                "Carga",
                info.ram
                    .usage_percent
                    .map(|percent| format!("{percent} %"))
                    .unwrap_or_else(|| NA.to_string()),
            ),
        ],
    );

    let firmware = &info.firmware;
    let board_text = joined_optional(
        firmware.board_manufacturer.as_deref(),
        firmware.board_product.as_deref(),
    );
    let bios_text = joined_optional(
        firmware.bios_vendor.as_deref(),
        firmware.bios_version.as_deref(),
    );
    let firmware_card = spec_card(
        "Equipo, placa base y BIOS",
        "▣",
        t::TEAL,
        t::TEAL_SOFT,
        vec![
            (
                "Fabricante del equipo",
                value_text(firmware.system_manufacturer.as_deref()),
            ),
            ("Modelo", value_text(firmware.system_model.as_deref())),
            ("Placa base", board_text),
            ("BIOS", bios_text),
            ("Fecha de BIOS", value_text(firmware.bios_date.as_deref())),
        ],
    );

    let left_col = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap_5()
        .child(os_card)
        .child(cpu_card)
        .child(ram_card)
        .child(firmware_card);

    // ---- GPU card ---------------------------------------------------------------
    let mut gpu_body = Vec::new();
    if info.gpus.is_empty() {
        gpu_body.push(
            div()
                .text_size(px(12.))
                .text_color(rgb(t::TEXT_MUTED))
                .child("No se detectaron adaptadores gráficos.")
                .into_any_element(),
        );
    } else {
        for (index, gpu) in info.gpus.iter().enumerate() {
            let block = div()
                .flex()
                .flex_col()
                .gap_1()
                .when(index > 0, |el| el.pt_3().border_t_1().border_color(rgb(t::BORDER)))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(t::TEXT))
                        .child(gpu.name.clone()),
                )
                .child(kv("Fabricante", value_text(gpu.provider.as_deref())))
                .child(kv(
                    "Controlador",
                    value_text(gpu.driver_version.as_deref()),
                ))
                .child(kv("Fecha", value_text(gpu.driver_date.as_deref())))
                .child(kv(
                    "Memoria",
                    gpu.memory_bytes
                        .map(fmt_bytes)
                        .unwrap_or_else(|| NA.to_string()),
                ));
            gpu_body.push(block.into_any_element());
        }
    }
    let gpu_card = list_card("Gráficos", "▣", t::PINK, t::PINK_SOFT, gpu_body);

    // ---- storage card -----------------------------------------------------------
    let mut storage_body = Vec::new();
    if let Some(error) = info.storage_error.as_deref() {
        storage_body.push(
            div()
                .text_size(px(12.))
                .text_color(rgb(t::RED))
                .child(format!("No se pudieron leer las unidades: {error}"))
                .into_any_element(),
        );
    }
    if info.volumes.is_empty() {
        if info.storage_error.is_none() {
            storage_body.push(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(t::TEXT_MUTED))
                    .child("No se detectaron unidades locales.")
                    .into_any_element(),
            );
        }
    } else {
        let palette = [t::BLUE, t::VIOLET, t::TEAL, t::AMBER, t::PINK, t::GREEN];
        for (index, volume) in info.volumes.iter().enumerate() {
            let ratio = volume.used_ratio();
            let color = palette[index % palette.len()];
            let name = format!(
                "{} · {}",
                volume.letter,
                volume
                    .label
                    .as_deref()
                    .filter(|label| !label.trim().is_empty())
                    .unwrap_or("Sin etiqueta")
            );
            let fs = volume.fs.as_deref().unwrap_or(NA);
            let bus = volume.bus.as_deref().unwrap_or("Bus no disponible");
            let block = div()
                .flex()
                .flex_col()
                .gap(px(5.))
                .when(index > 0, |el| el.pt_3().border_t_1().border_color(rgb(t::BORDER)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(t::TEXT))
                                .child(name),
                        )
                        .child(w::tag(volume.kind_label(), t::BLUE, t::BLUE_SOFT)),
                )
                .child(w::progress_bar(ratio, color))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(t::TEXT_MUTED))
                                .child(format!("{fs} · {bus}")),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(t::TEXT_MUTED))
                                .child(format!(
                                    "{} usados de {} · {} libres",
                                    fmt_bytes(volume.used_bytes),
                                    fmt_bytes(volume.total_bytes),
                                    fmt_bytes(volume.free_bytes)
                                )),
                        ),
                );
            storage_body.push(block.into_any_element());
        }
    }
    let storage_card = list_card("Almacenamiento", "◈", t::TEAL, t::TEAL_SOFT, storage_body);

    // ---- network card -----------------------------------------------------------
    let mut net_body = Vec::new();
    if info.adapters.is_empty() {
        net_body.push(
            div()
                .text_size(px(12.))
                .text_color(rgb(t::TEXT_MUTED))
                .child("No se detectaron adaptadores de red.")
                .into_any_element(),
        );
    } else {
        for (index, adapter) in info.adapters.iter().enumerate() {
            let speed = adapter
                .link_speed_bps
                .and_then(speccy_engine::format_link_speed)
                .unwrap_or_else(|| NA.to_string());
            let ipv4 = if adapter.ipv4.is_empty() {
                "Sin IPv4".to_string()
            } else {
                adapter.ipv4.join(", ")
            };
            let block = div()
                .flex()
                .flex_col()
                .gap_1()
                .when(index > 0, |el| el.pt_3().border_t_1().border_color(rgb(t::BORDER)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(t::TEXT))
                                .child(adapter.name.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(w::tag(adapter.kind.label(), t::BLUE, t::BLUE_SOFT))
                                .child(if adapter.up {
                                    w::tag("Conectado", t::GREEN, t::GREEN_SOFT)
                                } else {
                                    w::tag("Desconectado", t::TEXT_MUTED, t::SUBTLE)
                                }),
                        ),
                )
                .child(kv(
                    "Descripción",
                    value_text(adapter.description.as_deref()),
                ))
                .child(kv("Estado", if adapter.up { "Conectado".to_string() } else { "Desconectado".to_string() }))
                .child(kv("Velocidad", speed))
                .child(kv("Dirección MAC", value_text(adapter.mac.as_deref())))
                .child(kv("IPv4", ipv4));
            net_body.push(block.into_any_element());
        }
    }
    let net_card = list_card("Red", "▤", t::TEAL, t::TEAL_SOFT, net_body);

    // ---- monitors card ----------------------------------------------------------
    let mut monitor_body = Vec::new();
    if info.monitors.is_empty() {
        monitor_body.push(
            div()
                .text_size(px(12.))
                .text_color(rgb(t::TEXT_MUTED))
                .child("No se detectaron monitores.")
                .into_any_element(),
        );
    } else {
        for (index, monitor) in info.monitors.iter().enumerate() {
            let refresh = monitor
                .refresh_hz
                .map(|hz| format!("{hz} Hz"))
                .unwrap_or_else(|| NA.to_string());
            let name = monitor.name.clone().unwrap_or_else(|| "Monitor sin nombre".to_string());
            let block = div()
                .flex()
                .flex_col()
                .gap_1()
                .when(index > 0, |el| el.pt_3().border_t_1().border_color(rgb(t::BORDER)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(t::TEXT))
                                .child(name),
                        )
                        .when(monitor.primary, |el| {
                            el.child(w::tag("Principal", t::BLUE, t::BLUE_SOFT))
                        }),
                )
                .child(kv(
                    "Resolución",
                    format!("{} × {}", monitor.width, monitor.height),
                ))
                .child(kv("Frecuencia", refresh));
            monitor_body.push(block.into_any_element());
        }
    }
    let monitor_card = list_card("Pantalla", "▣", t::BLUE, t::BLUE_SOFT, monitor_body);

    let right_col = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap_5()
        .child(gpu_card)
        .child(storage_card)
        .child(net_card)
        .child(monitor_card);

    let columns = div()
        .flex()
        .items_start()
        .gap_5()
        .child(left_col)
        .child(right_col);

    col.child(columns)
        .child(
            div()
                .text_size(px(11.))
                .text_color(rgb(t::TEXT_FAINT))
                .child(
                    "Datos leídos en vivo de Windows en solo lectura (registro local y APIs Win32). \
                     Temperaturas, ventiladores, salud SMART, velocidad/ranuras de RAM y periféricos \
                     de audio no están disponibles a nivel usuario sin administrador o controladores \
                     del fabricante; la app no usa administrador/UAC, WMI ni procesos externos.",
                ),
        )
        .into_any_element()
}
