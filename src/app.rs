//! Application root: holds demo state, real engine state and every action handler.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, TryRecvError};
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Window, div, px, rgb,
};

use crate::brand;
use crate::clean_engine::{self, EngineRoots, Win32SystemOps};
use crate::driver_engine;
use crate::logo::logo;
use crate::model::*;
use crate::pages;
use crate::perf_engine::{self, PowerOps as _, Win32PowerOps};
use crate::recovery_engine;
use crate::registry_engine::{self, FixResult as RegistryFixResult};
use crate::settings_engine;
use crate::software_engine;
use crate::speccy_engine;
use crate::storage_engine;
use crate::theme as t;
use crate::widgets::{self as w, btn_primary, btn_secondary};

#[derive(Clone, Copy, PartialEq, Eq)]
enum CleanTaskKind {
    Analyze,
    Clean,
}

enum CleanMsg {
    Progress(u8),
    ScanFinished(Vec<(String, ScanResult)>),
    CleanFinished(Vec<(String, CleanOutcome)>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RegistryTaskKind {
    Scan,
    Fix,
}

enum RegistryMsg {
    Progress(u8),
    ScanFinished(Vec<RegistryIssue>, Option<String>),
    FixFinished(RegistryFixResult),
}

#[derive(Clone)]
enum DriverMsg {
    Devices(Result<Vec<DriverDevice>, String>),
    Updates(Result<Vec<DriverUpdate>, String>),
}

#[derive(Clone)]
enum SoftwareMsg {
    Apps(Result<Vec<InstalledApp>, String>),
    Updates(Result<Vec<SoftwareUpdate>, String>),
}

#[derive(Clone)]
enum StorageMsg {
    Volumes(Result<Vec<Volume>, String>),
}

#[derive(Clone)]
enum RecoveryMsg {
    Scanned(Result<recovery_engine::ScanReport, String>),
    RestoreProgress(usize, usize),
    Restored(Result<Vec<recovery_engine::RestoreOutcome>, String>),
}

#[derive(Clone)]
enum SpeccyMsg {
    Collected(Result<SystemInfo, String>),
}

#[derive(Clone, Copy, Debug)]
pub enum SettingKey {
    RegistryBackup,
    AutoAnalyzeOnStart,
    ShowSplash,
    DashboardShowAdvice,
    DashboardShowActivity,
}

pub struct PulcroApp {
    pub data: AppData,
    pub page: Page,
    toast: Option<String>,
    toast_bad: bool,
    toast_seq: u64,
    /// Incremented on reset so ticks from stale background tasks are ignored.
    epoch: u64,
    /// Cancellation token for the current real clean scan/clean worker.
    clean_cancel_token: Option<Arc<AtomicBool>>,
    /// Cancellation token for the current real registry scan/fix worker.
    registry_cancel_token: Option<Arc<AtomicBool>>,
    /// Cancellation token for the current real performance load worker.
    perf_cancel_token: Option<Arc<AtomicBool>>,
    splash_active: bool,
    splash_frame: u8,
    startup_auto_analyzed: bool,
    startup_error: Option<String>,
}

impl PulcroApp {
    pub fn new(cx: &mut Context<Self>) -> Self {
        // Optional startup page: PULCRO_PAGE (legacy alias CCLEANER_MOCK_PAGE).
        let page_value = std::env::var(brand::ENV_PAGE)
            .ok()
            .filter(|value| !value.trim().is_empty())
            .or_else(|| std::env::var(brand::ENV_PAGE_LEGACY).ok());
        let page = match page_value
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "clean" => Page::Clean,
            "registry" => Page::Registry,
            "performance" => Page::Performance,
            "drivers" => Page::Drivers,
            "software" => Page::Software,
            "defrag" => Page::Defrag,
            "recovery" => Page::Recovery,
            "speccy" => Page::Speccy,
            "settings" => Page::Settings,
            _ => Page::Dashboard,
        };
        let (settings_values, startup_error) =
            match settings_engine::SettingsRoots::production() {
                Some(roots) => match settings_engine::load_settings(&roots) {
                    Ok(values) => (values, None),
                    Err(error) => (settings_engine::SettingsValues::default(), Some(error)),
                },
                None => (settings_engine::SettingsValues::default(), None),
            };
        let no_splash_env = std::env::var(brand::ENV_NO_SPLASH).ok();
        let show_splash =
            settings_engine::should_show_splash(&settings_values, no_splash_env.as_deref());
        let mut data = AppData::initial();
        data.settings = SettingsState::from_values(&settings_values);
        let mut app = Self {
            data,
            page,
            toast: None,
            toast_bad: false,
            toast_seq: 0,
            epoch: 0,
            clean_cancel_token: None,
            registry_cancel_token: None,
            perf_cancel_token: None,
            splash_active: false,
            splash_frame: 0,
            startup_auto_analyzed: false,
            startup_error,
        };
        if page == Page::Performance {
            app.perf_refresh(cx);
        }
        if page == Page::Drivers {
            app.drivers_refresh(cx);
        }
        if page == Page::Software {
            app.software_refresh(cx);
        }
        if page == Page::Defrag {
            app.storage_refresh(cx);
        }
        if page == Page::Recovery {
            app.recovery_refresh(cx);
        }
        if page == Page::Speccy {
            app.speccy_refresh(cx);
        }
        if show_splash {
            app.start_splash(cx);
        } else {
            app.finish_splash(cx);
        }
        app
    }

    fn start_splash(&mut self, cx: &mut Context<Self>) {
        self.splash_active = true;
        self.splash_frame = 0;
        let epoch = self.epoch;
        cx.spawn(async move |this, cx| {
            for frame in 1..=4u8 {
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
                let updated = this.update(cx, |app, cx| {
                    if app.epoch != epoch || !app.splash_active {
                        return;
                    }
                    app.splash_frame = frame;
                    if frame == 4 {
                        app.finish_splash(cx);
                    }
                    cx.notify();
                });
                if updated.is_err() || frame == 4 {
                    break;
                }
            }
        })
        .detach();
    }

    fn finish_splash(&mut self, cx: &mut Context<Self>) {
        self.splash_active = false;
        self.splash_frame = 0;
        if let Some(error) = self.startup_error.take() {
            self.show_toast(cx, error, true);
        }
        if self.data.settings.auto_analyze_on_start && !self.startup_auto_analyzed {
            self.startup_auto_analyzed = true;
            self.clean_analyze(cx);
        }
        cx.notify();
    }

    // -----------------------------------------------------------------------
    // Infrastructure
    // -----------------------------------------------------------------------

    fn show_toast(&mut self, cx: &mut Context<Self>, message: impl Into<String>, bad: bool) {
        self.toast_seq += 1;
        let seq = self.toast_seq;
        self.toast = Some(message.into());
        self.toast_bad = bad;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(2800))
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.toast_seq == seq {
                    app.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn navigate(&mut self, page: Page, cx: &mut Context<Self>) {
        self.data.registry.confirm_open = false;
        self.data.clean.confirm_open = false;
        if self.page != page {
            if self.page == Page::Drivers
                && matches!(
                    self.data.drivers.phase,
                    DriversPhase::Loading | DriversPhase::SearchingUpdates
                )
            {
                // Leaving the page discards a pending worker result.
                let drivers = &mut self.data.drivers;
                drivers.task_seq = drivers.task_seq.wrapping_add(1);
                drivers.phase = if drivers.loaded {
                    DriversPhase::Ready
                } else {
                    DriversPhase::Idle
                };
            }
            if self.page == Page::Software
                && matches!(
                    self.data.software.phase,
                    SoftwarePhase::Loading | SoftwarePhase::SearchingUpdates
                )
            {
                // Leaving the page discards a pending worker result.
                let software = &mut self.data.software;
                software.task_seq = software.task_seq.wrapping_add(1);
                software.phase = if software.loaded {
                    SoftwarePhase::Ready
                } else {
                    SoftwarePhase::Idle
                };
            }
            if self.page == Page::Defrag && self.data.defrag.phase == StoragePhase::Loading {
                // Leaving the page discards a pending volume enumeration.
                let defrag = &mut self.data.defrag;
                defrag.task_seq = defrag.task_seq.wrapping_add(1);
                defrag.phase = if defrag.loaded {
                    StoragePhase::Ready
                } else {
                    StoragePhase::Idle
                };
            }
            if self.page == Page::Recovery && self.data.recovery.phase == RecoveryPhase::Scanning {
                // Leaving the page discards a pending Recycle Bin scan; an
                // in-progress real restore keeps running and reports its result.
                let recovery = &mut self.data.recovery;
                recovery.task_seq = recovery.task_seq.wrapping_add(1);
                recovery.phase = if recovery.loaded {
                    RecoveryPhase::Results
                } else {
                    RecoveryPhase::Idle
                };
            }
            if self.page == Page::Speccy && self.data.speccy.phase == SpeccyPhase::Loading {
                // Leaving the page discards a pending live system read.
                let speccy = &mut self.data.speccy;
                speccy.task_seq = speccy.task_seq.wrapping_add(1);
                speccy.phase = if speccy.info.is_some() {
                    SpeccyPhase::Ready
                } else {
                    SpeccyPhase::Idle
                };
            }
            self.page = page;
            cx.notify();
            if page == Page::Performance {
                self.perf_refresh(cx);
            }
            if page == Page::Drivers {
                self.drivers_refresh(cx);
            }
            if page == Page::Software {
                self.software_refresh(cx);
            }
            if page == Page::Defrag {
                self.storage_refresh(cx);
            }
            if page == Page::Recovery {
                self.recovery_refresh(cx);
            }
            if page == Page::Speccy {
                self.speccy_refresh(cx);
            }
        }
    }

    pub fn reset_demo(&mut self, cx: &mut Context<Self>) {
        if let Some(token) = self.clean_cancel_token.take() {
            token.store(true, Ordering::Relaxed);
        }
        if let Some(token) = self.registry_cancel_token.take() {
            token.store(true, Ordering::Relaxed);
        }
        if let Some(token) = self.perf_cancel_token.take() {
            token.store(true, Ordering::Relaxed);
        }
        self.epoch += 1;
        self.data = AppData::initial();
        self.page = Page::Dashboard;
        self.splash_active = false;
        let settings_result = match settings_engine::SettingsRoots::production() {
            Some(roots) => settings_engine::reset_settings(&roots),
            None => Err(
                "no se pudo resolver %LOCALAPPDATA% para restablecer la configuración".to_string(),
            ),
        };
        let (message, bad) = match settings_result {
            Ok(()) => (
                "Estado y preferencias restablecidos; las preferencias vuelven a sus valores por defecto y el splash no se vuelve a mostrar en esta sesión; no se recuperan archivos/claves ni se deshacen recuperaciones ya hechas, no se revierten cambios de Rendimiento/Controladores, no se modifican programas ni discos; los datos de Speccy se vuelven a leer al entrar".to_string(),
                false,
            ),
            Err(error) => (
                format!(
                    "Estado restablecido, pero no se pudieron restablecer las preferencias guardadas: {error}"
                ),
                true,
            ),
        };
        self.show_toast(cx, message, bad);
        cx.notify();
    }

    // -----------------------------------------------------------------------
    // Custom Clean
    // -----------------------------------------------------------------------

    pub fn clean_select_category(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.data.clean.categories.len() {
            self.data.clean.selected = index;
            cx.notify();
        }
    }

    fn clean_busy(&self) -> bool {
        matches!(
            self.data.clean.phase,
            CleanPhase::Analyzing | CleanPhase::Cleaning
        )
    }

    fn invalidate_clean_results(&mut self) {
        let clean = &mut self.data.clean;
        let had_scanned = clean.has_scanned();
        if matches!(clean.phase, CleanPhase::Ready | CleanPhase::Done) || had_scanned {
            clean.phase = CleanPhase::Idle;
            clean.progress = 0;
        }
        for cat in &mut clean.categories {
            for it in &mut cat.items {
                it.scan = ScanResult::default();
                it.outcome = None;
            }
        }
        clean.confirm_open = false;
    }

    pub fn clean_toggle_category(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.clean_busy() || index >= self.data.clean.categories.len() {
            return;
        }
        let check_all = !self.data.clean.category_all_checked(index);
        if let Some(cat) = self.data.clean.categories.get_mut(index) {
            for it in &mut cat.items {
                it.checked = check_all;
            }
        }
        self.invalidate_clean_results();
        cx.notify();
    }

    pub fn clean_toggle_all(&mut self, cx: &mut Context<Self>) {
        if self.clean_busy() {
            return;
        }
        let all_checked = self
            .data
            .clean
            .categories
            .iter()
            .flat_map(|c| c.items.iter())
            .all(|i| i.checked);
        for cat in &mut self.data.clean.categories {
            for it in &mut cat.items {
                it.checked = !all_checked;
            }
        }
        self.invalidate_clean_results();
        cx.notify();
    }

    pub fn clean_toggle_item(&mut self, cat: usize, item: usize, cx: &mut Context<Self>) {
        if self.clean_busy() {
            return;
        }
        let Some(it) = self
            .data
            .clean
            .categories
            .get_mut(cat)
            .and_then(|c| c.items.get_mut(item))
        else {
            return;
        };
        it.checked = !it.checked;
        self.invalidate_clean_results();
        cx.notify();
    }

    pub fn clean_analyze(&mut self, cx: &mut Context<Self>) {
        if self.clean_busy() || self.data.clean.checked_count() == 0 {
            return;
        }
        let ids = self.data.clean.checked_rule_ids();
        let seq = {
            let clean = &mut self.data.clean;
            clean.phase = CleanPhase::Analyzing;
            clean.progress = 0;
            clean.confirm_open = false;
            clean.task_seq = clean.task_seq.wrapping_add(1);
            for cat in &mut clean.categories {
                for it in &mut cat.items {
                    it.scan = ScanResult::default();
                    it.outcome = None;
                }
            }
            clean.task_seq
        };
        self.spawn_clean_task(cx, CleanTaskKind::Analyze, ids, seq);
    }

    pub fn clean_cancel(&mut self, cx: &mut Context<Self>) {
        match self.data.clean.phase {
            CleanPhase::Analyzing => {
                if let Some(token) = self.clean_cancel_token.take() {
                    token.store(true, Ordering::Relaxed);
                }
                let clean = &mut self.data.clean;
                clean.task_seq = clean.task_seq.wrapping_add(1);
                clean.phase = CleanPhase::Idle;
                clean.progress = 0;
                clean.confirm_open = false;
                for cat in &mut clean.categories {
                    for it in &mut cat.items {
                        it.scan = ScanResult::default();
                        it.outcome = None;
                    }
                }
                cx.notify();
            }
            CleanPhase::Cleaning => {
                if let Some(token) = &self.clean_cancel_token {
                    token.store(true, Ordering::Relaxed);
                }
                cx.notify();
            }
            _ => {}
        }
    }

    pub fn clean_request_run(&mut self, cx: &mut Context<Self>) {
        let clean = &self.data.clean;
        if clean.phase != CleanPhase::Ready || clean.selected().0 == 0 {
            return;
        }
        self.data.clean.confirm_open = true;
        cx.notify();
    }

    pub fn clean_cancel_run(&mut self, cx: &mut Context<Self>) {
        self.data.clean.confirm_open = false;
        cx.notify();
    }

    pub fn clean_confirm_run(&mut self, cx: &mut Context<Self>) {
        self.data.clean.confirm_open = false;
        self.clean_start_run(cx);
    }

    fn clean_start_run(&mut self, cx: &mut Context<Self>) {
        if self.clean_busy() || self.data.clean.phase != CleanPhase::Ready {
            return;
        }
        let ids = self.data.clean.selected_rule_ids();
        if self.data.clean.selected().0 == 0 || ids.is_empty() {
            return;
        }
        let seq = {
            let clean = &mut self.data.clean;
            clean.phase = CleanPhase::Cleaning;
            clean.progress = 0;
            clean.confirm_open = false;
            clean.task_seq = clean.task_seq.wrapping_add(1);
            clean.task_seq
        };
        self.spawn_clean_task(cx, CleanTaskKind::Clean, ids, seq);
    }

    fn spawn_clean_task(
        &mut self,
        cx: &mut Context<Self>,
        kind: CleanTaskKind,
        ids: Vec<String>,
        seq: u64,
    ) {
        let token = Arc::new(AtomicBool::new(false));
        self.clean_cancel_token = Some(token.clone());
        let epoch = self.epoch;
        let (tx, rx) = mpsc::channel::<CleanMsg>();
        let worker_token = token;
        let worker_tx = tx.clone();
        std::thread::spawn(move || {
            let roots = EngineRoots::real();
            let ops = Win32SystemOps;
            let mut progress = |p: u8| {
                let _ = worker_tx.send(CleanMsg::Progress(p));
            };
            let message = match kind {
                CleanTaskKind::Analyze => {
                    let results = clean_engine::scan_selected(
                        &roots,
                        &ids,
                        &worker_token,
                        &mut progress,
                        &ops,
                    );
                    CleanMsg::ScanFinished(results)
                }
                CleanTaskKind::Clean => {
                    let results = clean_engine::clean_selected(
                        &roots,
                        &ids,
                        &worker_token,
                        &mut progress,
                        &ops,
                    );
                    CleanMsg::CleanFinished(results)
                }
            };
            let _ = worker_tx.send(message);
        });

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(30))
                    .await;
                let mut messages = Vec::new();
                let mut disconnected = false;
                loop {
                    match rx.try_recv() {
                        Ok(msg) => messages.push(msg),
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => {
                            disconnected = true;
                            break;
                        }
                    }
                }
                if messages.is_empty() && !disconnected {
                    continue;
                }
                let keep_going = this.update(cx, |app, cx| {
                    if app.epoch != epoch || app.data.clean.task_seq != seq {
                        return false;
                    }
                    let mut finished = false;
                    for msg in messages {
                        match msg {
                            CleanMsg::Progress(p) => {
                                if matches!(
                                    app.data.clean.phase,
                                    CleanPhase::Analyzing | CleanPhase::Cleaning
                                ) {
                                    app.data.clean.progress = p.min(100);
                                    cx.notify();
                                }
                            }
                            CleanMsg::ScanFinished(results) => {
                                finished = true;
                                app.apply_clean_scan(results, cx);
                            }
                            CleanMsg::CleanFinished(results) => {
                                finished = true;
                                app.apply_clean_clean(results, cx);
                            }
                        }
                    }
                    if disconnected && !finished {
                        app.clean_worker_disconnected(kind, cx);
                        finished = true;
                    }
                    !finished
                });
                match keep_going {
                    Ok(true) => {}
                    _ => break,
                }
            }
        })
        .detach();
    }

    fn apply_clean_scan(&mut self, results: Vec<(String, ScanResult)>, cx: &mut Context<Self>) {
        {
            let clean = &mut self.data.clean;
            for cat in &mut clean.categories {
                for it in &mut cat.items {
                    it.scan = ScanResult::default();
                    it.outcome = None;
                }
            }
            for (id, scan) in results {
                if let Some(it) = clean
                    .categories
                    .iter_mut()
                    .flat_map(|c| c.items.iter_mut())
                    .find(|i| i.id == id)
                {
                    it.scan = scan;
                    it.outcome = None;
                }
            }
            clean.progress = 100;
            clean.phase = if clean.selected().0 > 0 {
                CleanPhase::Ready
            } else {
                CleanPhase::Idle
            };
            clean.confirm_open = false;
        }
        self.clean_cancel_token = None;
        cx.notify();
    }

    fn apply_clean_clean(&mut self, results: Vec<(String, CleanOutcome)>, cx: &mut Context<Self>) {
        let canceled = self
            .clean_cancel_token
            .take()
            .map(|t| t.load(Ordering::Relaxed))
            .unwrap_or(false);
        let mut freed = 0u64;
        let mut deleted = 0u32;
        let mut failed = 0u32;
        let mut items_count = 0usize;
        {
            let clean = &mut self.data.clean;
            for (id, outcome) in results {
                if outcome.deleted_files > 0 || outcome.failed_files > 0 {
                    items_count += 1;
                }
                freed += outcome.freed_bytes;
                deleted += outcome.deleted_files;
                failed += outcome.failed_files;
                if let Some(it) = clean
                    .categories
                    .iter_mut()
                    .flat_map(|c| c.items.iter_mut())
                    .find(|i| i.id == id)
                {
                    it.outcome = Some(outcome);
                }
            }
            clean.last_freed = freed;
            clean.last_files = deleted;
            clean.last_items = items_count;
            if !canceled {
                clean.progress = 100;
            }
            clean.phase = CleanPhase::Done;
            clean.confirm_open = false;
        }
        if failed > 0 {
            self.data.push_activity(
                ActivityKind::Clean,
                format!(
                    "Limpieza personalizada: se liberaron {} ({deleted} archivos, {failed} fallidos)",
                    fmt_bytes(freed)
                ),
            );
            self.show_toast(
                cx,
                format!("Se liberaron {}; {failed} archivos fallidos", fmt_bytes(freed)),
                true,
            );
        } else if deleted > 0 {
            self.data.push_activity(
                ActivityKind::Clean,
                format!(
                    "Limpieza personalizada: se liberaron {} en {deleted} archivos",
                    fmt_bytes(freed)
                ),
            );
            self.show_toast(
                cx,
                format!("Se liberaron {} en {deleted} archivos", fmt_bytes(freed)),
                false,
            );
        } else if canceled {
            self.show_toast(cx, "Limpieza cancelada sin cambios", true);
        } else {
            self.show_toast(cx, "No se eliminó ningún archivo", true);
        }
        cx.notify();
    }

    fn clean_worker_disconnected(&mut self, kind: CleanTaskKind, cx: &mut Context<Self>) {
        self.clean_cancel_token = None;
        match kind {
            CleanTaskKind::Analyze => {
                {
                    let clean = &mut self.data.clean;
                    clean.phase = CleanPhase::Idle;
                    clean.progress = 0;
                    clean.confirm_open = false;
                    for cat in &mut clean.categories {
                        for it in &mut cat.items {
                            it.scan = ScanResult::default();
                            it.outcome = None;
                        }
                    }
                }
                self.show_toast(cx, "El análisis real se interrumpió inesperadamente", true);
            }
            CleanTaskKind::Clean => {
                {
                    let clean = &mut self.data.clean;
                    clean.phase = CleanPhase::Done;
                    clean.confirm_open = false;
                }
                self.show_toast(cx, "La limpieza real se interrumpió inesperadamente", true);
            }
        }
        cx.notify();
    }
    // -----------------------------------------------------------------------
    // Registry
    // -----------------------------------------------------------------------

    pub fn registry_scan(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.data.registry.phase,
            RegistryPhase::Scanning | RegistryPhase::Fixing
        ) {
            return;
        }
        let seq = {
            let reg = &mut self.data.registry;
            reg.phase = RegistryPhase::Scanning;
            reg.progress = 0;
            reg.confirm_open = false;
            reg.issues.clear();
            reg.total_found = 0;
            reg.last_fixed = 0;
            reg.backup_path = None;
            reg.last_error = None;
            reg.task_seq = reg.task_seq.wrapping_add(1);
            reg.task_seq
        };
        self.spawn_registry_task(cx, RegistryTaskKind::Scan, Vec::new(), seq);
    }

    pub fn registry_cancel(&mut self, cx: &mut Context<Self>) {
        match self.data.registry.phase {
            RegistryPhase::Scanning => {
                if let Some(token) = self.registry_cancel_token.take() {
                    token.store(true, Ordering::Relaxed);
                }
                let reg = &mut self.data.registry;
                reg.task_seq = reg.task_seq.wrapping_add(1);
                reg.phase = RegistryPhase::Idle;
                reg.progress = 0;
                reg.issues.clear();
                reg.total_found = 0;
                reg.last_fixed = 0;
                reg.backup_path = None;
                reg.last_error = None;
                reg.confirm_open = false;
                cx.notify();
            }
            RegistryPhase::Fixing => {
                if let Some(token) = &self.registry_cancel_token {
                    token.store(true, Ordering::Relaxed);
                }
                cx.notify();
            }
            _ => {}
        }
    }

    pub fn registry_toggle(&mut self, index: usize, cx: &mut Context<Self>) {
        if !matches!(
            self.data.registry.phase,
            RegistryPhase::Ready | RegistryPhase::Done
        ) {
            return;
        }
        if let Some(issue) = self.data.registry.issues.get_mut(index) {
            if issue.is_fixed() {
                return;
            }
            issue.checked = !issue.checked;
            cx.notify();
        }
    }

    pub fn registry_toggle_all(&mut self, cx: &mut Context<Self>) {
        if !matches!(
            self.data.registry.phase,
            RegistryPhase::Ready | RegistryPhase::Done
        ) {
            return;
        }
        let check_all = !self.data.registry.all_checked();
        for issue in &mut self.data.registry.issues {
            if !issue.is_fixed() {
                issue.checked = check_all;
            }
        }
        cx.notify();
    }

    pub fn registry_request_fix(&mut self, cx: &mut Context<Self>) {
        if !matches!(
            self.data.registry.phase,
            RegistryPhase::Ready | RegistryPhase::Done
        ) || self.data.registry.selected_count() == 0
        {
            return;
        }
        if !self.data.settings.registry_backup {
            self.show_toast(
                cx,
                "Activa «Copia de seguridad del registro» en Configuración para corregir",
                true,
            );
            return;
        }
        self.data.registry.confirm_open = true;
        cx.notify();
    }

    pub fn registry_cancel_fix(&mut self, cx: &mut Context<Self>) {
        self.data.registry.confirm_open = false;
        cx.notify();
    }

    pub fn registry_confirm_fix(&mut self, cx: &mut Context<Self>) {
        self.data.registry.confirm_open = false;
        if !matches!(
            self.data.registry.phase,
            RegistryPhase::Ready | RegistryPhase::Done
        ) || self.data.registry.selected_count() == 0
        {
            return;
        }
        if !self.data.settings.registry_backup {
            self.show_toast(
                cx,
                "Activa «Copia de seguridad del registro» en Configuración para corregir",
                true,
            );
            return;
        }
        self.registry_start_fix(cx);
    }

    fn registry_start_fix(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.data.registry.phase,
            RegistryPhase::Scanning | RegistryPhase::Fixing
        ) || !matches!(
            self.data.registry.phase,
            RegistryPhase::Ready | RegistryPhase::Done
        ) {
            return;
        }
        if !self.data.settings.registry_backup {
            return;
        }
        let selected: Vec<RegistryIssue> = self
            .data
            .registry
            .issues
            .iter()
            .filter(|i| i.checked && !i.is_fixed())
            .cloned()
            .collect();
        if selected.is_empty() {
            return;
        }
        let seq = {
            let reg = &mut self.data.registry;
            reg.phase = RegistryPhase::Fixing;
            reg.progress = 0;
            reg.confirm_open = false;
            reg.last_fixed = 0;
            reg.backup_path = None;
            reg.last_error = None;
            for issue in &mut reg.issues {
                if issue.checked && !issue.is_fixed() {
                    issue.outcome = None;
                }
            }
            reg.task_seq = reg.task_seq.wrapping_add(1);
            reg.task_seq
        };
        self.spawn_registry_task(cx, RegistryTaskKind::Fix, selected, seq);
    }

    fn spawn_registry_task(
        &mut self,
        cx: &mut Context<Self>,
        kind: RegistryTaskKind,
        selected: Vec<RegistryIssue>,
        seq: u64,
    ) {
        let token = Arc::new(AtomicBool::new(false));
        self.registry_cancel_token = Some(token.clone());
        let epoch = self.epoch;
        let (tx, rx) = mpsc::channel::<RegistryMsg>();
        let worker_token = token;
        let worker_tx = tx.clone();
        std::thread::spawn(move || {
            let roots = registry_engine::RegistryRoots::production();
            let mut progress = |p: u8| {
                let _ = worker_tx.send(RegistryMsg::Progress(p));
            };
            let message = match kind {
                RegistryTaskKind::Scan => {
                    let (issues, error) =
                        registry_engine::scan(&roots, &worker_token, &mut progress);
                    RegistryMsg::ScanFinished(issues, error)
                }
                RegistryTaskKind::Fix => {
                    let result = registry_engine::fix(
                        &roots,
                        &selected,
                        &worker_token,
                        &mut progress,
                    );
                    RegistryMsg::FixFinished(result)
                }
            };
            let _ = worker_tx.send(message);
        });

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(30))
                    .await;
                let mut messages = Vec::new();
                let mut disconnected = false;
                loop {
                    match rx.try_recv() {
                        Ok(msg) => messages.push(msg),
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => {
                            disconnected = true;
                            break;
                        }
                    }
                }
                if messages.is_empty() && !disconnected {
                    continue;
                }
                let keep_going = this.update(cx, |app, cx| {
                    if app.epoch != epoch || app.data.registry.task_seq != seq {
                        return false;
                    }
                    let mut finished = false;
                    for msg in messages {
                        match msg {
                            RegistryMsg::Progress(p) => {
                                if matches!(
                                    app.data.registry.phase,
                                    RegistryPhase::Scanning | RegistryPhase::Fixing
                                ) {
                                    app.data.registry.progress = p.min(100);
                                    cx.notify();
                                }
                            }
                            RegistryMsg::ScanFinished(issues, error) => {
                                finished = true;
                                app.apply_registry_scan(issues, error, cx);
                            }
                            RegistryMsg::FixFinished(result) => {
                                finished = true;
                                app.apply_registry_fix(result, cx);
                            }
                        }
                    }
                    if disconnected && !finished {
                        app.registry_worker_disconnected(kind, cx);
                        finished = true;
                    }
                    !finished
                });
                match keep_going {
                    Ok(true) => {}
                    _ => break,
                }
            }
        })
        .detach();
    }

    fn apply_registry_scan(
        &mut self,
        issues: Vec<RegistryIssue>,
        error: Option<String>,
        cx: &mut Context<Self>,
    ) {
        {
            let reg = &mut self.data.registry;
            reg.issues = issues;
            reg.total_found = reg.issues.len();
            reg.progress = 100;
            reg.phase = RegistryPhase::Ready;
            reg.confirm_open = false;
            reg.backup_path = None;
            reg.last_fixed = 0;
            reg.last_error = error;
        }
        self.registry_cancel_token = None;
        cx.notify();
    }

    fn apply_registry_fix(&mut self, result: RegistryFixResult, cx: &mut Context<Self>) {
        let token_canceled = self
            .registry_cancel_token
            .take()
            .map(|t| t.load(Ordering::Relaxed))
            .unwrap_or(false);
        let canceled = result.canceled || token_canceled;
        let fatal_error = result.fatal_error.clone();
        let backup_path = result.backup_path.clone();
        let mut fixed_count = 0usize;
        let mut failed_count = 0usize;
        {
            let reg = &mut self.data.registry;
            reg.backup_path = backup_path.clone();
            reg.last_error = fatal_error.clone().or_else(|| {
                if canceled {
                    Some("Corrección cancelada por el usuario".to_string())
                } else {
                    None
                }
            });
            for (id, outcome) in result.outcomes {
                if outcome.fixed {
                    fixed_count += 1;
                } else {
                    failed_count += 1;
                }
                if let Some(issue) = reg.issues.iter_mut().find(|i| i.id == id) {
                    if outcome.fixed {
                        issue.checked = false;
                    }
                    issue.outcome = Some(outcome);
                }
            }
            reg.last_fixed = fixed_count;
            reg.phase = RegistryPhase::Done;
            reg.confirm_open = false;
            if fatal_error.is_none() && !canceled {
                reg.progress = 100;
            }
        }
        let backup_suffix = backup_path
            .as_ref()
            .map(|path| format!(" · copia: {path}"))
            .unwrap_or_default();
        if let Some(err) = fatal_error {
            self.show_toast(cx, format!("No se modificó el registro: {err}"), true);
        } else if failed_count > 0 || canceled {
            let pending = self.data.registry.pending_count();
            self.data.push_activity(
                ActivityKind::Registry,
                format!(
                    "Registro: {fixed_count} problemas corregidos, {pending} pendientes"
                ),
            );
            let message = if failed_count > 0 {
                format!("Se corrigieron {fixed_count} problemas; {failed_count} fallidos{backup_suffix}")
            } else {
                format!("Corrección cancelada: {fixed_count} corregidos; quedan {pending}{backup_suffix}")
            };
            self.show_toast(cx, message, true);
        } else if fixed_count > 0 {
            self.data.push_activity(
                ActivityKind::Registry,
                format!("Registro: {fixed_count} problemas corregidos"),
            );
            self.show_toast(
                cx,
                format!("Se corrigieron {fixed_count} problemas del registro{backup_suffix}"),
                false,
            );
        } else {
            self.show_toast(cx, "No se corrigió ningún problema del registro", true);
        }
        cx.notify();
    }

    fn registry_worker_disconnected(&mut self, kind: RegistryTaskKind, cx: &mut Context<Self>) {
        self.registry_cancel_token = None;
        match kind {
            RegistryTaskKind::Scan => {
                {
                    let reg = &mut self.data.registry;
                    reg.phase = RegistryPhase::Idle;
                    reg.progress = 0;
                    reg.issues.clear();
                    reg.total_found = 0;
                    reg.last_fixed = 0;
                    reg.backup_path = None;
                    reg.confirm_open = false;
                    reg.last_error =
                        Some("El análisis del registro se interrumpió inesperadamente".to_string());
                }
                self.show_toast(cx, "El análisis del registro se interrumpió", true);
            }
            RegistryTaskKind::Fix => {
                {
                    let reg = &mut self.data.registry;
                    reg.phase = RegistryPhase::Done;
                    reg.confirm_open = false;
                    reg.last_error =
                        Some("La corrección del registro se interrumpió inesperadamente".to_string());
                }
                self.show_toast(cx, "La corrección del registro se interrumpió", true);
            }
        }
        cx.notify();
    }
    // -----------------------------------------------------------------------
    // Performance optimizer
    // -----------------------------------------------------------------------

    pub fn perf_set_tab(&mut self, tab: PerfTab, cx: &mut Context<Self>) {
        if self.data.perf.tab != tab {
            self.data.perf.tab = tab;
            cx.notify();
        }
    }

    pub fn perf_refresh(&mut self, cx: &mut Context<Self>) {
        if self.data.perf.loading {
            return;
        }
        let seq = {
            let perf = &mut self.data.perf;
            perf.loading = true;
            perf.last_error = None;
            perf.task_seq = perf.task_seq.wrapping_add(1);
            perf.task_seq
        };
        let token = Arc::new(AtomicBool::new(false));
        self.perf_cancel_token = Some(token.clone());
        let epoch = self.epoch;
        let (tx, rx) = mpsc::channel::<perf_engine::PerfSnapshot>();
        let worker_token = token;
        std::thread::spawn(move || {
            let roots = perf_engine::PerfRoots::production();
            let power = Win32PowerOps;
            let snapshot = perf_engine::load(&roots, &power, &worker_token);
            let _ = tx.send(snapshot);
        });

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(30))
                    .await;
                match rx.try_recv() {
                    Ok(snapshot) => {
                        let _ = this.update(cx, |app, cx| {
                            if app.epoch == epoch && app.data.perf.task_seq == seq {
                                app.apply_perf_snapshot(snapshot, cx);
                            }
                        });
                        break;
                    }
                    Err(TryRecvError::Empty) => continue,
                    Err(TryRecvError::Disconnected) => {
                        let _ = this.update(cx, |app, cx| {
                            if app.epoch == epoch && app.data.perf.task_seq == seq {
                                app.perf_load_failed(cx);
                            }
                        });
                        break;
                    }
                }
            }
        })
        .detach();
    }

    fn apply_perf_snapshot(
        &mut self,
        snapshot: perf_engine::PerfSnapshot,
        cx: &mut Context<Self>,
    ) {
        {
            let perf = &mut self.data.perf;
            perf.startup = snapshot.startup;
            perf.background = snapshot.background;
            perf.background_global_allowed = snapshot.background_global_allowed;
            perf.modern_standby = snapshot.modern_standby;
            perf.power_schemes = snapshot.power_schemes;
            perf.loaded = true;
            perf.loading = false;
            perf.last_error = if snapshot.errors.is_empty() {
                None
            } else {
                Some(snapshot.errors.join(" · "))
            };
        }
        self.perf_cancel_token = None;
        cx.notify();
    }

    fn perf_load_failed(&mut self, cx: &mut Context<Self>) {
        {
            let perf = &mut self.data.perf;
            perf.loading = false;
            perf.last_error =
                Some("No se pudo cargar el estado real de Windows".to_string());
        }
        self.perf_cancel_token = None;
        self.show_toast(cx, "No se pudo cargar el estado real de Rendimiento", true);
        cx.notify();
    }

    pub fn perf_toggle_startup(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.data.perf.loading {
            return;
        }
        let Some(item) = self.data.perf.startup.get(index).cloned() else {
            return;
        };
        if !item.editable || item.scope != StartupScope::User {
            self.show_toast(
                cx,
                "Esta entrada requiere administrador y es de solo lectura",
                true,
            );
            return;
        }
        let new_enabled = !item.enabled;
        let roots = perf_engine::PerfRoots::production();
        match perf_engine::set_startup_enabled(&roots, &item, new_enabled) {
            Ok(()) => {
                if let Some(it) = self.data.perf.startup.get_mut(index) {
                    it.enabled = new_enabled;
                }
                self.data.push_activity(
                    ActivityKind::Performance,
                    if new_enabled {
                        format!("Inicio reactivado: {}", item.name)
                    } else {
                        format!("Inicio desactivado: {}", item.name)
                    },
                );
                self.show_toast(
                    cx,
                    if new_enabled {
                        "Programa de inicio reactivado"
                    } else {
                        "Programa de inicio desactivado"
                    },
                    false,
                );
                cx.notify();
            }
            Err(e) => {
                self.show_toast(cx, format!("No se pudo cambiar el inicio: {e}"), true);
            }
        }
    }

    pub fn perf_toggle_background(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.data.perf.loading {
            return;
        }
        let Some(item) = self.data.perf.background.get(index).cloned() else {
            return;
        };
        let new_allowed = !item.allowed;
        let roots = perf_engine::PerfRoots::production();
        match perf_engine::set_background_allowed(&roots, &item.package_family, new_allowed) {
            Ok(()) => {
                if let Some(it) = self.data.perf.background.get_mut(index) {
                    it.allowed = new_allowed;
                }
                self.data.push_activity(
                    ActivityKind::Performance,
                    format!(
                        "Segundo plano {}: {}",
                        if new_allowed { "permitido" } else { "bloqueado" },
                        item.display_name
                    ),
                );
                self.show_toast(
                    cx,
                    if new_allowed {
                        format!("{}: permitida en segundo plano", item.display_name)
                    } else {
                        format!("{}: bloqueada en segundo plano", item.display_name)
                    },
                    false,
                );
                cx.notify();
            }
            Err(e) => {
                self.show_toast(
                    cx,
                    format!("No se pudo cambiar el segundo plano: {e}"),
                    true,
                );
            }
        }
    }

    pub fn perf_set_global_background(&mut self, cx: &mut Context<Self>) {
        if self.data.perf.loading {
            return;
        }
        let allowed = !self.data.perf.background_global_allowed;
        let roots = perf_engine::PerfRoots::production();
        match perf_engine::set_background_global_allowed(&roots, allowed) {
            Ok(()) => {
                self.data.perf.background_global_allowed = allowed;
                self.data.push_activity(
                    ActivityKind::Performance,
                    if allowed {
                        "Apps en segundo plano permitidas (global)".to_string()
                    } else {
                        "Apps en segundo plano bloqueadas (global)".to_string()
                    },
                );
                self.show_toast(
                    cx,
                    if allowed {
                        "Apps en segundo plano permitidas (global)"
                    } else {
                        "Apps en segundo plano bloqueadas (global)"
                    },
                    false,
                );
                cx.notify();
            }
            Err(e) => {
                self.show_toast(
                    cx,
                    format!("No se pudo cambiar el ajuste global: {e}"),
                    true,
                );
            }
        }
    }

    pub fn perf_set_power(&mut self, guid: String, cx: &mut Context<Self>) {
        if self.data.perf.loading {
            return;
        }
        let Some(scheme) = self
            .data
            .perf
            .power_schemes
            .iter()
            .find(|scheme| scheme.guid == guid)
            .cloned()
        else {
            return;
        };
        if scheme.active {
            return;
        }
        match Win32PowerOps.set_active_scheme(&guid) {
            Ok(()) => {
                for item in &mut self.data.perf.power_schemes {
                    item.active = item.guid == guid;
                }
                self.data.push_activity(
                    ActivityKind::Performance,
                    format!("Plan de energía: {}", scheme.name),
                );
                self.show_toast(cx, format!("Plan de energía: {}", scheme.name), false);
                cx.notify();
            }
            Err(e) => {
                self.show_toast(
                    cx,
                    format!("No se pudo cambiar el plan de energía: {e}"),
                    true,
                );
            }
        }
    }
    // -----------------------------------------------------------------------
    // Driver inventory + Windows Update detection (read-only)
    // -----------------------------------------------------------------------

    pub fn drivers_refresh(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.data.drivers.phase,
            DriversPhase::Loading | DriversPhase::SearchingUpdates
        ) {
            return;
        }
        let seq = {
            let drivers = &mut self.data.drivers;
            drivers.phase = DriversPhase::Loading;
            drivers.last_error = None;
            drivers.task_seq = drivers.task_seq.wrapping_add(1);
            drivers.task_seq
        };
        let epoch = self.epoch;
        let (tx, rx) = mpsc::channel::<DriverMsg>();
        std::thread::spawn(move || {
            let result = driver_engine::scan_win32_devices();
            let _ = tx.send(DriverMsg::Devices(result));
        });
        self.poll_driver_worker(
            cx,
            rx,
            seq,
            epoch,
            DriverMsg::Devices(Err(
                "El proceso de análisis de controladores finalizó inesperadamente".to_string(),
            )),
        );
    }

    pub fn drivers_search_updates(&mut self, cx: &mut Context<Self>) {
        if !self.data.drivers.loaded
            || matches!(
                self.data.drivers.phase,
                DriversPhase::Loading | DriversPhase::SearchingUpdates
            )
        {
            return;
        }
        let seq = {
            let drivers = &mut self.data.drivers;
            drivers.phase = DriversPhase::SearchingUpdates;
            drivers.update_error = None;
            drivers.task_seq = drivers.task_seq.wrapping_add(1);
            drivers.task_seq
        };
        let epoch = self.epoch;
        let (tx, rx) = mpsc::channel::<DriverMsg>();
        std::thread::spawn(move || {
            let result = driver_engine::search_windows_update();
            let _ = tx.send(DriverMsg::Updates(result));
        });
        self.poll_driver_worker(
            cx,
            rx,
            seq,
            epoch,
            DriverMsg::Updates(Err(
                "La consulta a Windows Update finalizó inesperadamente".to_string(),
            )),
        );
    }

    fn poll_driver_worker(
        &mut self,
        cx: &mut Context<Self>,
        rx: mpsc::Receiver<DriverMsg>,
        seq: u64,
        epoch: u64,
        disconnected: DriverMsg,
    ) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(30))
                    .await;
                match rx.try_recv() {
                    Ok(msg) => {
                        let _ = this.update(cx, |app, cx| {
                            if app.epoch == epoch && app.data.drivers.task_seq == seq {
                                app.apply_driver_msg(msg, cx);
                            }
                        });
                        break;
                    }
                    Err(TryRecvError::Empty) => continue,
                    Err(TryRecvError::Disconnected) => {
                        let fallback = disconnected.clone();
                        let _ = this.update(cx, |app, cx| {
                            if app.epoch == epoch && app.data.drivers.task_seq == seq {
                                app.apply_driver_msg(fallback, cx);
                            }
                        });
                        break;
                    }
                }
            }
        })
        .detach();
    }

    fn apply_driver_msg(&mut self, msg: DriverMsg, cx: &mut Context<Self>) {
        match msg {
            DriverMsg::Devices(Ok(devices)) => {
                let count = devices.len();
                {
                    let drivers = &mut self.data.drivers;
                    drivers.devices = devices;
                    driver_engine::match_updates(&mut drivers.devices, &mut drivers.updates);
                    drivers.scanned_at = Some(driver_engine::local_datetime());
                    drivers.loaded = true;
                    drivers.phase = DriversPhase::Ready;
                    drivers.last_error = None;
                }
                self.data.push_activity(
                    ActivityKind::Drivers,
                    format!("Análisis de controladores: {count} dispositivos"),
                );
                cx.notify();
            }
            DriverMsg::Devices(Err(error)) => {
                {
                    let drivers = &mut self.data.drivers;
                    drivers.phase = DriversPhase::Ready;
                    drivers.last_error = Some(error.clone());
                }
                self.show_toast(
                    cx,
                    format!("No se pudo analizar los controladores: {error}"),
                    true,
                );
                cx.notify();
            }
            DriverMsg::Updates(Ok(updates)) => {
                let count = updates.len();
                {
                    let drivers = &mut self.data.drivers;
                    drivers.updates = updates;
                    driver_engine::match_updates(&mut drivers.devices, &mut drivers.updates);
                    drivers.checked_at = Some(driver_engine::local_datetime());
                    drivers.update_error = None;
                    drivers.phase = DriversPhase::Ready;
                }
                self.data.push_activity(
                    ActivityKind::Drivers,
                    if count == 0 {
                        "Windows Update: sin actualizaciones de controladores".to_string()
                    } else {
                        format!("Windows Update: {count} actualizaciones de controladores")
                    },
                );
                self.show_toast(
                    cx,
                    if count == 0 {
                        "Windows Update no ofrece actualizaciones de controladores".to_string()
                    } else {
                        format!(
                            "{count} actualizaciones de controladores disponibles en Windows Update"
                        )
                    },
                    false,
                );
                cx.notify();
            }
            DriverMsg::Updates(Err(error)) => {
                {
                    let drivers = &mut self.data.drivers;
                    drivers.phase = DriversPhase::Ready;
                    drivers.update_error = Some(error.clone());
                }
                self.show_toast(
                    cx,
                    format!("No se pudo consultar Windows Update: {error}"),
                    true,
                );
                cx.notify();
            }
        }
    }

    pub fn drivers_export(&mut self, cx: &mut Context<Self>) {
        if !self.data.drivers.loaded {
            return;
        }
        let roots = driver_engine::DriverRoots::production();
        match driver_engine::export_csv(
            &roots,
            &self.data.drivers.devices,
            &self.data.drivers.updates,
        ) {
            Ok(path) => {
                let shown = path.display().to_string();
                self.data.drivers.report_path = Some(shown.clone());
                let file_name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| shown.clone());
                self.data.push_activity(
                    ActivityKind::Drivers,
                    format!("Informe de controladores exportado: {file_name}"),
                );
                self.show_toast(cx, format!("Informe exportado: {shown}"), false);
                cx.notify();
            }
            Err(error) => {
                self.show_toast(
                    cx,
                    format!("No se pudo exportar el informe: {error}"),
                    true,
                );
                cx.notify();
            }
        }
    }

    pub fn drivers_open_windows_update(&mut self, cx: &mut Context<Self>) {
        match driver_engine::open_windows_update() {
            Ok(()) => self.show_toast(cx, "Abriendo Windows Update…", false),
            Err(error) => self.show_toast(
                cx,
                format!("No se pudo abrir Windows Update: {error}"),
                true,
            ),
        }
        cx.notify();
    }

    pub fn drivers_open_device_manager(&mut self, cx: &mut Context<Self>) {
        match driver_engine::open_device_manager() {
            Ok(()) => self.show_toast(cx, "Abriendo Administrador de dispositivos…", false),
            Err(error) => self.show_toast(
                cx,
                format!("No se pudo abrir el Administrador de dispositivos: {error}"),
                true,
            ),
        }
        cx.notify();
    }

    // -----------------------------------------------------------------------
    // Software inventory + winget query-only detection (read-only)
    // -----------------------------------------------------------------------

    pub fn software_refresh(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.data.software.phase,
            SoftwarePhase::Loading | SoftwarePhase::SearchingUpdates
        ) {
            return;
        }
        let seq = {
            let software = &mut self.data.software;
            software.phase = SoftwarePhase::Loading;
            software.last_error = None;
            software.task_seq = software.task_seq.wrapping_add(1);
            software.task_seq
        };
        let epoch = self.epoch;
        let (tx, rx) = mpsc::channel::<SoftwareMsg>();
        std::thread::spawn(move || {
            let result = software_engine::scan_win32_installed();
            let _ = tx.send(SoftwareMsg::Apps(result));
        });
        self.poll_software_worker(
            cx,
            rx,
            seq,
            epoch,
            SoftwareMsg::Apps(Err(
                "El proceso de análisis de software finalizó inesperadamente".to_string(),
            )),
        );
    }

    pub fn software_search_updates(&mut self, cx: &mut Context<Self>) {
        if !self.data.software.loaded
            || matches!(
                self.data.software.phase,
                SoftwarePhase::Loading | SoftwarePhase::SearchingUpdates
            )
        {
            return;
        }
        let seq = {
            let software = &mut self.data.software;
            software.phase = SoftwarePhase::SearchingUpdates;
            software.update_error = None;
            software.task_seq = software.task_seq.wrapping_add(1);
            software.task_seq
        };
        let epoch = self.epoch;
        let (tx, rx) = mpsc::channel::<SoftwareMsg>();
        std::thread::spawn(move || {
            let result = software_engine::search_winget_updates();
            let _ = tx.send(SoftwareMsg::Updates(result));
        });
        self.poll_software_worker(
            cx,
            rx,
            seq,
            epoch,
            SoftwareMsg::Updates(Err(
                "La consulta a winget finalizó inesperadamente".to_string(),
            )),
        );
    }

    fn poll_software_worker(
        &mut self,
        cx: &mut Context<Self>,
        rx: mpsc::Receiver<SoftwareMsg>,
        seq: u64,
        epoch: u64,
        disconnected: SoftwareMsg,
    ) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(30))
                    .await;
                match rx.try_recv() {
                    Ok(msg) => {
                        let _ = this.update(cx, |app, cx| {
                            if app.epoch == epoch && app.data.software.task_seq == seq {
                                app.apply_software_msg(msg, cx);
                            }
                        });
                        break;
                    }
                    Err(TryRecvError::Empty) => continue,
                    Err(TryRecvError::Disconnected) => {
                        let fallback = disconnected.clone();
                        let _ = this.update(cx, |app, cx| {
                            if app.epoch == epoch && app.data.software.task_seq == seq {
                                app.apply_software_msg(fallback, cx);
                            }
                        });
                        break;
                    }
                }
            }
        })
        .detach();
    }

    fn apply_software_msg(&mut self, msg: SoftwareMsg, cx: &mut Context<Self>) {
        match msg {
            SoftwareMsg::Apps(Ok(apps)) => {
                let count = apps.len();
                {
                    let software = &mut self.data.software;
                    software.apps = apps;
                    software_engine::match_updates(&mut software.apps, &mut software.updates);
                    software.scanned_at = Some(software_engine::local_datetime());
                    software.loaded = true;
                    software.phase = SoftwarePhase::Ready;
                    software.last_error = None;
                }
                self.data.push_activity(
                    ActivityKind::Software,
                    format!("Análisis de software: {count} programas"),
                );
                cx.notify();
            }
            SoftwareMsg::Apps(Err(error)) => {
                {
                    let software = &mut self.data.software;
                    software.phase = SoftwarePhase::Ready;
                    software.last_error = Some(error.clone());
                }
                self.show_toast(
                    cx,
                    format!("No se pudo analizar el software instalado: {error}"),
                    true,
                );
                cx.notify();
            }
            SoftwareMsg::Updates(Ok(updates)) => {
                let count = updates.len();
                {
                    let software = &mut self.data.software;
                    software.updates = updates;
                    software_engine::match_updates(&mut software.apps, &mut software.updates);
                    software.checked_at = Some(software_engine::local_datetime());
                    software.update_error = None;
                    software.phase = SoftwarePhase::Ready;
                }
                self.data.push_activity(
                    ActivityKind::Software,
                    if count == 0 {
                        "winget: sin actualizaciones de software".to_string()
                    } else {
                        format!("winget: {count} actualizaciones de software detectadas")
                    },
                );
                self.show_toast(
                    cx,
                    if count == 0 {
                        "winget no detectó actualizaciones de software".to_string()
                    } else {
                        format!("{count} actualizaciones de software detectadas por winget")
                    },
                    false,
                );
                cx.notify();
            }
            SoftwareMsg::Updates(Err(error)) => {
                {
                    let software = &mut self.data.software;
                    software.phase = SoftwarePhase::Ready;
                    software.update_error = Some(error.clone());
                }
                self.show_toast(cx, format!("No se pudo consultar winget: {error}"), true);
                cx.notify();
            }
        }
    }

    pub fn software_export(&mut self, cx: &mut Context<Self>) {
        if !self.data.software.loaded {
            return;
        }
        let roots = software_engine::SoftwareRoots::production();
        match software_engine::export_csv(
            &roots,
            &self.data.software.apps,
            &self.data.software.updates,
        ) {
            Ok(path) => {
                let shown = path.display().to_string();
                self.data.software.report_path = Some(shown.clone());
                let file_name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| shown.clone());
                self.data.push_activity(
                    ActivityKind::Software,
                    format!("Informe de software exportado: {file_name}"),
                );
                self.show_toast(cx, format!("Informe exportado: {shown}"), false);
                cx.notify();
            }
            Err(error) => {
                self.show_toast(
                    cx,
                    format!("No se pudo exportar el informe: {error}"),
                    true,
                );
                cx.notify();
            }
        }
    }

    pub fn software_open_installed_apps(&mut self, cx: &mut Context<Self>) {
        match software_engine::open_installed_apps() {
            Ok(()) => self.show_toast(cx, "Abriendo Aplicaciones instaladas…", false),
            Err(error) => self.show_toast(
                cx,
                format!("No se pudo abrir Aplicaciones instaladas: {error}"),
                true,
            ),
        }
        cx.notify();
    }

    // -----------------------------------------------------------------------
    // Desfragmentador: read-only local volume inventory + Optimizar unidades
    // -----------------------------------------------------------------------

    pub fn storage_refresh(&mut self, cx: &mut Context<Self>) {
        if self.data.defrag.phase == StoragePhase::Loading {
            return;
        }
        let seq = {
            let defrag = &mut self.data.defrag;
            defrag.phase = StoragePhase::Loading;
            defrag.last_error = None;
            defrag.task_seq = defrag.task_seq.wrapping_add(1);
            defrag.task_seq
        };
        let epoch = self.epoch;
        let (tx, rx) = mpsc::channel::<StorageMsg>();
        std::thread::spawn(move || {
            let result = storage_engine::list_volumes(&storage_engine::Win32VolumeOps);
            let _ = tx.send(StorageMsg::Volumes(result));
        });
        self.poll_storage_worker(
            cx,
            rx,
            seq,
            epoch,
            StorageMsg::Volumes(Err(
                "El proceso de análisis de unidades finalizó inesperadamente".to_string(),
            )),
        );
    }

    fn poll_storage_worker(
        &mut self,
        cx: &mut Context<Self>,
        rx: mpsc::Receiver<StorageMsg>,
        seq: u64,
        epoch: u64,
        disconnected: StorageMsg,
    ) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(30))
                    .await;
                match rx.try_recv() {
                    Ok(msg) => {
                        let _ = this.update(cx, |app, cx| {
                            if app.epoch == epoch && app.data.defrag.task_seq == seq {
                                app.apply_storage_msg(msg, cx);
                            }
                        });
                        break;
                    }
                    Err(TryRecvError::Empty) => continue,
                    Err(TryRecvError::Disconnected) => {
                        let fallback = disconnected.clone();
                        let _ = this.update(cx, |app, cx| {
                            if app.epoch == epoch && app.data.defrag.task_seq == seq {
                                app.apply_storage_msg(fallback, cx);
                            }
                        });
                        break;
                    }
                }
            }
        })
        .detach();
    }

    fn apply_storage_msg(&mut self, msg: StorageMsg, cx: &mut Context<Self>) {
        match msg {
            StorageMsg::Volumes(Ok(volumes)) => {
                let count = volumes.len();
                let previous_id = self
                    .data
                    .defrag
                    .volumes
                    .get(self.data.defrag.selected)
                    .map(|v| v.id.clone());
                let selected = previous_id
                    .and_then(|id| volumes.iter().position(|v| v.id == id))
                    .unwrap_or(0);
                {
                    let defrag = &mut self.data.defrag;
                    defrag.volumes = volumes;
                    defrag.selected = selected;
                    defrag.scanned_at = Some(storage_engine::local_datetime());
                    defrag.loaded = true;
                    defrag.phase = StoragePhase::Ready;
                    defrag.last_error = None;
                }
                self.data.push_activity(
                    ActivityKind::Defrag,
                    if count == 0 {
                        "Unidades locales: sin unidades detectadas".to_string()
                    } else {
                        format!("Unidades locales analizadas: {count}")
                    },
                );
                cx.notify();
            }
            StorageMsg::Volumes(Err(error)) => {
                {
                    let defrag = &mut self.data.defrag;
                    defrag.phase = StoragePhase::Ready;
                    defrag.last_error = Some(error.clone());
                }
                self.show_toast(
                    cx,
                    format!("No se pudieron analizar las unidades: {error}"),
                    true,
                );
                cx.notify();
            }
        }
    }

    pub fn defrag_select(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.data.defrag.phase == StoragePhase::Loading
            || index >= self.data.defrag.volumes.len()
            || self.data.defrag.selected == index
        {
            return;
        }
        self.data.defrag.selected = index;
        cx.notify();
    }

    pub fn storage_export(&mut self, cx: &mut Context<Self>) {
        if !self.data.defrag.loaded {
            return;
        }
        let roots = storage_engine::StorageRoots::production();
        match storage_engine::export_csv(&roots, &self.data.defrag.volumes) {
            Ok(path) => {
                let shown = path.display().to_string();
                self.data.defrag.report_path = Some(shown.clone());
                let file_name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| shown.clone());
                self.data.push_activity(
                    ActivityKind::Defrag,
                    format!("Informe de unidades exportado: {file_name}"),
                );
                self.show_toast(cx, format!("Informe exportado: {shown}"), false);
                cx.notify();
            }
            Err(error) => {
                self.show_toast(
                    cx,
                    format!("No se pudo exportar el informe: {error}"),
                    true,
                );
                cx.notify();
            }
        }
    }

    pub fn storage_open_optimize_drives(&mut self, cx: &mut Context<Self>) {
        match storage_engine::open_optimize_drives() {
            Ok(()) => self.show_toast(cx, "Abriendo Optimizar unidades…", false),
            Err(error) => self.show_toast(
                cx,
                format!("No se pudo abrir Optimizar unidades: {error}"),
                true,
            ),
        }
        cx.notify();
    }

    // -----------------------------------------------------------------------
    // Recuperación real (Papelera de reciclaje del usuario)
    // -----------------------------------------------------------------------

    pub fn recovery_refresh(&mut self, cx: &mut Context<Self>) {
        if self.data.recovery.is_busy() {
            return;
        }
        let seq = {
            let recovery = &mut self.data.recovery;
            recovery.phase = RecoveryPhase::Scanning;
            recovery.last_error = None;
            recovery.scan_warning = None;
            recovery.restore_progress = (0, 0);
            recovery.task_seq = recovery.task_seq.wrapping_add(1);
            recovery.task_seq
        };
        let epoch = self.epoch;
        let (tx, rx) = mpsc::channel::<RecoveryMsg>();
        std::thread::spawn(move || {
            let result = recovery_engine::RecoveryRoots::production()
                .and_then(|roots| recovery_engine::scan_recycle_items(&roots));
            let _ = tx.send(RecoveryMsg::Scanned(result));
        });
        self.poll_recovery_messages(cx, rx, seq, epoch);
    }

    fn poll_recovery_messages(
        &mut self,
        cx: &mut Context<Self>,
        rx: mpsc::Receiver<RecoveryMsg>,
        seq: u64,
        epoch: u64,
    ) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(30))
                    .await;
                match rx.try_recv() {
                    Ok(msg) => {
                        let terminal = matches!(
                            &msg,
                            RecoveryMsg::Scanned(_) | RecoveryMsg::Restored(_)
                        );
                        let _ = this.update(cx, |app, cx| {
                            if app.epoch == epoch && app.data.recovery.task_seq == seq {
                                app.apply_recovery_msg(msg, cx);
                            }
                        });
                        if terminal {
                            break;
                        }
                    }
                    Err(TryRecvError::Empty) => continue,
                    Err(TryRecvError::Disconnected) => {
                        let _ = this.update(cx, |app, cx| {
                            if app.epoch != epoch || app.data.recovery.task_seq != seq {
                                return;
                            }
                            if app.data.recovery.phase == RecoveryPhase::Scanning {
                                app.apply_recovery_msg(
                                    RecoveryMsg::Scanned(Err(
                                        "El proceso de análisis de la Papelera finalizó inesperadamente"
                                            .to_string(),
                                    )),
                                    cx,
                                );
                            } else if app.data.recovery.phase == RecoveryPhase::Restoring {
                                app.apply_recovery_msg(
                                    RecoveryMsg::Restored(Err(
                                        "El proceso de restauración finalizó inesperadamente"
                                            .to_string(),
                                    )),
                                    cx,
                                );
                            }
                        });
                        break;
                    }
                }
            }
        })
        .detach();
    }

    fn apply_recovery_msg(&mut self, msg: RecoveryMsg, cx: &mut Context<Self>) {
        match msg {
            RecoveryMsg::Scanned(Ok(report)) => {
                let pending = report
                    .items
                    .iter()
                    .filter(|item| item.available && item.status == RecoveryItemStatus::Pending)
                    .count();
                let unavailable = report
                    .items
                    .iter()
                    .filter(|item| !item.available && item.status == RecoveryItemStatus::Pending)
                    .count();
                let warning =
                    (!report.warnings.is_empty()).then(|| report.warnings.join("; "));
                {
                    let recovery = &mut self.data.recovery;
                    recovery.items = report.items;
                    recovery.loaded = true;
                    recovery.scanned_at = Some(recovery_engine::local_datetime());
                    recovery.scan_warning = warning;
                    recovery.last_error = None;
                    recovery.phase = RecoveryPhase::Results;
                    recovery.restore_progress = (0, 0);
                    recovery.last_restored = 0;
                    recovery.last_failed = 0;
                    recovery.last_bytes = 0;
                }
                let text = if unavailable > 0 {
                    format!(
                        "Papelera analizada: {} recuperables, {} sin datos",
                        fmt_num(pending),
                        fmt_num(unavailable)
                    )
                } else {
                    format!("Papelera analizada: {} recuperables", fmt_num(pending))
                };
                self.data.push_activity(ActivityKind::Recovery, text);
                cx.notify();
            }
            RecoveryMsg::Scanned(Err(error)) => {
                {
                    let recovery = &mut self.data.recovery;
                    recovery.phase = if recovery.loaded {
                        RecoveryPhase::Results
                    } else {
                        RecoveryPhase::Idle
                    };
                    recovery.last_error = Some(error.clone());
                    recovery.restore_progress = (0, 0);
                }
                self.show_toast(
                    cx,
                    format!("No se pudo analizar la Papelera de reciclaje: {error}"),
                    true,
                );
                cx.notify();
            }
            RecoveryMsg::RestoreProgress(done, total) => {
                if self.data.recovery.phase == RecoveryPhase::Restoring {
                    self.data.recovery.restore_progress = (done, total);
                    cx.notify();
                }
            }
            RecoveryMsg::Restored(Ok(outcomes)) => {
                let total = outcomes.len();
                let mut restored = 0usize;
                let mut failed = 0usize;
                let mut bytes = 0u64;
                {
                    let recovery = &mut self.data.recovery;
                    for outcome in outcomes {
                        let Some(item) =
                            recovery.items.iter_mut().find(|item| item.id == outcome.id)
                        else {
                            continue;
                        };
                        match outcome.result {
                            Ok(restored_file) => {
                                item.status = RecoveryItemStatus::Restored {
                                    destination: restored_file.destination,
                                };
                                item.checked = false;
                                item.available = false;
                                restored += 1;
                                bytes += restored_file.bytes;
                            }
                            Err(error) => {
                                item.status = RecoveryItemStatus::Failed(error);
                                item.checked = false;
                                failed += 1;
                            }
                        }
                    }
                    recovery.last_restored = restored;
                    recovery.last_failed = failed;
                    recovery.last_bytes = bytes;
                    recovery.restore_progress = (total, total);
                    recovery.phase = RecoveryPhase::Done;
                    recovery.last_error = None;
                }
                let activity = if failed > 0 {
                    format!(
                        "Recuperación: {} restaurados ({}), {} con error",
                        fmt_num(restored),
                        fmt_bytes(bytes),
                        fmt_num(failed)
                    )
                } else {
                    format!(
                        "Recuperación: {} archivos restaurados ({})",
                        fmt_num(restored),
                        fmt_bytes(bytes)
                    )
                };
                self.data.push_activity(ActivityKind::Recovery, activity);
                let (toast, bad) = if failed == 0 {
                    (
                        format!(
                            "Se restauraron {} archivos ({})",
                            fmt_num(restored),
                            fmt_bytes(bytes)
                        ),
                        false,
                    )
                } else if restored > 0 {
                    (
                        format!(
                            "Se restauraron {} archivos ({}); {} con error",
                            fmt_num(restored),
                            fmt_bytes(bytes),
                            fmt_num(failed)
                        ),
                        true,
                    )
                } else {
                    (
                        format!(
                            "No se pudo restaurar ningún archivo; {} con error",
                            fmt_num(failed)
                        ),
                        true,
                    )
                };
                self.show_toast(cx, toast, bad);
                cx.notify();
            }
            RecoveryMsg::Restored(Err(error)) => {
                {
                    let recovery = &mut self.data.recovery;
                    recovery.phase = if recovery.loaded {
                        RecoveryPhase::Results
                    } else {
                        RecoveryPhase::Idle
                    };
                    recovery.last_error = Some(error.clone());
                    recovery.restore_progress = (0, 0);
                }
                self.show_toast(cx, format!("No se pudo restaurar: {error}"), true);
                cx.notify();
            }
        }
    }

    pub fn recovery_set_location(&mut self, location: RecoveryLocation, cx: &mut Context<Self>) {
        if self.data.recovery.is_busy() || self.data.recovery.location == location {
            return;
        }
        self.data.recovery.location = location;
        cx.notify();
    }

    pub fn recovery_set_filter(&mut self, filter: Option<FileKind>, cx: &mut Context<Self>) {
        if self.data.recovery.is_busy() || self.data.recovery.filter == filter {
            return;
        }
        self.data.recovery.filter = filter;
        cx.notify();
    }

    pub fn recovery_set_destination(
        &mut self,
        destination: RecoveryDestination,
        cx: &mut Context<Self>,
    ) {
        if self.data.recovery.is_busy() || self.data.recovery.destination == destination {
            return;
        }
        self.data.recovery.destination = destination;
        cx.notify();
    }

    pub fn recovery_toggle_file(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.data.recovery.phase != RecoveryPhase::Results {
            return;
        }
        let allowed = {
            let recovery = &self.data.recovery;
            recovery
                .items
                .get(index)
                .is_some_and(|item| recovery.is_visible(item) && RecoveryState::is_selectable(item))
        };
        if !allowed {
            return;
        }
        self.data.recovery.items[index].checked = !self.data.recovery.items[index].checked;
        cx.notify();
    }

    pub fn recovery_toggle_all(&mut self, cx: &mut Context<Self>) {
        if self.data.recovery.phase != RecoveryPhase::Results {
            return;
        }
        let visible: Vec<usize> = {
            let recovery = &self.data.recovery;
            recovery
                .items
                .iter()
                .enumerate()
                .filter(|(_, item)| recovery.is_visible(item) && RecoveryState::is_selectable(item))
                .map(|(index, _)| index)
                .collect()
        };
        if visible.is_empty() {
            return;
        }
        let recovery = &mut self.data.recovery;
        let all_checked = visible.iter().all(|&index| recovery.items[index].checked);
        for index in visible {
            recovery.items[index].checked = !all_checked;
        }
        cx.notify();
    }

    pub fn recovery_restore(&mut self, cx: &mut Context<Self>) {
        if self.data.recovery.is_busy() || self.data.recovery.phase != RecoveryPhase::Results {
            return;
        }
        let ids: Vec<String> = {
            let recovery = &self.data.recovery;
            recovery
                .items
                .iter()
                .filter(|item| {
                    recovery.is_visible(item)
                        && item.checked
                        && RecoveryState::is_selectable(item)
                })
                .map(|item| item.id.clone())
                .collect()
        };
        if ids.is_empty() {
            return;
        }
        let destination = self.data.recovery.destination;
        let seq = {
            let recovery = &mut self.data.recovery;
            recovery.phase = RecoveryPhase::Restoring;
            recovery.restore_progress = (0, ids.len());
            recovery.last_error = None;
            recovery.last_restored = 0;
            recovery.last_failed = 0;
            recovery.last_bytes = 0;
            recovery.task_seq = recovery.task_seq.wrapping_add(1);
            recovery.task_seq
        };
        let epoch = self.epoch;
        let (tx, rx) = mpsc::channel::<RecoveryMsg>();
        std::thread::spawn(move || {
            let result = recovery_engine::RecoveryRoots::production().and_then(|roots| {
                recovery_engine::restore_items(
                    &roots,
                    &ids,
                    destination,
                    &mut |done, total| {
                        let _ = tx.send(RecoveryMsg::RestoreProgress(done, total));
                    },
                )
            });
            let _ = tx.send(RecoveryMsg::Restored(result));
        });
        self.poll_recovery_messages(cx, rx, seq, epoch);
    }

    // -----------------------------------------------------------------------
    // Speccy: información real del sistema en vivo y en solo lectura
    // -----------------------------------------------------------------------

    pub fn speccy_refresh(&mut self, cx: &mut Context<Self>) {
        if self.data.speccy.is_busy() {
            return;
        }
        let seq = {
            let speccy = &mut self.data.speccy;
            speccy.phase = SpeccyPhase::Loading;
            speccy.last_error = None;
            speccy.task_seq = speccy.task_seq.wrapping_add(1);
            speccy.task_seq
        };
        let epoch = self.epoch;
        let (tx, rx) = mpsc::channel::<SpeccyMsg>();
        std::thread::spawn(move || {
            let result = speccy_engine::collect_live_system();
            let _ = tx.send(SpeccyMsg::Collected(result));
        });
        self.poll_speccy_worker(cx, rx, seq, epoch);
    }

    fn poll_speccy_worker(
        &mut self,
        cx: &mut Context<Self>,
        rx: mpsc::Receiver<SpeccyMsg>,
        seq: u64,
        epoch: u64,
    ) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(30))
                    .await;
                match rx.try_recv() {
                    Ok(msg) => {
                        let _ = this.update(cx, |app, cx| {
                            if app.epoch == epoch && app.data.speccy.task_seq == seq {
                                app.apply_speccy_msg(msg, cx);
                            }
                        });
                        break;
                    }
                    Err(TryRecvError::Empty) => continue,
                    Err(TryRecvError::Disconnected) => {
                        let _ = this.update(cx, |app, cx| {
                            if app.epoch == epoch && app.data.speccy.task_seq == seq {
                                app.apply_speccy_msg(
                                    SpeccyMsg::Collected(Err(
                                        "La lectura de información del sistema finalizó inesperadamente"
                                            .to_string(),
                                    )),
                                    cx,
                                );
                            }
                        });
                        break;
                    }
                }
            }
        })
        .detach();
    }

    fn apply_speccy_msg(&mut self, msg: SpeccyMsg, cx: &mut Context<Self>) {
        match msg {
            SpeccyMsg::Collected(Ok(info)) => {
                {
                    let speccy = &mut self.data.speccy;
                    speccy.info = Some(info);
                    speccy.refreshed_at = Some(speccy_engine::local_datetime());
                    speccy.phase = SpeccyPhase::Ready;
                    speccy.last_error = None;
                }
                self.data
                    .push_activity(ActivityKind::Speccy, "Información del sistema actualizada");
                cx.notify();
            }
            SpeccyMsg::Collected(Err(error)) => {
                {
                    let speccy = &mut self.data.speccy;
                    speccy.phase = if speccy.info.is_some() {
                        SpeccyPhase::Ready
                    } else {
                        SpeccyPhase::Idle
                    };
                    speccy.last_error = Some(error.clone());
                }
                self.show_toast(
                    cx,
                    format!("No se pudo leer la información del sistema: {error}"),
                    true,
                );
                cx.notify();
            }
        }
    }

    // -----------------------------------------------------------------------
    // Settings
    // -----------------------------------------------------------------------

    pub fn toggle_setting(&mut self, key: SettingKey, cx: &mut Context<Self>) {
        let previous = self.data.settings.clone();
        {
            let s = &mut self.data.settings;
            match key {
                SettingKey::RegistryBackup => s.registry_backup = !s.registry_backup,
                SettingKey::AutoAnalyzeOnStart => {
                    s.auto_analyze_on_start = !s.auto_analyze_on_start
                }
                SettingKey::ShowSplash => s.show_splash = !s.show_splash,
                SettingKey::DashboardShowAdvice => {
                    s.dashboard_show_advice = !s.dashboard_show_advice
                }
                SettingKey::DashboardShowActivity => {
                    s.dashboard_show_activity = !s.dashboard_show_activity
                }
            }
        }
        let values = self.data.settings.to_values();
        let result = match settings_engine::SettingsRoots::production() {
            Some(roots) => settings_engine::save_settings(&roots, &values),
            None => Err(
                "no se pudo resolver %LOCALAPPDATA% para guardar la configuración".to_string(),
            ),
        };
        if let Err(error) = result {
            self.data.settings = previous;
            self.show_toast(
                cx,
                format!("No se pudo guardar la configuración: {error}"),
                true,
            );
        }
        cx.notify();
    }

    // -----------------------------------------------------------------------
    // Chrome: sidebar, header, toast, modal
    // -----------------------------------------------------------------------

    fn nav_badge(&self, page: Page) -> Option<String> {
        let count = match page {
            Page::Registry => self.data.registry_remaining(),
            Page::Drivers => self.data.drivers.issue_count(),
            Page::Software => self.data.software.issue_count(),
            _ => 0,
        };
        (count > 0).then(|| count.to_string())
    }

    fn nav_item(&self, page: Page, cx: &mut Context<Self>) -> AnyElement {
        let active = self.page == page;
        let badge = self.nav_badge(page);
        let mut el = div()
            .id(SharedString::from(format!("nav-{page:?}")))
            .flex()
            .items_center()
            .gap_3()
            .px_3()
            .py(px(8.))
            .rounded_lg()
            .cursor_pointer()
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM);
        if active {
            el = el.bg(rgb(t::SIDEBAR_ACTIVE)).text_color(rgb(0xFFFFFF));
        } else {
            el = el
                .text_color(rgb(t::SIDEBAR_TEXT))
                .hover(|s| s.bg(rgb(t::SIDEBAR_HOVER)).text_color(rgb(0xFFFFFF)));
        }
        el = el
            .on_click(cx.listener(
                move |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                    this.navigate(page, cx);
                },
            ))
            .child(
                div()
                    .flex_none()
                    .w(px(20.))
                    .flex()
                    .justify_center()
                    .text_size(px(13.))
                    .text_color(rgb(if active { t::ACCENT } else { t::SIDEBAR_LABEL }))
                    .child(page.nav_icon()),
            )
            .child(div().flex_1().min_w_0().truncate().child(page.nav_label()));
        if let Some(badge) = badge {
            el = el.child(
                div()
                    .flex_none()
                    .px(px(6.))
                    .py(px(1.))
                    .rounded_full()
                    .bg(rgb(t::ACCENT))
                    .text_color(rgb(0xFFFFFF))
                    .text_size(px(10.))
                    .font_weight(FontWeight::BOLD)
                    .child(badge),
            );
        }
        el.into_any_element()
    }

    fn group_label(title: &'static str) -> AnyElement {
        div()
            .px_3()
            .pt(px(12.))
            .pb(px(4.))
            .text_size(px(10.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(t::SIDEBAR_LABEL))
            .child(title)
            .into_any_element()
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> AnyElement {
        let brand = div()
            .flex_none()
            .px(px(20.))
            .pt(px(16.))
            .pb(px(8.))
            .flex()
            .items_center()
            .gap_3()
            .child(logo(38.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_size(px(17.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(0xFFFFFF))
                                    .child(brand::APP_NAME),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(t::ACCENT))
                            .child(brand::APP_SIDEBAR_TAGLINE),
                    ),
            );

        let mut nav = div().flex().flex_col().gap(px(1.)).px(px(12.));
        nav = nav
            .child(Self::group_label("PRINCIPAL"))
            .child(self.nav_item(Page::Dashboard, cx))
            .child(Self::group_label("LIMPIEZA"))
            .child(self.nav_item(Page::Clean, cx))
            .child(self.nav_item(Page::Registry, cx))
            .child(self.nav_item(Page::Performance, cx))
            .child(self.nav_item(Page::Drivers, cx))
            .child(self.nav_item(Page::Software, cx))
            .child(Self::group_label("HERRAMIENTAS"))
            .child(self.nav_item(Page::Defrag, cx))
            .child(self.nav_item(Page::Recovery, cx))
            .child(self.nav_item(Page::Speccy, cx))
            .child(Self::group_label("SISTEMA"))
            .child(self.nav_item(Page::Settings, cx));

        let footer = div()
            .flex_none()
            .px(px(16.))
            .py(px(12.))
            .border_t_1()
            .border_color(rgb(t::SIDEBAR_BORDER))
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px(px(10.))
                    .py(px(7.))
                    .rounded_lg()
                    .bg(rgb(0x1B222C))
                    .child(logo(26.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(0xFFFFFF))
                                    .child(format!("{} v{}", brand::APP_NAME, brand::APP_VERSION)),
                            )
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(rgb(t::SIDEBAR_TEXT))
                                    .child(brand::APP_LICENSE_LABEL),
                            ),
                    ),
            )
            .child(
                div()
                    .text_size(px(10.))
                    .text_color(rgb(t::SIDEBAR_FAINT))
                    .child("Sin cuentas ni claves · 100 % local"),
            );

        div()
            .flex_none()
            .w(px(240.))
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(t::SIDEBAR))
            .child(brand)
            .child(
                div()
                    .id("sidebar-nav")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(nav),
            )
            .child(footer)
            .into_any_element()
    }

    fn render_header(&self, cx: &mut Context<Self>) -> AnyElement {
        let score = self.data.health_score();
        let score_color = AppData::health_color(score);
        let soft = if score >= 85 {
            t::GREEN_SOFT
        } else if score >= 60 {
            t::AMBER_SOFT
        } else {
            t::RED_SOFT
        };
        div()
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .px(px(28.))
            .pt(px(22.))
            .pb(px(16.))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(24.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(t::TEXT))
                            .child(self.page.title()),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(rgb(t::TEXT_MUTED))
                            .child(self.page.subtitle()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("header-health")
                            .flex()
                            .items_center()
                            .gap_2()
                            .px(px(10.))
                            .py(px(6.))
                            .rounded_full()
                            .bg(rgb(soft))
                            .cursor_pointer()
                            .on_click(cx.listener(
                                |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                                    this.navigate(Page::Dashboard, cx);
                                },
                            ))
                            .child(w::dot(score_color, 7.0))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(t::TEXT))
                                    .child(format!("Salud {score}/100")),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn render_toast(&self) -> Option<AnyElement> {
        let message = self.toast.as_ref()?;
        let bad = self.toast_bad;
        let (icon, color) = if bad {
            ("!", t::AMBER)
        } else {
            ("✓", t::GREEN)
        };
        Some(
            div()
                .absolute()
                .bottom(px(22.))
                .right(px(26.))
                .flex()
                .items_center()
                .gap_3()
                .pl(px(12.))
                .pr(px(18.))
                .py(px(11.))
                .rounded_xl()
                .bg(rgb(0x18202B))
                .shadow_xl()
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(24.))
                        .rounded_full()
                        .bg(rgb(color))
                        .text_color(rgb(0xFFFFFF))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .child(icon),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(0xF3F5F8))
                        .child(message.clone()),
                )
                .into_any_element(),
        )
    }

    fn render_registry_modal(&self, cx: &mut Context<Self>) -> AnyElement {
        let count = self.data.registry.selected_count();
        let pending = self.data.registry.pending_count();
        let backup_dir = registry_engine::RegistryRoots::production().backup_dir;
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0x0B1220).alpha(0.5))
            .occlude()
            .child(
                div()
                    .w(px(470.))
                    .bg(rgb(t::CARD))
                    .rounded_xl()
                    .shadow_xl()
                    .p_6()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(w::icon_chip("⚠", t::AMBER, t::AMBER_SOFT, 40.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(17.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(t::TEXT))
                                            .child("Confirmar corrección del registro"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(rgb(t::TEXT_MUTED))
                                            .child("Copia de seguridad obligatoria antes de modificar HKCU"),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(rgb(t::TEXT_MUTED))
                            .child(format!(
                                "Se modificarán realmente {count} de {pending} incidencias pendientes en HKEY_CURRENT_USER. Antes de borrar se exportará una copia .reg a {}. Si la copia falla no se eliminará nada; si alguna corrección falla, el resto continuará y se mostrará como parcial. Esta acción no se puede deshacer desde la aplicación.",
                                backup_dir.display()
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(btn_secondary(
                                "reg-cancel",
                                "Cancelar",
                                true,
                                cx.listener(|this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                                    this.registry_cancel_fix(cx);
                                }),
                            ))
                            .child(btn_primary(
                                "reg-confirm",
                                "Crear copia y corregir",
                                true,
                                cx.listener(|this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                                    this.registry_confirm_fix(cx);
                                }),
                            )),
                    ),
            )
            .into_any_element()
    }

    fn render_clean_modal(&self, cx: &mut Context<Self>) -> AnyElement {
        let (items, files, bytes) = self.data.clean.selected();
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0x0B1220).alpha(0.5))
            .occlude()
            .child(
                div()
                    .w(px(470.))
                    .bg(rgb(t::CARD))
                    .rounded_xl()
                    .shadow_xl()
                    .p_6()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(w::icon_chip("✦", t::ACCENT, t::ACCENT_SOFT, 40.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_size(px(17.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(t::TEXT))
                                            .child("Confirmar limpieza personalizada"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(rgb(t::TEXT_MUTED))
                                            .child("Se limpiarán archivos reales de tu usuario"),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(rgb(t::TEXT_MUTED))
                            .child(format!(
                                "Se eliminarán permanentemente {} archivos ({}) de {} elementos seleccionados. Esta acción borra archivos reales de tu usuario y no se puede deshacer. Los archivos bloqueados o sin permisos se omitirán y se mostrarán como fallidos.",
                                fmt_num(files as usize),
                                fmt_bytes(bytes),
                                fmt_num(items)
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(btn_secondary(
                                "clean-cancel-modal",
                                "Cancelar",
                                true,
                                cx.listener(
                                    |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                                        this.clean_cancel_run(cx);
                                    },
                                ),
                            ))
                            .child(btn_primary(
                                "clean-confirm-modal",
                                "Limpiar ahora",
                                true,
                                cx.listener(
                                    |this: &mut PulcroApp, _: &ClickEvent, _: &mut Window, cx| {
                                        this.clean_confirm_run(cx);
                                    },
                                ),
                            )),
                    ),
            )
            .into_any_element()
    }
}

impl Render for PulcroApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.splash_active {
            return pages::splash::render(self.splash_frame);
        }
        let content = pages::render(self, cx);
        let sidebar = self.render_sidebar(cx);
        let header = self.render_header(cx);
        let toast = self.render_toast();
        let modal = if self.data.registry.confirm_open {
            Some(self.render_registry_modal(cx))
        } else {
            None
        };
        let clean_modal = if self.data.clean.confirm_open {
            Some(self.render_clean_modal(cx))
        } else {
            None
        };

        let mut root = div()
            .id("app-root")
            .relative()
            .flex()
            .size_full()
            .bg(rgb(t::BG))
            .text_color(rgb(t::TEXT))
            .font_family("Segoe UI")
            .child(sidebar)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(header)
                    .child(
                        div()
                            .id("page-scroll")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .px(px(28.))
                            .pb(px(28.))
                            .pt(px(4.))
                            .child(div().w_full().max_w(px(1180.)).child(content)),
                    ),
            );
        if let Some(toast) = toast {
            root = root.child(toast);
        }
        if let Some(modal) = modal {
            root = root.child(modal);
        }
        if let Some(modal) = clean_modal {
            root = root.child(modal);
        }
        root.into_any_element()
    }
}
