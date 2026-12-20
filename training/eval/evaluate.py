"""Evaluate Kraken: held-out loss, math exact-match, code validity, latency.

Runs the same suite against the base model and, optionally, a LoRA adapter so
results are directly comparable. Everything is CPU budget-aware: limits are
explicit and the report records exactly how many examples were scored.

Usage:
  python evaluate.py --test data/v2/test.jsonl --out eval/base --max-loss 100 --max-gen 30
  python evaluate.py --test data/v2/test.jsonl --adapter runs/kraken-v2/adapter --out eval/v2
"""

import argparse
import json
import math
import re
import statistics
import time
from pathlib import Path

import torch
from peft import PeftModel
from transformers import AutoModelForCausalLM, AutoTokenizer

BASE = Path("/home/mips/kraken/base")


def load_model(adapter=None):
    tokenizer = AutoTokenizer.from_pretrained(BASE, local_files_only=True)
    model = AutoModelForCausalLM.from_pretrained(
        BASE, torch_dtype=torch.bfloat16, low_cpu_mem_usage=True,
        local_files_only=True, attn_implementation="eager")
    if adapter:
        model = PeftModel.from_pretrained(model, adapter)
    model.eval()
    return model, tokenizer


def read(path, limit):
    rows = []
    with Path(path).open(encoding="utf-8") as handle:
        for line in handle:
            if line.strip():
                rows.append(json.loads(line))
            if limit and len(rows) >= limit:
                break
    return rows


def score_tokens(tokenizer, messages, max_length):
    prompt = tokenizer.apply_chat_template(messages[:-1], tokenize=True, add_generation_prompt=True)
    answer = tokenizer.encode(messages[-1]["content"], add_special_tokens=False)
    tokens = prompt + answer + [tokenizer.eos_token_id]
    if len(tokens) > max_length:
        return None
    labels = [-100] * len(prompt) + tokens[len(prompt):]
    return torch.tensor([tokens]), torch.tensor([labels])


def heldout_loss(model, tokenizer, rows, max_length, limit):
    losses = []
    with torch.no_grad():
        for row in rows[:limit]:
            item = score_tokens(tokenizer, row["messages"], max_length)
            if item is None:
                continue
            out = model(input_ids=item[0], labels=item[1], use_cache=False)
            if math.isfinite(out.loss.item()):
                losses.append(out.loss.item())
    return {"examples": len(losses),
            "loss": round(statistics.mean(losses), 4) if losses else None,
            "perplexity": round(math.exp(statistics.mean(losses)), 2) if losses else None}


NUMBER = re.compile(r"-?\d[\d,]*\.?\d*")


def final_number(text):
    matches = NUMBER.findall(text.replace("$", ""))
    return matches[-1].replace(",", "") if matches else None


def generate(model, tokenizer, messages, max_new_tokens):
    prompt = tokenizer.apply_chat_template(messages, tokenize=True, add_generation_prompt=True)
    inputs = torch.tensor([prompt])
    started = time.time()
    with torch.no_grad():
        output = model.generate(input_ids=inputs, max_new_tokens=max_new_tokens,
                                do_sample=False, temperature=None, top_p=None,
                                pad_token_id=tokenizer.eos_token_id)
    elapsed = time.time() - started
    new = output[0][len(prompt):]
    return tokenizer.decode(new, skip_special_tokens=True), len(new) / elapsed, elapsed


def generation_suite(model, tokenizer, rows, limit, max_new_tokens):
    math_rows = [r for r in rows if r["category"] == "math"][:limit]
    code_rows = [r for r in rows if r["category"] == "coding"][:max(5, limit // 3)]
    results = {"math": [], "code": [], "speeds": []}
    for row in math_rows:
        text, speed, _ = generate(model, tokenizer, [row["messages"][0]], max_new_tokens)
        expected = final_number(row["messages"][-1]["content"])
        got = final_number(text)
        results["math"].append({"expected": expected, "got": got,
                                "correct": bool(expected and got and abs(float(expected) - float(got)) < 1e-6)})
        results["speeds"].append(speed)
    for row in code_rows:
        text, speed, _ = generate(model, tokenizer, [row["messages"][0]], max_new_tokens)
        blocks = re.findall(r"```(?:python)?\n(.*?)```", text, re.S) or [text]
        valid = 0
        for block in blocks:
            try:
                compile(block, "<generated>", "exec")
                valid += 1
            except SyntaxError:
                pass
        results["code"].append({"blocks": len(blocks), "valid": valid})
        results["speeds"].append(speed)
    summary = {
        "math_examples": len(results["math"]),
        "math_accuracy": round(sum(r["correct"] for r in results["math"]) / max(1, len(results["math"])), 3),
        "code_examples": len(results["code"]),
        "code_syntax_valid_rate": round(sum(r["valid"] for r in results["code"]) /
                                       max(1, sum(r["blocks"] for r in results["code"])), 3),
        "tokens_per_second": round(statistics.mean(results["speeds"]), 2) if results["speeds"] else None,
        "detail": results,
    }
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--test", type=Path, default=Path("data/v2/test.jsonl"))
    parser.add_argument("--adapter", default="")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--max-length", type=int, default=512)
    parser.add_argument("--max-loss", type=int, default=100,
                        help="examples for the held-out loss (0 = all)")
    parser.add_argument("--max-gen", type=int, default=30,
                        help="math examples for generation (0 = skip generation)")
    parser.add_argument("--max-new-tokens", type=int, default=128)
    parser.add_argument("--threads", type=int, default=4)
    args = parser.parse_args()

    torch.set_num_threads(args.threads)
    args.out.mkdir(parents=True, exist_ok=True)
    rows = read(args.test, 0)
    model, tokenizer = load_model(args.adapter or None)
    started = time.time()
    report = {
        "adapter": args.adapter or "base",
        "test_file": str(args.test),
        "test_examples": len(rows),
        "heldout": heldout_loss(model, tokenizer, rows, args.max_length, args.max_loss or len(rows)),
    }
    if args.max_gen:
        report["generation"] = generation_suite(model, tokenizer, rows, args.max_gen, args.max_new_tokens)
    report["wall_minutes"] = round((time.time() - started) / 60, 1)
    (args.out / "report.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    compact = {k: v for k, v in report.items() if k != "generation"}
    compact["generation"] = {k: v for k, v in report.get("generation", {}).items() if k != "detail"}
    print(json.dumps(compact, indent=2))


if __name__ == "__main__":
    main()
