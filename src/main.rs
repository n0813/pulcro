//! Pulcro — Limpieza y diagnóstico libre para Windows
//!
//! Aplicación de escritorio construida con Rust + GPUI.
//! Limpieza personalizada, Limpiador de registro (HKCU), Rendimiento (usuario),
//! Controladores y Software (solo lectura + Windows Update/winget),
//! Desfragmentador (read-only local volume inventory + Optimizar unidades),
//! Recuperación (Recycle Bin restore of the current user) y Speccy
//! (live read-only system information) usan funcionalidad real de nivel
//! usuario en Win32; Configuración es local y persistente, y el proyecto es
//! software libre bajo licencia MIT.

mod app;
mod brand;
mod clean_engine;
mod driver_engine;
mod logo;
mod model;
mod perf_engine;
mod recovery_engine;
mod registry_engine;
mod settings_engine;
mod software_engine;
mod speccy_engine;
mod storage_engine;
mod pages;
mod theme;
mod widgets;

use crate::app::PulcroApp;

/// Returns the usable work area (x, y, width, height) of the primary display in
/// logical pixels.
///
/// GPUI window bounds are expressed in logical pixels, so the physical work area
/// is divided by the system DPI scale. Taskbar space is excluded so the initial
/// window always fits on screen, even with display scaling enabled.
#[cfg(target_os = "windows")]
fn work_area_logical() -> Option<(f32, f32, f32, f32)> {
    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    unsafe extern "system" {
        fn SystemParametersInfoW(
            action: u32,
            param: u32,
            data: *mut core::ffi::c_void,
            win_ini: u32,
        ) -> i32;
        fn GetDpiForSystem() -> u32;
    }
    let mut rect = Rect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SPI_GETWORKAREA = 0x0030
    let ok = unsafe { SystemParametersInfoW(0x0030, 0, (&mut rect as *mut Rect).cast(), 0) };
    if ok == 0 || rect.right <= rect.left || rect.bottom <= rect.top {
        return None;
    }
    let mut dpi = unsafe { GetDpiForSystem() };
    if dpi == 0 {
        dpi = 96;
    }
    let scale = dpi as f32 / 96.0;
    Some((
        rect.left as f32 / scale,
        rect.top as f32 / scale,
        (rect.right - rect.left) as f32 / scale,
        (rect.bottom - rect.top) as f32 / scale,
    ))
}

use gpui::{
    App, AppContext as _, Bounds, TaskExt as _, TitlebarOptions, WindowBounds, WindowOptions,
    point, px, size,
};
use gpui_platform::application;

fn main() {
    application()
        .with_quit_mode(gpui::QuitMode::LastWindowClosed)
        .run(|cx: &mut App| {
            // Size the window to the usable screen area so the app fits on
            // smaller or scaled displays; the content area scrolls if needed.
            #[cfg(target_os = "windows")]
            let area = work_area_logical();
            #[cfg(not(target_os = "windows"))]
            let area: Option<(f32, f32, f32, f32)> = None;

            let (mut origin_x, mut origin_y) = (0.0_f32, 0.0_f32);
            let (avail_w, avail_h) = if let Some((wx, wy, w, h)) = area {
                origin_x = wx;
                origin_y = wy;
                (w, h)
            } else {
                (1600.0, 900.0)
            };
            // Leave room for the native title bar and window borders.
            let width = (avail_w - 24.0).clamp(1000.0, 1280.0);
            let height = (avail_h - 70.0).clamp(540.0, 800.0);
            // Position near the top of the work area, horizontally centered.
            origin_x += ((avail_w - width) / 2.0).max(6.0);
            origin_y += 6.0;
            let bounds = Bounds {
                origin: point(px(origin_x), px(origin_y)),
                size: size(px(width), px(height)),
            };
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some(brand::WINDOW_TITLE.into()),
                    ..Default::default()
                }),
                window_min_size: Some(size(px(1000.0_f32.min(width)), px(560.0_f32.min(height)))),
                app_id: Some(brand::APP_ID.into()),
                ..Default::default()
            };
            cx.open_window(options, |_window, cx| cx.new(PulcroApp::new))
                .detach_and_log_err(cx);
            cx.activate(true);
        });
}
