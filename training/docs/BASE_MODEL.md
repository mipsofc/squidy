# Base model selection

Measured server: ThinkPad T470, Intel i5-7200U (2 cores / 4 threads, AVX2, no
AVX-512), Intel HD 620 (no discrete GPU, no CUDA), 7.5 GiB RAM, 2 GiB swap,
234 GB NVMe. Training is CPU-only in BF16 with FP32 matmuls.

## Candidates (structural facts from the model cards)

| Model | Params | Layers | Context | Licence | Trainable here |
|---|---|---|---|---|---|
| Qwen2.5-0.5B-Instruct | 0.49B | 24 | 32k | Apache-2.0 | yes, fast |
| Llama-3.2-1B-Instruct | 1.24B | 16 | 128k | Llama 3.2 | yes |
| Qwen2.5-1.5B-Instruct | 1.54B | 28 | 32k | Apache-2.0 | yes |
| Qwen2.5-Coder-1.5B-Instruct | 1.54B | 28 | 32k | Apache-2.0 | yes |
| SmolLM2-1.7B-Instruct | 1.71B | 24 | 8k | Apache-2.0 | yes |
| Qwen3-1.7B | 1.72B | 28 | 32k | Apache-2.0 | yes |
| Gemma-2-2B-it | 2.61B | 26 | 8k | Gemma | marginal |
| Qwen2.5-3B-Instruct | 3.09B | 36 | 32k | Apache-2.0 | no |
| Llama-3.2-3B-Instruct | 3.21B | 28 | 128k | Llama 3.2 | no |

## Why the ceiling is about 1.7B

A frozen BF16 base costs about 1.05 GB per billion parameters. The 1.5B base is
~3.1 GB, a 2.6B model ~5.2 GB and a 3.1B model ~6.2 GB. With the OS, Ollama and
activation memory on a 7.5 GiB laptop, 1.7B is the practical training ceiling.
Larger models can run quantized for inference but cannot be fine-tuned here, and
an untrainable model cannot become "more intelligent" through this pipeline.

## Choice

Keep **Qwen2.5-Coder-1.5B-Instruct** (revision `2e1fd397…`) as the base:

- It is already downloaded and checksum-verified on the server, and the whole
  LoRA → merge → GGUF → Ollama pipeline is proven on it.
- At 1.54B it is comfortably trainable on this CPU and runs at interactive
  speed once quantized (measured ~14 tokens/s for short replies).
- It is Apache-2.0, so the merged model stays redistributable.
- Its architecture (28 layers, 12 Q heads, 2 KV heads, 32k context, tied
  embeddings) keeps the KV cache small, which matters on a CPU server.

Qwen2.5-1.5B-Instruct (generalist) would trade code strength for general
knowledge; broad SFT on the mixed dataset is expected to close much of that gap
while keeping the stronger code prior. Larger models were rejected on the
measured memory limit, not on quality.

The Kraken identity comes from the system prompt and the fine-tune, not from
the base model's name.
