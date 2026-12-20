"""Compare two bench_ollama.py reports as a markdown table.

Usage: python compare_ollama.py eval/ollama-before.json eval/ollama-after.json
"""

import json
import sys


def load(path):
    with open(path, encoding="utf-8") as handle:
        return json.load(handle)


def main():
    before, after = load(sys.argv[1]), load(sys.argv[2])
    rows_a = {(r["task"], i): r for i, r in enumerate(before["results"]) if "tokens" in r}
    rows_b = {(r["task"], i): r for i, r in enumerate(after["results"]) if "tokens" in r}
    print(f"| Task | {before['model']} tok/s | {after['model']} tok/s | TTFT before | TTFT after |")
    print("|---|---|---|---|---|")
    for key in sorted(set(rows_a) & set(rows_b), key=lambda k: k[0]):
        a, b = rows_a[key], rows_b[key]
        print(f"| {key[0]} | {a['tokens_per_s']} | {b['tokens_per_s']} | {a['ttft_s']}s | {b['ttft_s']}s |")
    print()
    print(f"Mean tokens/s: {before.get('mean_tokens_per_s')} → {after.get('mean_tokens_per_s')}")
    print(f"Mean TTFT:     {before.get('mean_ttft_s')}s → {after.get('mean_ttft_s')}s")
    print("\nResponses are stored in the JSON reports for quality review.")


if __name__ == "__main__":
    main()
