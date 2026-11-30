#!/usr/bin/env python3
"""Measure local cleanup models on the dictation samples.

For each model it starts `llama-server`, warms the prompt cache, runs every
sample in samples.json once and records latency plus the guard checks. Run it
again after changing prompt.py or adding a model to see what moved.

    python3 bench/cleanup/bench.py --models-dir ~/.cache/eco-bench/models
    python3 bench/cleanup/bench.py --only qwen35-0.8b,spokenly --out /tmp/run.json

Needs `llama-server` on PATH (`brew install llama.cpp`). Standard library only.

This asks the bare model. The app runs code after it (figures for clock
times, fillers that open a sentence, list items; see `output_rules`), so the
samples for those fail here by design: score the real path with a debug
build's `cotorra --clean-text bench/cleanup/samples.json` (`--pieces` for the
cut made while the user speaks, `--cleanup-model spokenly-cleanup-1`).
"""

from __future__ import annotations

import argparse
import difflib
import json
import os
import re
import statistics
import subprocess
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import prompt as P  # noqa: E402

HERE = Path(__file__).parent
PORT = 8791

# kind: how the model expects its input.
#   chat       general instruct model: our system prompt, examples and context
#   openwhispr OpenWhispr's fine-tune, with the short prompt it was trained on
#   spokenly   Spokenly's fine-tune, raw `key: value` completion
MODELS = [
    {"id": "qwen35-0.8b", "file": "Qwen3.5-0.8B-Q4_K_M.gguf", "kind": "chat"},
    {"id": "lfm25-1.2b", "file": "LFM2.5-1.2B-Instruct-Q4_K_M.gguf", "kind": "chat"},
    {"id": "qwen35-2b", "file": "Qwen3.5-2B-Q4_K_M.gguf", "kind": "chat"},
    {"id": "gemma4-e2b", "file": "gemma-4-E2B-it-Q4_K_M.gguf", "kind": "chat"},
    {"id": "spokenly", "file": "cleanup-1-q8_0.gguf", "kind": "spokenly"},
    {"id": "openwhispr-0.8b", "file": "openwhispr-cleanup-0.8b-v1-Q8_0.gguf", "kind": "openwhispr"},
    {"id": "openwhispr-2b", "file": "openwhispr-cleanup-2b-v1-Q4_K_M.gguf", "kind": "openwhispr"},
]


def post(path: str, body: dict, timeout: float = 120) -> dict:
    req = urllib.request.Request(
        f"http://127.0.0.1:{PORT}{path}",
        data=json.dumps(body).encode(),
        headers={"Content-Type": "application/json"},
    )
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        return json.loads(resp.read())


def wait_ready(proc: subprocess.Popen, timeout: float = 120) -> float:
    start = time.monotonic()
    while time.monotonic() - start < timeout:
        if proc.poll() is not None:
            raise RuntimeError("llama-server exited during startup")
        try:
            with urllib.request.urlopen(f"http://127.0.0.1:{PORT}/health", timeout=1) as r:
                if r.status == 200:
                    return time.monotonic() - start
        except (urllib.error.URLError, ConnectionError, OSError):
            pass
        time.sleep(0.1)
    raise RuntimeError("llama-server did not become ready")


def max_tokens_for(text: str) -> int:
    # Cleanup never needs much more room than the input; a tight cap also
    # bounds the damage when a model starts answering instead of cleaning.
    return int(len(text) / 2.2) + 48


def run_one(kind: str, sample: dict) -> tuple[str, dict, float]:
    text = sample["text"]
    start = time.monotonic()
    if kind == "spokenly":
        resp = post(
            "/completion",
            {
                "prompt": P.spokenly_prompt(sample),
                "temperature": 0,
                "n_predict": max_tokens_for(text),
                "cache_prompt": True,
            },
        )
        out = resp.get("content", "")
    else:
        messages = P.openwhispr_messages(sample) if kind == "openwhispr" else P.chat_messages(sample)
        resp = post(
            "/v1/chat/completions",
            {
                "messages": messages,
                "temperature": 0,
                "max_tokens": max_tokens_for(text),
                "cache_prompt": True,
                "chat_template_kwargs": {"enable_thinking": False},
            },
        )
        out = resp["choices"][0]["message"].get("content") or ""
    elapsed = time.monotonic() - start
    return P.postprocess(out), resp.get("timings", {}), elapsed


def norm(s: str) -> str:
    return re.sub(r"\s+", " ", s.strip().lower())


def has(out: str, needle: str) -> bool:
    """Whole-word match for plain words, so "um" does not hit "documented"."""
    if re.fullmatch(r"[\w ]+", needle):
        return re.search(rf"(?<!\w){re.escape(needle)}(?!\w)", out) is not None
    return needle in out


def check(sample: dict, out: str) -> dict:
    # A must_contain entry may list alternatives: "diez|10".
    missing = [
        m
        for m in sample.get("must_contain", [])
        if not any(has(out, alt) for alt in m.split("|"))
    ]
    forbidden = [m for m in sample.get("must_not_contain", []) if has(out, m)]
    ratio = len(out) / max(1, len(sample["text"]))
    return {
        "missing": missing,
        "forbidden": forbidden,
        "length_ratio": round(ratio, 2),
        "similarity": round(
            difflib.SequenceMatcher(None, norm(out), norm(sample["expected"])).ratio(), 3
        ),
        "passed": not missing and not forbidden and 0.3 <= ratio <= 1.6,
    }


def bench_model(model: dict, models_dir: Path, samples: list[dict]) -> dict:
    path = models_dir / model["file"]
    if not path.exists():
        return {"id": model["id"], "skipped": f"missing {path}"}
    cmd = [
        "llama-server", "-m", str(path), "--port", str(PORT), "--host", "127.0.0.1",
        "-np", "1", "-c", "4096", "-ngl", "99", "--jinja", "--reasoning-budget", "0",
        "--no-webui",
    ]  # fmt: skip
    log = open(os.devnull, "w")
    proc = subprocess.Popen(cmd, stdout=log, stderr=log)
    try:
        load_s = wait_ready(proc)
        # Warm-up primes the prompt cache with the fixed prefix, as the app
        # does when recording starts.
        warm = {"id": "warmup", "lang": "en", "text": "Hello, this is a test.", "expected": ""}
        _, _, first_s = run_one(model["kind"], warm)
        rows = []
        for sample in samples:
            out, timings, elapsed = run_one(model["kind"], sample)
            rows.append(
                {
                    "id": sample["id"],
                    "ms": round(elapsed * 1000),
                    "prompt_n": timings.get("prompt_n"),
                    "cache_n": timings.get("cache_n"),
                    "prompt_ms": round(timings.get("prompt_ms") or 0),
                    "predicted_n": timings.get("predicted_n"),
                    "tok_per_s": round(timings.get("predicted_per_second") or 0, 1),
                    "output": out,
                    **check(sample, out),
                }
            )
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            proc.kill()
    ms = [r["ms"] for r in rows]
    short = [r["ms"] for r, s in zip(rows, samples) if len(s["text"]) < 160]
    return {
        "id": model["id"],
        "file": model["file"],
        "load_s": round(load_s, 2),
        "first_request_ms": round(first_s * 1000),
        "median_ms": round(statistics.median(ms)),
        "p90_ms": round(statistics.quantiles(ms, n=10)[8]),
        "max_ms": max(ms),
        "median_short_ms": round(statistics.median(short)) if short else None,
        "median_tok_per_s": round(statistics.median(r["tok_per_s"] for r in rows), 1),
        "passed": sum(r["passed"] for r in rows),
        "total": len(rows),
        "mean_similarity": round(statistics.mean(r["similarity"] for r in rows), 3),
        "rows": rows,
    }


def main() -> None:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--models-dir", type=Path, default=Path.home() / ".cache/eco-bench/models")
    ap.add_argument("--only", help="comma-separated model ids")
    ap.add_argument("--out", type=Path, help="write full results as JSON")
    ap.add_argument("--show", action="store_true", help="print every output")
    args = ap.parse_args()

    samples = json.loads((HERE / "samples.json").read_text())
    wanted = set(args.only.split(",")) if args.only else None
    results = []
    for model in MODELS:
        if wanted and model["id"] not in wanted:
            continue
        print(f"== {model['id']}", flush=True)
        res = bench_model(model, args.models_dir.expanduser(), samples)
        results.append(res)
        if "skipped" in res:
            print(f"   skipped: {res['skipped']}")
            continue
        print(
            f"   load {res['load_s']}s  first {res['first_request_ms']}ms  "
            f"median {res['median_ms']}ms  short {res['median_short_ms']}ms  "
            f"p90 {res['p90_ms']}ms  max {res['max_ms']}ms  {res['median_tok_per_s']} tok/s  "
            f"checks {res['passed']}/{res['total']}  sim {res['mean_similarity']}",
            flush=True,
        )
        for r in res["rows"]:
            if args.show or not r["passed"]:
                flag = "ok  " if r["passed"] else "FAIL"
                why = ""
                if r["missing"]:
                    why += f" missing={r['missing']}"
                if r["forbidden"]:
                    why += f" forbidden={r['forbidden']}"
                print(f"   {flag} {r['id']} ({r['ms']}ms){why}\n        {r['output']!r}")
    if args.out:
        args.out.write_text(json.dumps(results, ensure_ascii=False, indent=2))
        print(f"wrote {args.out}")


if __name__ == "__main__":
    main()
