"""Build Kraken's supervised fine-tuning dataset from approved public sources.

Streams each source through Hugging Face, normalises conversations, filters
corrupt/low-quality/unsafe examples, buckets them into capability categories,
near-deduplicates with 64-bit SimHash, checks benchmark contamination, verifies
math answers where a reference exists, and writes reproducible JSONL splits
plus a manifest.

Usage:
  python prepare_dataset.py --out data/v2 --target 85000 --max-tokens 512
"""

import argparse
import hashlib
import itertools
import json
import random
import re
import sys
import time
import unicodedata
from collections import Counter, defaultdict
from pathlib import Path

import numpy as np

SEED = 42

# repo, subset, split, licence is read from the HF card at runtime.
SOURCES = [
    {"name": "openhermes", "repo": "teknium/OpenHermes-2.5", "split": "train", "max_rows": 400000},
    {"name": "openorca", "repo": "Open-Orca/OpenOrca", "split": "train", "max_rows": 500000},
    {"name": "ultrachat", "repo": "HuggingFaceH4/ultrachat_200k", "split": "train_sft"},
    {"name": "metamath", "repo": "meta-math/MetaMathQA", "split": "train"},
    {"name": "gsm8k", "repo": "openai/gsm8k", "subset": "main", "split": "train"},
    {"name": "codealpaca", "repo": "sahil2801/CodeAlpaca-20k", "split": "train"},
]

# Minimum distribution required by the brief (sums to 85,000).
QUOTAS = {
    "reasoning": 15000,
    "coding": 14000,
    "math": 12000,
    "general": 10000,
    "science": 8000,
    "instruction": 7000,
    "multiturn": 5000,
    "creative": 4000,
    "factual": 3000,
    "summarization": 3000,
    "troubleshooting": 2000,
    "planning": 2000,
}

SYSTEM_PROMPT = (
    "You are Kraken, an AI assistant made by Squidy. You are intelligent, friendly, "
    "direct, curious and practical. You reason carefully, write complete working code, "
    "admit uncertainty instead of inventing facts, and keep answers clear and free of filler."
)

# ---------------------------------------------------------------- safety filters
PII_PATTERNS = [
    re.compile(r"\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b"),          # email
    re.compile(r"(?<!\d)(?:\+?\d{1,3}[ .-]?)?\(?\d{3}\)?[ .-]\d{3}[ .-]\d{4}(?!\d)"),  # phone
    re.compile(r"\b\d{3}-\d{2}-\d{4}\b"),                                        # SSN
    re.compile(r"\b(?:\d[ -]?){13,16}\b"),                                       # card-like
]
SECRET_PATTERNS = [
    re.compile(r"-----BEGIN [A-Z ]*PRIVATE KEY-----"),
    re.compile(r"\b(?:sk|pk|rk)-[A-Za-z0-9]{20,}\b"),
    re.compile(r"\bAKIA[0-9A-Z]{16}\b"),
    re.compile(r"\bgh[pousr]_[A-Za-z0-9]{36,}\b"),
    re.compile(r"\bxox[baprs]-[A-Za-z0-9-]{10,}\b"),
    re.compile(r"\bAIza[0-9A-Za-z_-]{35}\b"),
    re.compile(r"\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\b"),  # JWT
    re.compile(r"(?i)\b(?:password|passwd|secret|api[_-]?key|access[_-]?token)\s*[:=]\s*['\"]?[A-Za-z0-9!@#$%^&*_+.-]{8,}"),
]
REFUSAL_PATTERNS = [
    re.compile(r"(?i)^\s*I(?:'m| am) sorry,? but I (?:can(?:no|')t|am unable)"),
    re.compile(r"(?i)^\s*As an AI(?: language model)?"),
    re.compile(r"(?i)^\s*I cannot (?:assist|comply|help with that)"),
]
META_PATTERNS = [
    re.compile(r"(?i)^\s*(?:here(?:'s| is) (?:a|the) )?(?:revised|corrected|updated) (?:response|answer)"),
    re.compile(r"(?i)^\s*(?:sure|certainly|of course)[,!.]?\s*(?:here|below)"),
]
CONTROL_TOKENS = ("<|im_start|>", "<|im_end|>", "<|endoftext|>", "<|eot_id|>", "<|start_header_id|>")

# ---------------------------------------------------------------- classification
CODE_HINT = re.compile(r"(?i)(```|def |class |function\s*\(|import |#include|SELECT .* FROM|traceback|stack ?trace|bug|debug|compile|syntax error|regex|sql|javascript|python|rust|java|c\+\+|typescript|bash|git )")
MATH_HINT = re.compile(r"(?i)(\b(solve|equation|integral|derivative|probability|calculate|compute|simplify|factor|polynomial|matrix|theorem)\b|\d+\s*[+\-*/=]\s*\d+|\\frac|x\s*\^|\bsqrt\b)")
REASON_HINT = re.compile(r"(?i)(\b(why|reason|logic|puzzle|riddle|infer|deduce|if .* then|contradict|assumption|prove|paradox|sequence|pattern)\b)")
SCIENCE_HINT = re.compile(r"(?i)\b(physics|chemistry|biology|astronomy|thermodynamic|quantum|molecule|enzyme|circuit|voltage|force|velocity|engineering|geology|neuroscience|dna|protein|entropy)\b")
SUMMARIZE_HINT = re.compile(r"(?i)\b(summar(?:y|ize|ise)|tl;?dr|extract (?:the )?(?:key|main)|key points|condense|bullet points from)\b")
CREATIVE_HINT = re.compile(r"(?i)\b(story|poem|haiku|song|lyrics|fiction|screenplay|dialogue|character|imagine|creative|write a .* (?:tale|scene))\b")
PLAN_HINT = re.compile(r"(?i)\b(plan|roadmap|schedule|strategy|organize|prioriti[sz]e|milestone|decision|trade-?off|budget|itinerary)\b")
TROUBLE_HINT = re.compile(r"(?i)\b(not working|won'?t (?:start|boot|connect|install)|error|crash|fix|troubleshoot|install(?:ing|ation)?|driver|blue ?screen|slow|freez|permission denied|connection refused)\b")
FACT_HINT = re.compile(r"(?i)^\s*(who|what|when|where|which) (?:is|was|are|were|did|does|do)\b")
INSTRUCTION_HINT = re.compile(r"(?i)\b(respond (?:only|in)|format|json|table|steps?|list \d|exactly|do not|must|output)\b")


def classify(instruction: str, turns: int, source: str) -> str:
    if turns > 1:
        return "multiturn"
    if source in ("metamath", "gsm8k"):
        return "math"
    if source == "codealpaca":
        return "coding"
    if SUMMARIZE_HINT.search(instruction):
        return "summarization"
    if CODE_HINT.search(instruction):
        return "coding"
    if MATH_HINT.search(instruction):
        return "math"
    if CREATIVE_HINT.search(instruction):
        return "creative"
    if SCIENCE_HINT.search(instruction):
        return "science"
    if PLAN_HINT.search(instruction):
        return "planning"
    if TROUBLE_HINT.search(instruction):
        return "troubleshooting"
    if REASON_HINT.search(instruction):
        return "reasoning"
    if INSTRUCTION_HINT.search(instruction):
        return "instruction"
    if FACT_HINT.search(instruction):
        return "factual"
    return "general"


# ---------------------------------------------------------------- normalisation
def norm_text(text: str) -> str:
    text = unicodedata.normalize("NFKC", str(text)).replace("\r\n", "\n").replace("\r", "\n")
    return re.sub(r"[ \t]+", " ", text).strip()


def to_messages(row: dict, source: str):
    """Return a list of {role, content} or None."""
    msgs = []
    if source == "openhermes":
        role_map = {"system": "system", "human": "user", "gpt": "assistant", "user": "user", "assistant": "assistant"}
        for turn in row.get("conversations") or []:
            role = role_map.get(str(turn.get("from", "")).lower())
            content = norm_text(turn.get("value", ""))
            if role and content:
                if msgs and msgs[-1]["role"] == role:
                    msgs[-1]["content"] += "\n" + content
                else:
                    msgs.append({"role": role, "content": content})
    elif source == "openorca":
        system = norm_text(row.get("system_prompt") or "")
        question = norm_text(row.get("question") or "")
        answer = norm_text(row.get("response") or "")
        if system and system.lower() not in ("you are an ai assistant. you will be given a task.",):
            msgs.append({"role": "system", "content": system})
        if question:
            msgs.append({"role": "user", "content": question})
        if answer:
            msgs.append({"role": "assistant", "content": answer})
    elif source == "ultrachat":
        for turn in row.get("messages") or []:
            role = turn.get("role")
            content = norm_text(turn.get("content", ""))
            if role in ("user", "assistant") and content:
                msgs.append({"role": role, "content": content})
    elif source == "metamath":
        question = norm_text(row.get("query") or "")
        answer = norm_text(row.get("response") or "")
        if question and answer:
            msgs = [{"role": "user", "content": question}, {"role": "assistant", "content": answer}]
    elif source == "gsm8k":
        question = norm_text(row.get("question") or "")
        raw = norm_text(row.get("answer") or "")
        match = re.search(r"####\s*(.+)$", raw)
        final = match.group(1).strip() if match else ""
        body = raw[: match.start()].strip() if match else raw
        body = re.sub(r"<<[^>]*>>", "", body).strip()  # drop calculator annotations
        if question and body:
            answer = body + (f"\n\nThe answer is {final}." if final else "")
            msgs = [{"role": "user", "content": question}, {"role": "assistant", "content": answer}]
    elif source == "codealpaca":
        instruction = norm_text(row.get("instruction") or "")
        extra = norm_text(row.get("input") or "")
        answer = norm_text(row.get("output") or "")
        if instruction and answer:
            prompt = instruction + (f"\n\nInput:\n{extra}" if extra else "")
            msgs = [{"role": "user", "content": prompt}, {"role": "assistant", "content": answer}]
    # Keep only a leading system message and drop trailing non-answers.
    while msgs and msgs[-1]["role"] != "assistant":
        msgs.pop()
    if msgs and msgs[0]["role"] == "assistant":
        msgs.pop(0)
    return msgs or None


def assistant_text(msgs):
    return "\n".join(m["content"] for m in msgs if m["role"] == "assistant")


def quality_problem(msgs, source):
    """Return a rejection reason or None."""
    if len(msgs) < 2 or not any(m["role"] == "user" for m in msgs):
        return "no_user"
    answer = assistant_text(msgs)
    if len(answer) < 20:
        return "short_answer"
    total = sum(len(m["content"]) for m in msgs)
    if total > 6000:
        return "too_long"
    for m in msgs:
        text = m["content"]
        if any(tok in text for tok in CONTROL_TOKENS):
            return "control_token"
        if any(p.search(text) for p in SECRET_PATTERNS):
            return "secret"
        if any(p.search(text) for p in PII_PATTERNS):
            return "pii"
        non_ascii = sum(1 for ch in text if ord(ch) > 127)
        if len(text) > 80 and non_ascii / len(text) > 0.2:
            return "non_english"
        if re.search(r"(.)\1{40,}", text):
            return "repetition"
        if text.count("```") % 2 == 1 and len(text) > 400:
            return "unclosed_code"
    if any(p.search(answer) for p in REFUSAL_PATTERNS):
        return "refusal"
    if any(p.search(answer) for p in META_PATTERNS) and len(answer) < 200:
        return "meta_boilerplate"
    # Code delivered as a solution must at least parse.
    if source == "codealpaca":
        for block in re.findall(r"```(?:python)?\n(.*?)```", answer, re.S):
            try:
                compile(block, "<sample>", "exec")
            except SyntaxError:
                return "broken_code"
    return None


def math_problem(msgs, row, source):
    """Verify the final number against the reference when one exists."""
    if source not in ("gsm8k", "metamath"):
        return None
    answer = assistant_text(msgs)
    numbers = re.findall(r"-?\d[\d,]*\.?\d*", answer.replace("$", ""))
    claimed = None
    m = re.search(r"(?i)(?:the answer is|answer:)\s*\$?(-?\d[\d,]*\.?\d*)", answer)
    if m:
        claimed = float(m.group(1).replace(",", ""))
    elif numbers:
        claimed = float(numbers[-1].replace(",", ""))
    if claimed is None:
        return "no_final_answer"
    if source == "gsm8k":
        ref = re.search(r"####\s*(-?\d[\d,]*\.?\d*)", str(row.get("answer", "")))
        if ref and abs(float(ref.group(1).replace(",", "")) - claimed) > 1e-6:
            return "math_mismatch"
    return None


# ---------------------------------------------------------------- dedup
def simhash64(text: str) -> int:
    tokens = re.findall(r"\w+", text.lower())[:400]
    if not tokens:
        return 0
    shingles = [" ".join(tokens[i:i + 3]) for i in range(max(1, len(tokens) - 2))]
    votes = np.zeros(64, dtype=np.int32)
    for sh in shingles:
        h = int.from_bytes(hashlib.blake2b(sh.encode(), digest_size=8).digest(), "little")
        for bit in range(64):
            votes[bit] += 1 if (h >> bit) & 1 else -1
    out = 0
    for bit in range(64):
        if votes[bit] > 0:
            out |= 1 << bit
    return out


class NearDedup:
    """4 x 16-bit bands; compare full Hamming distance only inside a bucket."""

    def __init__(self, max_distance=4):
        self.max_distance = max_distance
        self.buckets = [defaultdict(list) for _ in range(4)]
        self.hashes = []
        self.exact = set()

    def add(self, text: str, key: str):
        digest = hashlib.sha256(re.sub(r"\W+", " ", text.lower()).encode()).hexdigest()
        if digest in self.exact:
            return False
        h = simhash64(text)
        for band in range(4):
            for other in self.buckets[band][(h >> (band * 16)) & 0xFFFF]:
                if (other ^ h).bit_count() <= self.max_distance:
                    return False
        self.exact.add(digest)
        for band in range(4):
            self.buckets[band][(h >> (band * 16)) & 0xFFFF].append(h)
        self.hashes.append(h)
        return True


# ---------------------------------------------------------------- contamination
def load_contamination(ngram=13):
    from datasets import load_dataset
    texts = []
    try:
        ds = load_dataset("openai/gsm8k", "main", split="test")
        texts += [row["question"] for row in ds]
    except Exception as exc:  # noqa: BLE001
        print(f"warning: gsm8k test unavailable: {exc}", file=sys.stderr)
    for name, spec in [("humaneval", ("openai_humaneval", None, "test")),
                       ("mbpp", ("google-research-datasets/mbpp", "full", "test"))]:
        try:
            ds = load_dataset(spec[0], spec[1], split=spec[2])
            for row in ds:
                texts.append(row.get("prompt", "") + row.get("canonical_solution", ""))
                texts += row.get("test_list", []) or []
        except Exception as exc:  # noqa: BLE001
            print(f"warning: {name} unavailable: {exc}", file=sys.stderr)
    grams = set()
    for text in texts:
        words = re.findall(r"\w+", text.lower())
        for i in range(len(words) - ngram + 1):
            grams.add(" ".join(words[i:i + ngram]))
    print(f"contamination guard: {len(grams)} {ngram}-grams from {len(texts)} benchmark items")
    return grams, ngram


def contaminated(text, grams, ngram):
    if not grams:
        return False
    words = re.findall(r"\w+", text.lower())
    hits = sum(1 for i in range(len(words) - ngram + 1) if " ".join(words[i:i + ngram]) in grams)
    return hits >= 2


# ---------------------------------------------------------------- main
# ---------------------------------------------------------------- ingestion
def iter_rows(spec):
    """Stream one source with bounded memory: parquet row groups, ijson for JSON."""
    import pyarrow.parquet as pq
    from huggingface_hub import HfApi, hf_hub_download

    files = [f for f in HfApi().list_repo_files(spec["repo"], repo_type="dataset")
             if f.endswith((".parquet", ".jsonl", ".json"))]
    split, subset = spec["split"], spec.get("subset")

    def wanted(name):
        name = name.lower()
        return split in name and (not subset or subset in name)

    selected = [f for f in files if wanted(f)]
    if not selected:
        selected = [f for f in files if f.endswith(".parquet")][:1] or files[:1]
    for name in selected:
        path = hf_hub_download(spec["repo"], name, repo_type="dataset")
        print(f"  reading {name}", flush=True)
        if name.endswith(".parquet"):
            parquet = pq.ParquetFile(path)
            for batch in parquet.iter_batches(batch_size=500):
                yield from batch.to_pylist()
        elif name.endswith(".jsonl"):
            with open(path, encoding="utf-8") as handle:
                for line in handle:
                    if line.strip():
                        yield json.loads(line)
        else:
            import ijson
            with open(path, "rb") as handle:
                yield from ijson.items(handle, "item")


def rss_mb():
    try:
        for line in Path("/proc/self/status").read_text().splitlines():
            if line.startswith("VmRSS:"):
                return int(line.split()[1]) // 1024
    except OSError:
        pass
    return 0


def source_licence(repo):
    try:
        from huggingface_hub import HfApi
        card = HfApi().dataset_info(repo).card_data
        licence = card.get("license", "unknown") if card else "unknown"
        return ", ".join(licence) if isinstance(licence, list) else str(licence)
    except Exception:  # noqa: BLE001
        return "unknown"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=Path("data/v2"))
    parser.add_argument("--target", type=int, default=85000)
    parser.add_argument("--max-tokens", type=int, default=512)
    parser.add_argument("--oversample", type=float, default=2.0)
    parser.add_argument("--seed", type=int, default=SEED)
    parser.add_argument("--sources", default="", help="comma separated subset for testing")
    args = parser.parse_args()

    rng = random.Random(args.seed)
    np.random.seed(args.seed)
    args.out.mkdir(parents=True, exist_ok=True)

    from transformers import AutoTokenizer

    tokenizer = AutoTokenizer.from_pretrained("/home/mips/kraken/base", local_files_only=True)
    contam_grams, contam_n = load_contamination()

    wanted = set(args.sources.split(",")) if args.sources else None
    sources = [s for s in SOURCES if not wanted or s["name"] in wanted]

    stats = Counter()
    per_source = {}
    buffers = defaultdict(list)          # category -> list of records
    capacity = {k: int(v * args.oversample) for k, v in QUOTAS.items()}
    seen_per_category = defaultdict(int)

    for spec in sources:
        name = spec["name"]
        licence = source_licence(spec["repo"])
        per_source[name] = {"repo": spec["repo"], "split": spec["split"], "license": licence,
                            "rows_seen": 0, "accepted": 0}
        print(f"\n=== {name} ({spec['repo']}) licence={licence}", flush=True)
        try:
            rows = iter_rows(spec)
            first = next(rows, None)
            if first is None:
                raise ValueError("source produced no rows")
        except Exception as exc:  # noqa: BLE001
            print(f"SKIP {name}: {exc}", file=sys.stderr)
            per_source[name]["error"] = str(exc)
            continue
        cap = spec.get("max_rows") or 10**9
        for row in itertools.chain([first], itertools.islice(rows, cap - 1)):
            per_source[name]["rows_seen"] += 1
            stats["seen"] += 1
            if per_source[name]["rows_seen"] % 50000 == 0:
                print(f"  {name}: {per_source[name]['rows_seen']} rows, "
                      f"{per_source[name]['accepted']} kept, rss {rss_mb()} MiB", flush=True)
            msgs = to_messages(row, name)
            if not msgs:
                stats["reject:normalize"] += 1
                continue
            problem = quality_problem(msgs, name)
            if problem:
                stats[f"reject:{problem}"] += 1
                continue
            problem = math_problem(msgs, row, name)
            if problem:
                stats[f"reject:{problem}"] += 1
                continue
            instruction = next((m["content"] for m in msgs if m["role"] == "user"), "")
            if contaminated(instruction + " " + assistant_text(msgs), contam_grams, contam_n):
                stats["reject:contamination"] += 1
                continue
            category = classify(instruction, sum(m["role"] == "assistant" for m in msgs), name)
            per_source[name]["accepted"] += 1
            stats[f"accepted:{category}"] += 1
            # Reservoir sample into the category buffer.
            seen_per_category[category] += 1
            buf = buffers[category]
            record = {"messages": msgs, "category": category, "source": name}
            if len(buf) < capacity[category]:
                buf.append(record)
            else:
                j = rng.randrange(seen_per_category[category])
                if j < capacity[category]:
                    buf[j] = record

    # Token budget filter, near dedup, quota trim.
    dedup = NearDedup()
    final = []
    final_by_cat = Counter()
    dropped = Counter()
    for category in QUOTAS:
        kept = 0
        for record in buffers[category]:
            text = "\n".join(m["content"] for m in record["messages"])
            ids = tokenizer.apply_chat_template(record["messages"], tokenize=True)
            if len(ids) > args.max_tokens:
                dropped["over_length"] += 1
                continue
            if not dedup.add(text, category):
                dropped["near_duplicate"] += 1
                continue
            record["tokens"] = len(ids)
            final.append(record)
            kept += 1
            if kept >= QUOTAS[category]:
                break
        final_by_cat[category] = kept
        if kept < QUOTAS[category]:
            print(f"warning: {category} only reached {kept}/{QUOTAS[category]}", flush=True)

    # Fill up to target with remaining deduplicated examples, round-robin.
    if len(final) < args.target:
        leftovers = []
        used = set(map(id, final))
        for category in QUOTAS:
            for record in buffers[category]:
                if id(record) not in used:
                    leftovers.append(record)
        rng.shuffle(leftovers)
        for record in leftovers:
            if len(final) >= args.target:
                break
            text = "\n".join(m["content"] for m in record["messages"])
            ids = tokenizer.apply_chat_template(record["messages"], tokenize=True)
            if len(ids) > args.max_tokens or not dedup.add(text, record["category"]):
                continue
            record["tokens"] = len(ids)
            final.append(record)
            final_by_cat[record["category"]] += 1

    rng.shuffle(final)
    # Stratified split by category.
    by_cat = defaultdict(list)
    for record in final:
        by_cat[record["category"]].append(record)
    train, val, test = [], [], []
    for category, records in by_cat.items():
        rng.shuffle(records)
        n = len(records)
        n_val = max(10, int(n * 0.02))
        n_test = max(10, int(n * 0.01))
        val += records[:n_val]
        test += records[n_val:n_val + n_test]
        train += records[n_val + n_test:]
    for name, rows in (("train", train), ("val", val), ("test", test)):
        rng.shuffle(rows)
        with (args.out / f"{name}.jsonl").open("w", encoding="utf-8") as handle:
            for record in rows:
                handle.write(json.dumps(record, ensure_ascii=False) + "\n")

    tokens = Counter()
    for record in final:
        tokens["total"] += record["tokens"]
    manifest = {
        "created": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "seed": args.seed,
        "max_tokens": args.max_tokens,
        "target": args.target,
        "counts": {"train": len(train), "val": len(val), "test": len(test), "total": len(final)},
        "by_category": dict(final_by_cat),
        "quotas": QUOTAS,
        "tokens": {"train_plus_eval": tokens["total"],
                    "average_example": round(tokens["total"] / max(1, len(final)), 1)},
        "sources": per_source,
        "stats": dict(stats),
        "dropped_after_sampling": dict(dropped),
        "files": {},
    }
    for name in ("train", "val", "test"):
        path = args.out / f"{name}.jsonl"
        manifest["files"][name] = hashlib.sha256(path.read_bytes()).hexdigest()
    (args.out / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
    print(json.dumps({k: manifest[k] for k in ("counts", "by_category", "tokens")}, indent=2))
    print(f"dataset written to {args.out}")


if __name__ == "__main__":
    main()
