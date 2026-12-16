use serde::{Deserialize, Serialize};

/// Plugin config — what operators write under `plugins[<name>].config:` in the wiring YAML.
/// This is the interface between ASAGO's generator and the PPE host.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NemoCheckConfig {
    /// Where the NeMo Guardrails server runs.
    pub nemo_url: String,

    /// Which ASAGO-recommended config to enforce (the folder name the deploy step loads).
    pub config_id: String,

    /// Which rails to trigger. Defaults to input checks.
    #[serde(default = "default_rail_types")]
    pub rail_types: Vec<String>,

    /// Callout budget in milliseconds. On timeout the request is denied (fail closed).
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u64,
}

fn default_rail_types() -> Vec<String> {
    vec!["input".to_owned()]
}

fn default_timeout_ms() -> u64 {
    5000
}
