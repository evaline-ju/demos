# The ASAGO ↔ PPE interface

The contract between ASAGO's output and a PPE host, as implemented by this demo. Feedback wanted — especially on the open questions.

## The contract in one file

ASAGO emits two artifacts per recommendation: the NeMo config (exists today) and a wiring file that tells a PPE host when to invoke it and what to do with the verdict:

```yaml
plugins:
  - name: asago-<name>
    kind: guardrails/nemo
    hooks:
      - cmf.tool_pre_invoke
    config:                        # schema defined by the kind
      nemo_url: <where the NeMo server runs>
      config_id: <which recommended NeMo guardrail config to enforce>
      rail_types: <input, or input+output>
      timeout_ms: <how long to wait for NeMo, default 5000>

routes:
  - tool: "*"
    authorization:
      pre_invocation:
        - "run(asago-<name>)"   # run is today's generic verb — see open question 4
```

## Rules the plugin encodes

These rules belong to `guardrails/nemo`; each plugin kind defines its own. The format itself is extensible two ways: a new kind (e.g. a conversation-level rail reading session history) changes nothing here, and a non-plugin target (e.g. OPA policies, which PPE consumes natively as PDPs) keeps the same two-artifact contract with a different wiring shape.

1. **Only the current message is sent.** `/v1/checks` evaluates every message in a request independently, so sending history false-triggers on system prompts and earlier turns.
2. **Three statuses, fail closed on the rest.** `passed` and `modified` (redaction) allow, `blocked` denies, anything else is an error — "not blocked" is not "allowed." Mirrors praxis-ai's `ai_guardrails` provider.
3. **Fail closed.** Unreachable server or timeout → deny with the reason.
4. **Errors are not blocks.** NeMo reports action failures as a blocked response with an internal-error script; those surface as errors, not enforcement.

## Current constraints

- **The wiring and its config are a pair from one ASAGO run** — both regenerate together; hand-editing one is unsupported.
- **The check runs per tool call.** A turn with three calls checks the same message three times; a turn with no tool calls checks nothing.
- **Input rails only.** Output rails evaluate the model's reply (NeMo's semantics), which only exists after the model runs — so the wiring would need a post-invoke hook.

## Open questions

1. **How do users know which hook to use?** `rail_types` is NeMo's vocabulary (what gets checked); `hooks` is PPE's (where in the agent's traffic the check runs). Pairing them is expert knowledge — the same NeMo config needs a different hook depending on whether the agent's traffic is tool calls, LLM requests, or prompt fetches. One direction: the ASAGO generator derives the phase from `rail_types` (input → pre-invoke, output → post-invoke) and `hooks:` becomes an optional override. Is that the right split, and what should the defaults be?
2. **How do many of these load together?** One wiring enforces one recommendation; a real deployment has many. What should that look like on one PPE host (one engine instance)?
2. **Should the engine track which external guardrail blocked?** PPE already records which plugin denied (the violation's `plugin_name`); what it doesn't standardize is attribution *inside* a callout — which NeMo rail fired. Our plugin puts that in freeform violation details today. Should the engine define a typed field for it? ([asago#26](https://github.com/asago-ai/asago-guardrails-recommender/issues/26) tracks the consumer side.)
3. **What happens when the format changes?** PPE rejects unknown fields, so a format change breaks existing files at load. Is pinning a PPE version enough, or does the file need its own version number?
4. **Is `run` the right verb?** `run(<name>)` is APL's generic "invoke a plugin," which doesn't say what the step is for. APL already has domain verbs (`taint`, `delegate`, `require_approval`); candidates for this one include `check(<name>)`, `scan(<name>)`, `verify(<name>)`. Should a domain verb be added, and if so which?
