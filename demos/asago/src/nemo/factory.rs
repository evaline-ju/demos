use std::sync::Arc;

use praxis_policy::praxis_policy_core::cmf::CmfHook;
use praxis_policy::praxis_policy_core::error::PluginError;
use praxis_policy::praxis_policy_core::factory::{PluginFactory, PluginInstance};
use praxis_policy::praxis_policy_core::hooks::TypedHandlerAdapter;
use praxis_policy::praxis_policy_core::plugin::PluginConfig;

use crate::nemo::callout::NemoCheck;

/// `kind:` string operators write in PPE YAML to declare a NeMo guardrails check.
pub const KIND: &str = "guardrails/nemo";

/// Factory for `kind: guardrails/nemo`. Instantiates a [`NemoCheck`] from the
/// `config:` block and registers a handler for every CMF hook name listed in
/// `cfg.hooks` (typically `cmf.tool_pre_invoke`).
pub struct NemoCheckFactory;

impl PluginFactory for NemoCheckFactory {
    fn create(&self, config: &PluginConfig) -> Result<PluginInstance, Box<PluginError>> {
        let check = Arc::new(NemoCheck::new(config.clone())?);

        if config.hooks.is_empty() {
            return Err(Box::new(PluginError::Config {
                message: format!(
                    "plugin '{}' (guardrails/nemo): `hooks:` must list at least one CMF hook \
                     to check on (e.g. cmf.tool_pre_invoke)",
                    config.name
                ),
            }));
        }

        let handlers: Vec<_> = config
            .hooks
            .iter()
            .map(|h| {
                let leaked: &'static str = Box::leak(h.clone().into_boxed_str());
                let adapter: Arc<dyn praxis_policy::praxis_policy_core::registry::AnyHookHandler> =
                    Arc::new(TypedHandlerAdapter::<CmfHook, _>::new(Arc::clone(&check)));
                (leaked, adapter)
            })
            .collect();

        Ok(PluginInstance {
            plugin: check,
            handlers,
        })
    }
}
