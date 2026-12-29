//! Persistent local preferences for Pulcro (`%LOCALAPPDATA%\Pulcro\settings.ini`).
//!
//! Production resolves the real LocalAppData known folder; tests inject
//! temporary file paths and never touch the user's configuration.

use std::fs;
use std::path::PathBuf;

use crate::brand;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsValues {
    pub registry_backup: bool,
    pub auto_analyze_on_start: bool,
    pub show_splash: bool,
    pub dashboard_show_advice: bool,
    pub dashboard_show_activity: bool,
}

impl Default for SettingsValues {
    fn default() -> Self {
        Self {
            registry_backup: true,
            auto_analyze_on_start: false,
            show_splash: true,
            dashboard_show_advice: true,
            dashboard_show_activity: true,
        }
    }
}

pub struct SettingsRoots {
    pub file_path: PathBuf,
}

impl SettingsRoots {
    /// Production path: `%LOCALAPPDATA%\Pulcro\settings.ini`.
    pub fn production() -> Option<Self> {
        let local = known_folder(&windows::Win32::UI::Shell::FOLDERID_LocalAppData)?;
        Some(Self {
            file_path: local.join(brand::DATA_DIR_NAME).join("settings.ini"),
        })
    }
}

fn known_folder(id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        use windows::Win32::System::Com::CoTaskMemFree;
        use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};
        let pw = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = pw.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(pw.0 as *const core::ffi::c_void));
        path
    }
}

fn flag_text(value: bool) -> &'static str {
    if value { "1" } else { "0" }
}

pub fn parse_settings(text: &str) -> SettingsValues {
    let mut values = SettingsValues::default();
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let Some((key, raw_value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let raw_value = raw_value.trim().to_ascii_lowercase();
        let flag = match raw_value.as_str() {
            "1" | "true" => true,
            "0" | "false" => false,
            _ => continue,
        };
        match key {
            "registry_backup" => values.registry_backup = flag,
            "auto_analyze_on_start" => values.auto_analyze_on_start = flag,
            "show_splash" => values.show_splash = flag,
            "dashboard_show_advice" => values.dashboard_show_advice = flag,
            "dashboard_show_activity" => values.dashboard_show_activity = flag,
            _ => {}
        }
    }
    values
}

pub fn serialize_settings(values: &SettingsValues) -> String {
    format!(
        "# {} settings\nversion=1\nregistry_backup={}\nauto_analyze_on_start={}\nshow_splash={}\ndashboard_show_advice={}\ndashboard_show_activity={}\n",
        brand::APP_NAME,
        flag_text(values.registry_backup),
        flag_text(values.auto_analyze_on_start),
        flag_text(values.show_splash),
        flag_text(values.dashboard_show_advice),
        flag_text(values.dashboard_show_activity),
    )
}

pub fn load_settings(roots: &SettingsRoots) -> Result<SettingsValues, String> {
    match fs::read_to_string(&roots.file_path) {
        Ok(text) => Ok(parse_settings(&text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Ok(SettingsValues::default())
        }
        Err(error) => Err(format!("No se pudo leer la configuración: {error}")),
    }
}

pub fn save_settings(roots: &SettingsRoots, values: &SettingsValues) -> Result<(), String> {
    let Some(parent) = roots.file_path.parent() else {
        return Err("La ruta de configuración no tiene carpeta".to_string());
    };
    fs::create_dir_all(parent)
        .map_err(|error| format!("No se pudo crear la carpeta de configuración: {error}"))?;
    let temp_path = roots.file_path.with_extension("ini.tmp");
    let text = serialize_settings(values);
    if let Err(error) = fs::write(&temp_path, text.as_bytes()) {
        let _ = fs::remove_file(&temp_path);
        return Err(format!("No se pudo guardar la configuración: {error}"));
    }
    if let Err(error) = fs::rename(&temp_path, &roots.file_path) {
        let _ = fs::remove_file(&temp_path);
        return Err(format!("No se pudo guardar la configuración: {error}"));
    }
    Ok(())
}

pub fn reset_settings(roots: &SettingsRoots) -> Result<(), String> {
    save_settings(roots, &SettingsValues::default())
}

pub fn should_show_splash(values: &SettingsValues, no_splash_env: Option<&str>) -> bool {
    if !values.show_splash {
        return false;
    }
    let disabled_by_env = no_splash_env.is_some_and(|value| {
        matches!(value.trim().to_ascii_lowercase().as_str(), "1" | "true")
    });
    !disabled_by_env
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TestDir {
        path: PathBuf,
    }

    impl TestDir {
        fn new(label: &str) -> Self {
            let count = COUNTER.fetch_add(1, Ordering::Relaxed);
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0);
            let path = std::env::temp_dir().join(format!(
                "pulcro_settings_test_{label}_{}_{}_{}",
                std::process::id(),
                count,
                nanos
            ));
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }

        fn roots(&self) -> SettingsRoots {
            SettingsRoots {
                file_path: self.path.join("Pulcro").join("settings.ini"),
            }
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn defaults_and_serialization_roundtrip_deterministically() {
        let defaults = SettingsValues::default();
        assert!(defaults.registry_backup);
        assert!(!defaults.auto_analyze_on_start);
        assert!(defaults.show_splash);
        assert!(defaults.dashboard_show_advice);
        assert!(defaults.dashboard_show_activity);

        let text = serialize_settings(&defaults);
        assert!(text.starts_with("# Pulcro settings\nversion=1\n"));
        assert!(text.ends_with('\n'));
        assert_eq!(parse_settings(&text), defaults);
        assert_eq!(serialize_settings(&parse_settings(&text)), text);

        let custom = SettingsValues {
            registry_backup: false,
            auto_analyze_on_start: true,
            show_splash: false,
            dashboard_show_advice: false,
            dashboard_show_activity: true,
        };
        assert_eq!(parse_settings(&serialize_settings(&custom)), custom);
    }

    #[test]
    fn parser_is_tolerant_to_comments_unknown_keys_and_corrupt_lines() {
        let parsed = parse_settings(
            "# comment\r\n; other\r\n\r\nversion=1\r\nunknown_key=1\r\nwithout_equals\r\n\
             registry_backup=TRUE\r\nshow_splash=0\r\n\
             dashboard_show_advice=maybe\r\n=1\r\nregistry_backup=false\r\n\
             dashboard_show_activity = True \r\n",
        );
        assert!(!parsed.registry_backup);
        assert!(!parsed.auto_analyze_on_start);
        assert!(!parsed.show_splash);
        assert!(parsed.dashboard_show_advice);
        assert!(parsed.dashboard_show_activity);
        assert_eq!(parse_settings(""), SettingsValues::default());
        assert_eq!(parse_settings("===\n=0\n\u{0}\n"), SettingsValues::default());
    }

    #[test]
    fn load_save_and_reset_use_only_injected_temp_files() {
        let sandbox = TestDir::new("io");
        let roots = sandbox.roots();
        assert_eq!(load_settings(&roots).unwrap(), SettingsValues::default());

        let values = SettingsValues {
            registry_backup: false,
            auto_analyze_on_start: true,
            show_splash: false,
            dashboard_show_advice: false,
            dashboard_show_activity: false,
        };
        save_settings(&roots, &values).unwrap();
        assert!(roots.file_path.exists());
        assert!(!roots.file_path.with_extension("ini.tmp").exists());
        assert_eq!(load_settings(&roots).unwrap(), values);

        // Saving again replaces the existing file without leftovers.
        let second = SettingsValues {
            registry_backup: true,
            auto_analyze_on_start: true,
            show_splash: true,
            dashboard_show_advice: false,
            dashboard_show_activity: true,
        };
        save_settings(&roots, &second).unwrap();
        assert_eq!(load_settings(&roots).unwrap(), second);
        assert!(!roots.file_path.with_extension("ini.tmp").exists());

        reset_settings(&roots).unwrap();
        assert_eq!(load_settings(&roots).unwrap(), SettingsValues::default());
        assert!(!roots.file_path.with_extension("ini.tmp").exists());
    }

    #[test]
    fn io_errors_are_reported_without_panics_and_leave_no_temp() {
        let sandbox = TestDir::new("errors");
        let blocked_file = sandbox.path.join("not_a_dir");
        fs::write(&blocked_file, b"file").unwrap();
        let roots = SettingsRoots {
            file_path: blocked_file.join("Pulcro").join("settings.ini"),
        };
        let error = save_settings(&roots, &SettingsValues::default()).unwrap_err();
        assert!(error.contains("configuración"), "unexpected error: {error}");

        let directory_path = sandbox.path.join("settings_is_directory");
        fs::create_dir_all(&directory_path).unwrap();
        let read_error = load_settings(&SettingsRoots {
            file_path: directory_path.clone(),
        })
        .unwrap_err();
        assert!(read_error.contains("configuración"), "unexpected error: {read_error}");

        let temp_after = directory_path.with_extension("ini.tmp");
        assert!(!temp_after.exists());
    }

    #[test]
    fn splash_visibility_respects_setting_and_environment() {
        let defaults = SettingsValues::default();
        assert!(should_show_splash(&defaults, None));
        assert!(should_show_splash(&defaults, Some("")));
        assert!(should_show_splash(&defaults, Some("0")));
        assert!(!should_show_splash(&defaults, Some("1")));
        assert!(!should_show_splash(&defaults, Some("true")));
        assert!(!should_show_splash(&defaults, Some(" TRUE ")));
        assert!(should_show_splash(&defaults, Some("false")));

        let hidden = SettingsValues {
            show_splash: false,
            ..SettingsValues::default()
        };
        assert!(!should_show_splash(&hidden, None));
        assert!(!should_show_splash(&hidden, Some("0")));
    }
}
