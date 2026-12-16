use std::collections::HashMap;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::Value;

use praxis_policy::praxis_policy_core::cmf::{CmfHook, ContentPart, Message, MessagePayload};
use praxis_policy::praxis_policy_core::context::PluginContext;
use praxis_policy::praxis_policy_core::error::{PluginError, PluginViolation};
use praxis_policy::praxis_policy_core::hooks::payload::Extensions;
use praxis_policy::praxis_policy_core::hooks::trait_def::{HookHandler, PluginResult};
use praxis_policy::praxis_policy_core::plugin::{Plugin, PluginConfig};

use crate::nemo::config::NemoCheckConfig;

/// CMF plugin that asks a NeMo Guardrails server whether the configured guardrails
/// block the current message, and denies on "blocked".
///
/// Encoded rules (so operators can't misconfigure them):
/// - Only the current payload's text is sent — never history. `/v1/checks` evaluates
///   every message in a request independently, so sending history false-triggers.
/// - Blocked means `status == "blocked"` in the NeMo response.
/// - Fail closed: an unreachable server or timeout denies the request.
#[derive(Debug)]
pub struct NemoCheck {
    cfg: PluginConfig,
    typed: NemoCheckConfig,
    client: reqwest::Client,
}

impl NemoCheck {
    /// # Errors
    ///
    /// Returns `PluginError::Config` when the `config:` block is absent or does not
    /// deserialize into [`NemoCheckConfig`].
    pub fn new(cfg: PluginConfig) -> Result<Self, Box<PluginError>> {
        let raw = cfg.config.as_ref().ok_or_else(|| {
            Box::new(PluginError::Config {
                message: format!("plugin '{}' (guardrails/nemo) requires a `config:` block", cfg.name),
            })
        })?;
        let typed: NemoCheckConfig = serde_json::from_value(raw.clone()).map_err(|e| {
            Box::new(PluginError::Config {
                message: format!("plugin '{}' (guardrails/nemo) config parse failed: {e}", cfg.name),
            })
        })?;
        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(typed.timeout_ms))
            .build()
            .map_err(|e| {
                Box::new(PluginError::Config {
                    message: format!("plugin '{}' (guardrails/nemo) HTTP client init failed: {e}", cfg.name),
                })
            })?;
        Ok(Self { cfg, typed, client })
    }

    /// The text to check: text parts plus string values of tool/prompt arguments
    /// in the current message, joined with newlines.
    fn message_text(message: &Message) -> String {
        let mut parts: Vec<String> = Vec::new();
        for part in &message.content {
            match part {
                ContentPart::Text { text } => parts.push(text.clone()),
                ContentPart::ToolCall { content } => {
                    collect_strings(&serde_json::to_value(&content.arguments).unwrap_or_default(), &mut parts);
                },
                ContentPart::PromptRequest { content } => {
                    collect_strings(&serde_json::to_value(&content.arguments).unwrap_or_default(), &mut parts);
                },
                _ => {},
            }
        }
        parts.join("\n")
    }
}

fn collect_strings(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Array(items) => items.iter().for_each(|i| collect_strings(i, out)),
        Value::Object(map) => map.values().for_each(|i| collect_strings(i, out)),
        _ => {},
    }
}

#[async_trait]
impl Plugin for NemoCheck {
    fn config(&self) -> &PluginConfig {
        &self.cfg
    }
}

impl HookHandler<CmfHook> for NemoCheck {
    async fn handle(
        &self,
        payload: &MessagePayload,
        _ext: &Extensions,
        _ctx: &mut PluginContext,
    ) -> PluginResult<MessagePayload> {
        let text = Self::message_text(&payload.message);
        if text.is_empty() {
            return PluginResult::allow();
        }

        // Send only this text as a single user message; rail_types and config_id
        // select the ASAGO-recommended guardrails on the NeMo server. The `model`
        // field is required by /v1/checks ("guardrails" is the conventional value).
        let body = serde_json::json!({
            "model": "guardrails",
            "messages": [{ "role": "user", "content": text }],
            "guardrails": {
                "config_id": self.typed.config_id,
                "rail_types": self.typed.rail_types,
            }
        });

        let response = self
            .client
            .post(format!("{}/v1/checks", self.typed.nemo_url.trim_end_matches('/')))
            .json(&body)
            .send()
            .await;

        let response = match response {
            Ok(r) => r,
            // Fail closed: unreachable server denies the request.
            Err(e) => {
                return PluginResult::deny(PluginViolation::new(
                    "asago.nemo_unreachable",
                    format!("NeMo guardrails server unreachable: {e}"),
                ))
            },
        };

        let status_code = response.status();
        let json: Value = match response.json().await {
            Ok(j) => j,
            Err(e) => {
                return PluginResult::deny(PluginViolation::new(
                    "asago.nemo_error",
                    format!("NeMo guardrails server returned an unparseable response (HTTP {status_code}): {e}"),
                ))
            },
        };

        if status_code != reqwest::StatusCode::OK {
            return PluginResult::deny(PluginViolation::new(
                "asago.nemo_error",
                format!("NeMo guardrails server returned HTTP {status_code}"),
            ));
        }

        if json.get("status").and_then(Value::as_str) == Some("blocked") {
            // NeMo reports action failures (e.g. missing presidio deps) as a blocked
            // response whose content is the internal-error script. That is a malfunction,
            // not enforcement — surface it as an error so it can't masquerade as a block.
            let content = json.get("content").and_then(Value::as_str).unwrap_or_default();
            if content.contains("internal error has occurred") {
                return PluginResult::deny(PluginViolation::new(
                    "asago.nemo_error",
                    format!(
                        "NeMo guardrails config '{}' reported an internal error (check the \
                         server's presidio installation and logs)",
                        self.typed.config_id
                    ),
                ));
            }
            // Pass the blocking rail through so consumers get per-rail attribution
            // (the same evidence #26 asks the efficacy records to keep).
            let blocking_rail = json.get("rail").and_then(Value::as_str).unwrap_or("unknown");
            let mut details = HashMap::new();
            details.insert("blocking_rail".to_owned(), serde_json::json!(blocking_rail));
            details.insert("config_id".to_owned(), serde_json::json!(self.typed.config_id));
            return PluginResult::deny(
                PluginViolation::new(
                    "asago.blocked",
                    format!(
                        "blocked by ASAGO guardrail config '{}' ({} rails; blocking rail: {})",
                        self.typed.config_id,
                        self.typed.rail_types.join("+"),
                        blocking_rail
                    ),
                )
                .with_details(details),
            );
        }

        // Mirror NeMo's three documented statuses (as praxis-ai's provider maps
        // them): passed and modified allow (modified = content transformed by
        // the rails, e.g. redaction), blocked denies, anything else fails
        // closed — "not blocked" is not the same as "allowed".
        match json.get("status").and_then(Value::as_str) {
            Some("passed") | Some("modified") => PluginResult::allow(),
            other => PluginResult::deny(PluginViolation::new(
                "asago.nemo_error",
                format!(
                    "NeMo guardrails server returned unexpected status {:?} for config '{}'",
                    other, self.typed.config_id
                ),
            )),
        }
    }
}
