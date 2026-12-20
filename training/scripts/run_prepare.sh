#!/usr/bin/env bash
# Build the full Kraken v2 dataset in the background. Safe to re-run.
set -euo pipefail
cd /home/mips/kraken
export TOKENIZERS_PARALLELISM=false HF_HUB_DISABLE_TELEMETRY=1 OMP_NUM_THREADS=4
mkdir -p logs
nohup .venv/bin/python -u prepare_dataset.py \
    --out data/v2 --target 100000 --max-tokens 512 \
    > logs/prepare-$(date +%Y%m%d-%H%M%S).log 2>&1 < /dev/null &
echo "started pid $!"
