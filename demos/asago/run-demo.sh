#!/usr/bin/env bash
# Run the ASAGO demo end to end:
#   1. Start a NeMo Guardrails server with the vendored ASAGO config
#   2. Build and run the PPE host, which checks two requests through it
set -euo pipefail
cd "$(dirname "$0")"

NEMO_PORT="${NEMO_PORT:-8000}"

echo "[*] Starting NeMo server with the ASAGO config (port $NEMO_PORT)..."
if [ ! -d nemo-venv ]; then
  uv venv nemo-venv -q
  # presidio-anonymizer and the spacy model are required by NeMo's
  # sensitive-data action; without them it fails as blocked-with-internal-error.
  uv pip install --python nemo-venv "nemoguardrails[server]" presidio-analyzer presidio-anonymizer -q
  uv pip install --python nemo-venv "en-core-web-lg @ https://github.com/explosion/spacy-models/releases/download/en_core_web_lg-3.8.0/en_core_web_lg-3.8.0-py3-none-any.whl" -q
fi
# Server logs go to a file so the console shows only the demo's own output.
./nemo-venv/bin/nemoguardrails server \
  --config nemo-configs \
  --port "$NEMO_PORT" > nemo-server.log 2>&1 &
NEMO_PID=$!
trap 'kill $NEMO_PID 2>/dev/null || true' EXIT

# Wait until the server accepts connections (any HTTP response counts - the
# endpoints are POST-only, so a status code alone proves the server is up).
for _ in $(seq 1 60); do
  code="$(curl -s -o /dev/null -w '%{http_code}' --max-time 2 "http://localhost:$NEMO_PORT/v1/checks" 2>/dev/null || true)"
  if [ -n "$code" ] && [ "$code" != "000" ]; then break; fi
  sleep 1
done
if [ -z "${code:-}" ] || [ "${code:-000}" = "000" ]; then
  echo "error: NeMo server did not come up on port $NEMO_PORT" >&2
  exit 1
fi

# Warm up the server: the first request loads the spacy model (~20s), which
# would otherwise exceed the plugin's callout timeout and read as unreachable.
echo "[*] Warming up the NeMo server (first request loads the model)..."
curl -s -o /dev/null --max-time 120 -X POST "http://localhost:$NEMO_PORT/v1/checks" \
  -H 'Content-Type: application/json' \
  -d '{"model":"guardrails","messages":[{"role":"user","content":"warmup"}],"guardrails":{"config_id":"opt-3efce81d8b","rail_types":["input"]}}'

echo "[*] Building and running the PPE host..."
cargo run
