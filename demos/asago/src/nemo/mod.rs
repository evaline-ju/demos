//! `guardrails/nemo` — a PPE plugin that enforces an ASAGO-recommended NeMo config.
//!
//! Receives a message, asks the NeMo server whether the configured guardrails block it,
//! and denies on "blocked" (or on an unreachable server — fail closed).

pub mod callout;
pub mod config;
pub mod factory;
