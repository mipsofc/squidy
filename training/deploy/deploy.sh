#!/usr/bin/env bash
# Import, verify and promote a finished Kraken run. Never deletes the old model.
#   bash deploy.sh RUN_NAME          import as kraken:v2 and verify
#   bash deploy.sh RUN_NAME promote  also make it kraken:latest
#   bash deploy.sh --rollback        restore the previous sample-v1 model
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
export OLLAMA_HOST="${OLLAMA_HOST:-192.168.1.126:11434}"
api="$OLLAMA_HOST"

if [[ "${1:-}" == "--rollback" ]]; then
    ollama create kraken -f runs/sample-v1/Modelfile
    echo "restored kraken:latest from runs/sample-v1"
    exit 0
fi

run="${1:?usage: deploy.sh RUN_NAME [promote]}"
mode="${2:-}"
gguf="runs/$run/Kraken-Q4_K_M.gguf"
[[ -f "$gguf" ]] || { echo "Missing $gguf"; exit 1; }

# Keep the current production manifest before touching anything.
stamp=$(date +%Y%m%d-%H%M%S)
mkdir -p "backups/deploy-$stamp"
ollama show kraken:latest --modelfile > "backups/deploy-$stamp/kraken-latest.Modelfile" 2>/dev/null || true

sed "s#FROM .*#FROM ./Kraken-Q4_K_M.gguf#" Modelfile.v2 > "runs/$run/Modelfile.v2"
cp "runs/$run/Modelfile.v2" "runs/$run/Modelfile"
ollama create kraken:v2 -f "runs/$run/Modelfile"

echo "verifying kraken:v2 through the API ..."
reply=$(curl -fsS "http://$api/api/generate" -d '{"model":"kraken:v2","prompt":"Reply with the single word: ready","stream":false,"options":{"num_predict":8}}' \
    | .venv/bin/python -c 'import json,sys; print(json.load(sys.stdin)["response"].strip())')
echo "kraken:v2 said: $reply"
[[ -n "$reply" ]] || { echo "Empty reply - not promoting"; exit 1; }

if [[ "$mode" == "promote" ]]; then
    ollama cp kraken:v2 kraken:latest
    echo "promoted kraken:v2 to kraken:latest (rollback: bash deploy.sh --rollback)"
fi
