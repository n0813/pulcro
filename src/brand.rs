//! Brand identity constants for Pulcro (GPUI-free).

pub const APP_NAME: &str = "Pulcro";
pub const APP_TAGLINE: &str = "Limpieza, rendimiento y diagnóstico para Windows";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const APP_ID: &str = "pulcro";
pub const DATA_DIR_NAME: &str = "Pulcro";
pub const WINDOW_TITLE: &str = "Pulcro";
pub const APP_LICENSE_LABEL: &str = "Software libre · licencia MIT";
pub const APP_SIDEBAR_TAGLINE: &str = "LIMPIEZA LIBRE";
pub const ENV_PAGE: &str = "PULCRO_PAGE";
pub const ENV_PAGE_LEGACY: &str = "CCLEANER_MOCK_PAGE";
pub const ENV_NO_SPLASH: &str = "PULCRO_NO_SPLASH";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brand_constants_describe_free_pulcro_identity() {
        assert_eq!(APP_NAME, "Pulcro");
        assert_eq!(APP_ID, "pulcro");
        assert_eq!(APP_VERSION, "1.0.0");
        assert_eq!(DATA_DIR_NAME, "Pulcro");
        assert!(!APP_TAGLINE.is_empty());
        assert!(APP_LICENSE_LABEL.contains("MIT"));
        for value in [
            APP_NAME,
            APP_TAGLINE,
            APP_VERSION,
            APP_ID,
            DATA_DIR_NAME,
            WINDOW_TITLE,
            APP_LICENSE_LABEL,
            APP_SIDEBAR_TAGLINE,
        ] {
            let lower = value.to_ascii_lowercase();
            assert!(!lower.contains("ccleaner"));
            assert!(!lower.contains("professional"));
            assert!(!lower.contains("plus"));
        }
    }
}
