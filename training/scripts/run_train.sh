#!/usr/bin/env bash
# Launch (or resume) a Kraken training run detached from the SSH session.
#   bash run_train.sh RUN_NAME [extra train_v2.py args]
# Resuming: bash run_train.sh RUN_NAME --resume [same args as the original run]
set -euo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")"
run="${1:?usage: run_train.sh RUN_NAME [train_v2 options]}"
shift
mkdir -p "runs/$run" logs
export OMP_NUM_THREADS=4 MKL_NUM_THREADS=4 TOKENIZERS_PARALLELISM=false HF_HUB_OFFLINE=1
nohup .venv/bin/python -u train_v2.py train \
    --data data/v2/train.jsonl --val data/v2/val.jsonl --run "runs/$run" "$@" \
    > "logs/$run-$(date +%Y%m%d-%H%M%S).log" 2>&1 < /dev/null &
echo "training started: pid $!  (follow with: tail -f logs/$run-*.log)"
