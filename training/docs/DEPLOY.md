# Deploying and rolling back Kraken

## Voice typing

The separate squidy-voice user service runs faster-whisper 1.2.1 on the T470 CPU.
Use a Python 3.12 venv in ~/kraken/squidy-voice/venv, install
`faster-whisper==1.2.1 av==16.1.0` and put the contents of
Systran/faster-whisper-small.en in ~/kraken/squidy-voice/model.
Copy training/deploy/voice.py into ~/kraken/squidy-voice and place
training/deploy/squidy-voice.service in ~/.config/systemd/user.
Run `systemctl --user daemon-reload` and `systemctl --user enable --now squidy-voice`.
The server listens on the T470 LAN address on port 8756. Keep this port off the internet.
If the desktop IP changes, update SQUIDY_CLIENT in the service, reload and restart it.
The audio stays in memory and the service runs offline after model setup.
To stop it, use `systemctl --user disable --now squidy-voice`.

Everything runs on the T470 (`/home/mips/kraken`). Ollama listens on
`192.168.1.126:11434` and is never exposed to the internet.

## What `kraken:latest` is made of

Ollama composes a model from layers: the quantized GGUF weights, a chat
template, a system prompt and sampling parameters. The source of truth is
`/home/mips/kraken/Modelfile` (current) and `runs/<run>/Modelfile` (per run).

```bash
export OLLAMA_HOST=192.168.1.126:11434
ollama show kraken:latest          # architecture, size, parameters
ollama show kraken:latest --modelfile
```

## Import and verify a candidate

`deploy.sh` imports a run as `kraken:v2`, asks it a question through the real
API and only promotes it when the reply is non-empty:

```bash
cd ~/kraken
bash deploy.sh <run-name>            # import as kraken:v2 and verify
bash deploy.sh <run-name> promote    # also copy it to kraken:latest
```

Squidy lists `kraken:latest` as Kraken and `kraken:v2` as Kraken Pro.
Use the import command without `promote` to keep both models distinct.
The picker refreshes every 30 seconds. Kraken Pro stays disabled until
Ollama lists its tag.

## Kraken Pro training on the T470

The T470 runs the training job as a user service. Check its progress with

```bash
cd ~/kraken
systemctl --user status kraken-pro --no-pager
tail -5 logs/kraken-pro.log
```

The server's `run_pro.sh` verifies the dataset hashes, trains one epoch,
saves a checkpoint every 25 steps and evaluates every 250 steps. It exports
the best validation checkpoint and imports it as `kraken:v2` after the full
run. If interrupted, resume from the latest checkpoint on the same dataset
using the following command only while the job is inactive and before deployment.

```bash
systemd-run --user --unit=kraken-pro --collect -p MemoryMax=4500M \
  -p MemorySwapMax=0 -p Nice=15 -p CPUQuota=280% -p TimeoutStopSec=5min \
  /bin/bash /home/mips/kraken/run_pro.sh
```

## Rollback

The previous production model came from `runs/sample-v1`:

```bash
cd ~/kraken
bash deploy.sh --rollback
```

A byte-for-byte copy of the promoted GGUF and its manifest is kept in
`backups/prod-<date>/` (`Kraken-Q4_K_M.gguf`, `Modelfile`, `manifest/`), and
`deploy.sh` also snapshots the current `kraken:latest` Modelfile into
`backups/deploy-<timestamp>/` before every import.

Restoring from the backup directory:

```bash
ollama create kraken -f backups/prod-<date>/Modelfile
```

## Ollama service

```bash
sudo systemctl status ollama
sudo systemctl stop ollama    # free ~1 GB RAM before training
sudo systemctl start ollama
journalctl -u ollama -n 60 --no-pager
```

The drop-in `/etc/systemd/system/ollama.service.d/20-kraken-lan.conf` binds the
API to the LAN address, allows the Squidy origin, disables cloud features and
unloads models after each request (`OLLAMA_KEEP_ALIVE=0`).
