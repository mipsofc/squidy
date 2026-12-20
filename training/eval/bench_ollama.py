"""Benchmark a deployed Ollama model through the real HTTP API.

Measures time-to-first-token, total latency and tokens/second on a fixed
prompt suite, and stores a JSON report per model so runs can be compared.

Usage:
  python bench_ollama.py --model kraken:latest --out eval/ollama-before.json
  python bench_ollama.py --model kraken:v2     --out eval/ollama-after.json
  python compare_ollama.py eval/ollama-before.json eval/ollama-after.json
"""

import argparse
import json
import statistics
import time
import urllib.request
HOST = "http://192.168.1.126:11434"

PROMPTS = [
    ("math", "A train travels 60 km in 45 minutes. What is its average speed in km/h? Answer with the number."),
    ("code", "Write a Python function that returns the two largest numbers in a list. Include a short docstring."),
    ("reasoning", "If all Bloops are Razzies and all Razzies are Lazzies, are all Bloops Lazzies? Explain in two sentences."),
    ("general", "Explain in three sentences why the sky appears blue."),
    ("instruction", "List exactly three uses of a Python dictionary, one per line, no extra text."),
    ("debug", "Why might this loop skip items?\n```python\nfor x in items:\n    if bad(x):\n        items.remove(x)\n```"),
    ("uncertainty", "What is the exact population of the moon in 2031? If it cannot be known, say so plainly."),
    ("creative", "Write a two-line poem about a squid who loves deadlines."),
]


def chat(model, prompt, timeout=300):
    body = json.dumps({"model": model, "stream": True, "messages": [{"role": "user", "content": prompt}],
                        "options": {"temperature": 0.25}}).encode()
    request = urllib.request.Request(f"{HOST}/api/chat", data=body,
                                     headers={"Content-Type": "application/json"})
    started = time.time()
    first = None
    tokens = 0
    text = []
    with urllib.request.urlopen(request, timeout=timeout) as response:
        for line in response:
            if not line.strip():
                continue
            record = json.loads(line)
            if record.get("error"):
                raise RuntimeError(record["error"])
            content = record.get("message", {}).get("content", "")
            if content and first is None:
                first = time.time() - started
            tokens += 1
            text.append(content)
            if record.get("done"):
                break
    total = time.time() - started
    return {"ttft_s": round(first or total, 3), "total_s": round(total, 2),
            "tokens": tokens, "tokens_per_s": round(tokens / total, 2),
            "text": "".join(text)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--model", default="kraken:latest")
    parser.add_argument("--out", required=True)
    parser.add_argument("--repeat", type=int, default=1)
    args = parser.parse_args()

    results = []
    for name, prompt in PROMPTS:
        for attempt in range(args.repeat):
            print(f"{name} #{attempt + 1} ...", flush=True)
            try:
                result = chat(args.model, prompt)
            except Exception as exc:  # noqa: BLE001
                result = {"error": str(exc)}
            result["task"] = name
            results.append(result)

    ok = [r for r in results if "tokens_per_s" in r]
    summary = {
        "model": args.model,
        "time": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "runs": len(results), "ok": len(ok),
        "mean_ttft_s": round(statistics.mean(r["ttft_s"] for r in ok), 3) if ok else None,
        "mean_tokens_per_s": round(statistics.mean(r["tokens_per_s"] for r in ok), 2) if ok else None,
        "results": results,
    }
    with open(args.out, "w", encoding="utf-8") as handle:
        json.dump(summary, handle, indent=2)
    print(json.dumps({k: v for k, v in summary.items() if k != "results"}, indent=2))


if __name__ == "__main__":
    main()
