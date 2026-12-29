//! Settings, dashboard preferences, application data and about page.

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, SharedString, IntoElement, StatefulInteractiveElement,
    Window, div, px, rgb,
};

use crate::app::{PulcroApp, SettingKey};
use crate::brand;
use crate::logo::logo;
use crate::pages::page_col;
use crate::theme as t;
use crate::widgets as w;

fn about_row(label: &'static str, value: String) -> AnyElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .py(px(5.))
        .child(
            div()
                .text_size(px(12.))
                .text_color(rgb(t::TEXT_MUTED))
                .child(label),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_right()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(t::TEXT))
                .child(value),
        )
        .into_any_element()
}

fn setting_row(
    title: &'static str,
    description: &'static str,
    enabled: bool,
    key: SettingKey,
    cx: &mut Context<PulcroApp>,
) -> AnyElement {
    div()
        .id(SharedString::from(format!("setting-{key:?}")))
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .px_2()
        .py(px(12.))
        .rounded_lg()
        .border_b_1()
        .border_color(rgb(t::BORDER))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(t::SUBTLE)))
        .on_click(cx.listener(move |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
            this.toggle_setting(key, cx);
        }))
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
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(t::TEXT_MUTED))
                        .child(description),
                ),
        )
        .child(w::toggle(enabled, t::ACCENT))
        .into_any_element()
}

fn preferences_card(
    title: &'static str,
    subtitle: &'static str,
    rows: Vec<AnyElement>,
) -> AnyElement {
    w::card()
        .flex()
        .flex_col()
        .p_5()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .pb_3()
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
        )
        .child(w::hline())
        .children(rows)
        .into_any_element()
}

pub fn render(app: &PulcroApp, cx: &mut Context<PulcroApp>) -> AnyElement {
    let settings = &app.data.settings;

    // ---- dashboard preferences ------------------------------------------------
    let dashboard_card = preferences_card(
        "Panel de salud",
        "Controla qué secciones se muestran en el Panel de salud. Se aplica al instante y se guarda en tu configuración local.",
        vec![
            setting_row(
                "Mostrar recomendaciones de salud",
                "Muestra la lista de tareas pendientes detectadas con datos reales en el Panel de salud.",
                settings.dashboard_show_advice,
                SettingKey::DashboardShowAdvice,
                cx,
            ),
            setting_row(
                "Mostrar actividad reciente",
                "Muestra la tarjeta de actividad en el Panel de salud; al ocultarla, las acciones rápidas ocupan todo el ancho.",
                settings.dashboard_show_activity,
                SettingKey::DashboardShowActivity,
                cx,
            ),
        ],
    );

    // ---- cleaning, registry and startup preferences ----------------------------
    let startup_card = preferences_card(
        "Limpieza, registro e inicio",
        "Preferencias reales de seguridad y arranque. Se guardan en %LOCALAPPDATA%\\Pulcro\\settings.ini.",
        vec![
            setting_row(
                "Copia de seguridad del registro",
                "Obligatoria antes de corregir HKCU: exporta una copia .reg restaurable. Si se desactiva, no se corrige el registro.",
                settings.registry_backup,
                SettingKey::RegistryBackup,
                cx,
            ),
            setting_row(
                "Analizar archivos basura al abrir",
                "Solo lectura: lanza el análisis real de Limpieza una vez tras el splash al iniciar la aplicación. No borra nada.",
                settings.auto_analyze_on_start,
                SettingKey::AutoAnalyzeOnStart,
                cx,
            ),
            setting_row(
                "Mostrar pantalla de inicio (splash) al abrir",
                "Muestra el logo y la identidad de Pulcro durante ~1,2 s al arrancar. Se aplica en el próximo inicio; PULCRO_NO_SPLASH=1 lo omite.",
                settings.show_splash,
                SettingKey::ShowSplash,
                cx,
            ),
        ],
    );

    // ---- application data card -------------------------------------------------
    let data_card = w::card()
        .flex()
        .flex_col()
        .gap_3()
        .p_5()
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(w::icon_chip("▤", t::ACCENT, t::ACCENT_SOFT, 32.0))
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(t::TEXT))
                        .child("Datos de la aplicación"),
                ),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(rgb(t::TEXT_MUTED))
                .child(format!(
                    "{} es software libre y funciona en local, sin cuentas ni claves. Limpieza personalizada y Limpiador de registro son reales de nivel usuario (HKCU; el registro con copia .reg obligatoria), Rendimiento gestiona programas de inicio, apps UWP en segundo plano y el plan de energía activo, Controladores y Software enumeran y consultan en solo lectura, Desfragmentador enumera unidades en solo lectura, Recuperación restaura archivos de la Papelera de tu usuario e Información del sistema lee datos reales en vivo. La configuración se guarda en %LOCALAPPDATA%\\Pulcro\\settings.ini y los informes/backups en %LOCALAPPDATA%\\Pulcro.",
                    brand::APP_NAME
                )),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .p_4()
                .rounded_lg()
                .bg(rgb(t::SUBTLE))
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(t::TEXT))
                        .child("Restablecer devuelve:"),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(t::TEXT_MUTED))
                        .child("· Valores y contadores iniciales"),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(t::TEXT_MUTED))
                        .child("· El historial de actividad"),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(t::TEXT_MUTED))
                        .child("· Las tareas y progresos en curso"),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(t::TEXT_MUTED))
                        .child("· Las preferencias y la configuración del panel (se guardan como valores por defecto en %LOCALAPPDATA%\\Pulcro\\settings.ini)"),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(t::TEXT_MUTED))
                        .child("· Las unidades de Desfragmentador en memoria (se vuelven a analizar al entrar)"),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(t::TEXT_MUTED))
                        .child("· Los archivos y progreso de Recuperación en memoria (la Papelera se vuelve a analizar al entrar; no deshace restauraciones ya hechas)"),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(t::TEXT_MUTED))
                        .child("· La información de Sistema en memoria (se vuelve a leer del sistema al entrar)"),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(t::AMBER))
                        .child("· No recupera archivos/claves eliminados ni revierte toggles de Rendimiento o el plan de energía ni deshace restauraciones de archivos ya realizadas; tampoco instala, actualiza ni desinstala programas, modifica controladores ni discos ni cambia ajustes del sistema"),
                ),
        )
        .child(w::btn_primary(
            "settings-reset",
            "Restablecer datos de la aplicación",
            true,
            cx.listener(|this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                this.reset_demo(cx);
            }),
        ));

    // ---- about card ------------------------------------------------------------
    let about_card = w::card()
        .flex()
        .flex_col()
        .gap_3()
        .p_5()
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(logo(48.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(t::TEXT))
                                .child(brand::APP_NAME),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(t::TEXT_MUTED))
                                .child(format!(
                                    "Versión {} · Software libre y gratuito",
                                    brand::APP_VERSION
                                )),
                        ),
                ),
        )
        .child(w::hline())
        .child(
            div()
                .flex()
                .flex_col()
                .children([
                    about_row("Interfaz", "GPUI 0.3.0 (Zed Industries)".to_string()),
                    about_row("Lenguaje", "Rust · edition 2024".to_string()),
                    about_row(
                        "Licencia",
                        "MIT · Software libre · sin cuentas ni claves".to_string(),
                    ),
                    about_row(
                        "Datos",
                        "Módulos reales en solo lectura o con acciones explícitas; configuración local en %LOCALAPPDATA%\\Pulcro".to_string(),
                    ),
                    about_row("Plataforma", "Windows x86_64".to_string()),
                ]),
        )
        .child(
            div()
                .text_size(px(11.))
                .text_color(rgb(t::TEXT_FAINT))
                .child(format!(
                    "{} es un proyecto independiente y gratuito sin afiliación con productos comerciales de terceros. {}",
                    brand::APP_NAME,
                    brand::APP_TAGLINE
                )),
        );

    let left_col = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap_5()
        .child(dashboard_card)
        .child(startup_card);
    let right_col = div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(360.))
        .gap_5()
        .child(data_card)
        .child(about_card);

    page_col()
        .child(
            div()
                .flex()
                .items_start()
                .gap_5()
                .child(left_col)
                .child(right_col),
        )
        .into_any_element()
}
