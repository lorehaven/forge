pub mod gpu;
pub mod instances;
pub mod models;
pub mod ui;

struct FeatureFlags {
    models_dashboard: bool,
    inference_management: bool,
}

static FEATURE_FLAGS: std::sync::LazyLock<FeatureFlags> =
    std::sync::LazyLock::new(|| FeatureFlags {
        models_dashboard: feature_enabled("FEATURE_MODELS_DASHBOARD_ENABLED", false),
        // FEATURE_VLLM_MANAGEMENT_ENABLED is the name before the rename.
        inference_management: feature_enabled(
            if std::env::var("FEATURE_INFERENCE_MANAGEMENT_ENABLED").is_ok() {
                "FEATURE_INFERENCE_MANAGEMENT_ENABLED"
            } else {
                "FEATURE_VLLM_MANAGEMENT_ENABLED"
            },
            false,
        ),
    });

fn feature_enabled(name: &str, default: bool) -> bool {
    match quench_core::env::get_or(name, if default { "true" } else { "false" })
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "1" | "true" | "yes" | "on" => true,
        "0" | "false" | "no" | "off" => false,
        _ => default,
    }
}

#[must_use]
pub fn models_dashboard_enabled() -> bool {
    FEATURE_FLAGS.models_dashboard
}

#[must_use]
pub fn inference_management_enabled() -> bool {
    FEATURE_FLAGS.inference_management
}
