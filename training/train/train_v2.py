"""Train Kraken's LoRA adapter on CPU with resumable checkpoints.

Built for the ThinkPad T470 (i5-7200U, no GPU): the frozen base runs in BF16
while each linear operation casts to FP32, which is faster on this CPU. Only
the LoRA matrices are trained. Supports validation, best-checkpoint selection,
early stopping, crash-resume, JSONL logs and memory/thermal monitoring.

Usage:
  python train_v2.py train --data data/v2/train.jsonl --val data/v2/val.jsonl \
      --run runs/kraken-v2 --max-length 512 --epochs 3
  python train_v2.py train ... --resume            # continue latest checkpoint
  python train_v2.py benchmark --max-length 512 --steps 5
"""

import argparse
import hashlib
import json
import math
import os
import random
import shutil
import signal
import sys
import time
from pathlib import Path

import torch
from torch import nn
from torch.nn import functional as F
from peft import LoraConfig, PeftModel, get_peft_model
from transformers import AutoModelForCausalLM, AutoTokenizer, get_cosine_schedule_with_warmup

ROOT = Path(__file__).resolve().parent
BASE = ROOT / "base"
STOP = False


class FrozenLinearFunction(torch.autograd.Function):
    """Cast only the active matrix to FP32 for fast CPU BLAS on older Intel chips."""

    @staticmethod
    def forward(ctx, inputs, weight, bias):
        ctx.save_for_backward(weight)
        bias_fp32 = bias.float() if bias is not None else None
        return F.linear(inputs.float(), weight.float(), bias_fp32).to(inputs.dtype)

    @staticmethod
    def backward(ctx, output_gradient):
        (weight,) = ctx.saved_tensors
        input_gradient = output_gradient.float() @ weight.float()
        return input_gradient.to(output_gradient.dtype), None, None


class FrozenLinear(nn.Linear):
    def forward(self, inputs):
        return FrozenLinearFunction.apply(inputs, self.weight, self.bias)


def prepare_frozen_layers(model):
    model.requires_grad_(False)
    for parent in list(model.modules()):
        for name, layer in parent.named_children():
            if type(layer) is nn.Linear:
                replacement = FrozenLinear(layer.in_features, layer.out_features,
                                           bias=layer.bias is not None, device="meta")
                replacement.weight = layer.weight
                replacement.bias = layer.bias
                setattr(parent, name, replacement)


def load_base(dtype):
    return AutoModelForCausalLM.from_pretrained(
        BASE, torch_dtype=dtype, low_cpu_mem_usage=True, local_files_only=True,
        attn_implementation="eager",
    )


def build_model(rank, alpha, dropout, targets, adapter=None):
    model = load_base(torch.bfloat16)
    model.config.use_cache = False
    prepare_frozen_layers(model)
    if adapter:
        model = PeftModel.from_pretrained(model, adapter, is_trainable=True)
    else:
        model = get_peft_model(model, LoraConfig(
            task_type="CAUSAL_LM", r=rank, lora_alpha=alpha, lora_dropout=dropout,
            target_modules=targets,
        ))
    model.gradient_checkpointing_enable(gradient_checkpointing_kwargs={"use_reentrant": False})
    return model


def tokenize_example(tokenizer, messages, max_length):
    """Prompt-masked tokens: loss only on the final assistant answer."""
    if messages[-1]["role"] != "assistant":
        return None
    prompt = tokenizer.apply_chat_template(
        messages[:-1], tokenize=True, add_generation_prompt=True)
    answer = tokenizer.encode(messages[-1]["content"], add_special_tokens=False)
    tokens = prompt + answer + [tokenizer.eos_token_id]
    if len(tokens) > max_length or len(answer) < 2:
        return None
    labels = [-100] * len(prompt) + tokens[len(prompt):]
    return torch.tensor([tokens], dtype=torch.long), torch.tensor([labels], dtype=torch.long)


def read_examples(path, tokenizer, max_length, limit=0):
    examples, skipped = [], 0
    with Path(path).open(encoding="utf-8") as source:
        for line in source:
            if not line.strip():
                continue
            row = json.loads(line)
            item = tokenize_example(tokenizer, row["messages"], max_length)
            if item is None:
                skipped += 1
                continue
            examples.append(item)
            if limit and len(examples) >= limit:
                break
    if not examples:
        raise ValueError(f"No usable examples in {path}")
    print(f"{path}: {len(examples)} examples, {skipped} skipped", flush=True)
    return examples


def resource_snapshot():
    snap = {}
    try:
        for line in Path("/proc/self/status").read_text().splitlines():
            if line.startswith(("VmRSS:", "VmHWM:")):
                key, value = line.split(":", 1)
                snap[key.lower()] = value.strip()
    except OSError:
        pass
    try:
        zone = Path("/sys/class/thermal/thermal_zone0/temp")
        snap["cpu_c"] = round(int(zone.read_text().strip()) / 1000, 1)
    except (OSError, ValueError):
        pass
    try:
        load = Path("/proc/loadavg").read_text().split()[:3]
        snap["loadavg"] = load
    except OSError:
        pass
    return snap


def save_checkpoint(run, step, epoch, position, model, optimizer, scheduler, best, stale, log):
    path = run / "checkpoint-latest"
    tmp = run / "checkpoint-tmp"
    if tmp.exists():
        shutil.rmtree(tmp)
    model.save_pretrained(tmp, safe_serialization=True)
    torch.save({
        "step": step, "epoch": epoch, "position": position, "best": best, "stale": stale,
        "optimizer": optimizer.state_dict(),
        "scheduler": scheduler.state_dict(),
        "torch_rng": torch.get_rng_state(),
        "python_rng": random.getstate(),
        "log": log,
    }, tmp / "trainer_state.pt")
    if path.exists():
        old = run / "checkpoint-old"
        if old.exists():
            shutil.rmtree(old)
        path.rename(old)
    tmp.rename(path)
    if best is not None and best["step"] == step:
        if (run / "checkpoint-best").exists():
            shutil.rmtree(run / "checkpoint-best")
        shutil.copytree(path, run / "checkpoint-best")


def evaluate(model, examples, max_batches=40):
    model.eval()
    losses = []
    with torch.no_grad():
        for tokens, labels in examples[:max_batches]:
            out = model(input_ids=tokens, labels=labels, use_cache=False)
            if math.isfinite(out.loss.item()):
                losses.append(out.loss.item())
    model.train()
    return sum(losses) / len(losses) if losses else float("inf")


def file_fingerprint(path):
    if not path or not Path(path).exists():
        return None
    digest = hashlib.sha256()
    lines = 0
    with Path(path).open("rb") as handle:
        for block in iter(lambda: handle.read(1 << 20), b""):
            digest.update(block)
            lines += block.count(b"\n")
    return {"path": str(path), "sha256": digest.hexdigest(), "lines": lines}


def train(args, tokenizer):
    torch.manual_seed(args.seed)
    random.seed(args.seed)
    run = args.run
    run.mkdir(parents=True, exist_ok=True)
    config = {key: (str(value) if isinstance(value, Path) else value)
              for key, value in vars(args).items()}
    config["data_fingerprint"] = file_fingerprint(args.data)
    config["val_fingerprint"] = file_fingerprint(args.val)
    config["base"] = str(BASE)
    config["started"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
    (run / "config.json").write_text(json.dumps(config, indent=2), encoding="utf-8")
    log_path = run / "train_log.jsonl"
    examples = read_examples(args.data, tokenizer, args.max_length, args.limit)
    val_examples = (read_examples(args.val, tokenizer, args.max_length, 200)
                    if args.val and Path(args.val).exists() else [])

    model = build_model(args.rank, args.alpha, args.dropout, args.targets.split(","))
    model.train()
    model.print_trainable_parameters()
    parameters = [p for p in model.parameters() if p.requires_grad]
    optimizer = torch.optim.AdamW(parameters, lr=args.learning_rate, weight_decay=0.01)
    steps_per_epoch = math.ceil(len(examples) / args.accumulate)
    total_steps = steps_per_epoch * args.epochs
    warmup = max(1, int(total_steps * args.warmup_ratio))
    scheduler = get_cosine_schedule_with_warmup(optimizer, warmup, total_steps)

    start_step, epoch, best, stale, log = 0, 0, None, 0, []
    resume_dir = args.resume
    if args.resume:
        resume_dir = args.resume if args.resume is not True else run / "checkpoint-latest"
        state = torch.load(Path(resume_dir) / "trainer_state.pt", weights_only=False)
        model = build_model(args.rank, args.alpha, args.dropout,
                            args.targets.split(","), adapter=resume_dir)
        model.train()
        parameters = [p for p in model.parameters() if p.requires_grad]
        optimizer = torch.optim.AdamW(parameters, lr=args.learning_rate, weight_decay=0.01)
        optimizer.load_state_dict(state["optimizer"])
        scheduler.load_state_dict(state["scheduler"])
        torch.set_rng_state(state["torch_rng"])
        random.setstate(state["python_rng"])
        start_step, epoch, position = state["step"], state["epoch"], state.get("position", 0)
        best, stale, log = state["best"], state["stale"], state["log"]
        print(f"resumed from {resume_dir} at step {start_step}", flush=True)
    else:
        model = build_model(args.rank, args.alpha, args.dropout, args.targets.split(","))
        model.train()
        parameters = [p for p in model.parameters() if p.requires_grad]
        optimizer = torch.optim.AdamW(parameters, lr=args.learning_rate, weight_decay=0.01)
        start_step, epoch, position, best, stale, log = 0, 0, 0, None, 0, []

    print(f"{len(examples)} examples, {steps_per_epoch} steps/epoch, "
          f"{args.epochs} epoch(s), {total_steps} total steps, max_length {args.max_length}",
          flush=True)
    started = time.time()
    step = start_step
    stop_requested = False

    def handler(_signum, _frame):
        nonlocal stop_requested
        stop_requested = True
        print("stop requested: finishing the current optimizer step", flush=True)

    signal.signal(signal.SIGTERM, handler)
    signal.signal(signal.SIGINT, handler)

    for epoch_index in range(epoch, args.epochs):
        order = torch.randperm(len(examples), generator=torch.Generator().manual_seed(args.seed + epoch_index)).tolist()
        begin = position if epoch_index == epoch else 0
        for start in range(begin, len(order), args.accumulate):
            if stop_requested:
                break
            batch = order[start:start + args.accumulate]
            optimizer.zero_grad(set_to_none=True)
            step_losses = []
            for index in batch:
                tokens, labels = examples[index]
                loss = model(input_ids=tokens, labels=labels, use_cache=False).loss
                if not math.isfinite(loss.item()):
                    raise RuntimeError(f"Non-finite loss at example {index + 1}")
                (loss / len(batch)).backward()
                step_losses.append(loss.item())
            torch.nn.utils.clip_grad_norm_(parameters, 1.0, error_if_nonfinite=True)
            optimizer.step()
            scheduler.step()
            step += 1
            position = start + args.accumulate
            elapsed = time.time() - started
            entry = {
                "time": time.strftime("%Y-%m-%dT%H:%M:%S"),
                "step": step, "epoch": epoch_index + 1,
                "loss": round(sum(step_losses) / len(step_losses), 5),
                "lr": round(scheduler.get_last_lr()[0], 8),
                "elapsed_s": round(elapsed, 1),
                "eta_h": round((total_steps - step) * elapsed / max(1, step - start_step) / 3600, 2),
                **resource_snapshot(),
            }
            if step % args.val_every == 0 and val_examples:
                entry["val_loss"] = round(evaluate(model, val_examples), 5)
                if best is None or entry["val_loss"] < best["val_loss"] - 1e-4:
                    best = {"step": step, "val_loss": entry["val_loss"]}
                    stale = 0
                else:
                    stale += 1
            log.append(entry)
            with log_path.open("a", encoding="utf-8") as handle:
                handle.write(json.dumps(entry) + "\n")
            print(json.dumps(entry), flush=True)
            if step % args.save_every == 0:
                save_checkpoint(run, step, epoch_index, position, model, optimizer, scheduler,
                                best, stale, log)
            if args.patience and stale >= args.patience:
                print(f"early stopping after {stale} validation runs without improvement")
                stop_requested = True
                break
        if stop_requested:
            break

    model.save_pretrained(run / "adapter", safe_serialization=True)
    save_checkpoint(run, step, epoch, position, model, optimizer, scheduler, best, stale, log)
    summary = {
        "examples": len(examples), "steps": step, "epochs": epoch,
        "max_length": args.max_length, "rank": args.rank, "alpha": args.alpha,
        "learning_rate": args.learning_rate, "accumulate": args.accumulate,
        "best": best, "wall_hours": round((time.time() - started) / 3600, 2),
        "finished": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "resources": resource_snapshot(),
    }
    (run / "summary.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    print(json.dumps(summary, indent=2), flush=True)


def benchmark(args, tokenizer):
    torch.manual_seed(args.seed)
    model = build_model(args.rank, args.alpha, args.dropout, args.targets.split(","))
    model.train()
    parameters = [p for p in model.parameters() if p.requires_grad]
    optimizer = torch.optim.AdamW(parameters, lr=1e-4)
    example = tokenizer.apply_chat_template(
        [{"role": "user", "content": "Write a short Python function that reverses a list."},
         {"role": "assistant", "content": "def reverse(items):\n    return items[::-1]\n"}],
        tokenize=True)
    tokens = torch.tensor([example[:args.max_length]], dtype=torch.long)
    times = []
    for i in range(args.steps):
        optimizer.zero_grad(set_to_none=True)
        started = time.time()
        out = model(input_ids=tokens, labels=tokens, use_cache=False)
        out.loss.backward()
        optimizer.step()
        times.append(time.time() - started)
        print(f"step {i + 1}: {times[-1]:.2f}s loss {out.loss.item():.4f} "
              f"{len(example[:args.max_length]) / times[-1]:.1f} tokens/s", flush=True)
    mean = sum(times[1:]) / max(1, len(times) - 1)
    print(json.dumps({"max_length": args.max_length, "mean_step_s": round(mean, 2),
                      "tokens_per_s": round(len(tokens[0]) / mean, 1),
                      "resources": resource_snapshot()}))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--threads", type=int, default=4)
    sub = parser.add_subparsers(dest="command", required=True)

    t = sub.add_parser("train")
    t.add_argument("--data", type=Path, required=True)
    t.add_argument("--val", type=Path)
    t.add_argument("--run", type=Path, required=True)
    t.add_argument("--max-length", type=int, default=512)
    t.add_argument("--epochs", type=int, default=3)
    t.add_argument("--accumulate", type=int, default=4)
    t.add_argument("--learning-rate", type=float, default=2e-4)
    t.add_argument("--rank", type=int, default=16)
    t.add_argument("--alpha", type=int, default=32)
    t.add_argument("--dropout", type=float, default=0.05)
    t.add_argument("--targets", default="q_proj,k_proj,v_proj,o_proj")
    t.add_argument("--warmup-ratio", type=float, default=0.03)
    t.add_argument("--val-every", type=int, default=50)
    t.add_argument("--save-every", type=int, default=50)
    t.add_argument("--patience", type=int, default=0)
    t.add_argument("--limit", type=int, default=0)
    t.add_argument("--seed", type=int, default=42)
    t.add_argument("--resume", nargs="?", const=True, default=None)

    b = sub.add_parser("benchmark")
    b.add_argument("--max-length", type=int, default=512)
    b.add_argument("--steps", type=int, default=4)
    b.add_argument("--rank", type=int, default=16)
    b.add_argument("--alpha", type=int, default=32)
    b.add_argument("--dropout", type=float, default=0.05)
    b.add_argument("--targets", default="q_proj,k_proj,v_proj,o_proj")
    b.add_argument("--seed", type=int, default=42)

    args = parser.parse_args()
    if args.threads < 1:
        parser.error("--threads must be positive")
    torch.set_num_threads(args.threads)
    tokenizer = AutoTokenizer.from_pretrained(BASE, local_files_only=True)
    if args.command == "train":
        train(args, tokenizer)
    else:
        benchmark(args, tokenizer)


if __name__ == "__main__":
    main()
