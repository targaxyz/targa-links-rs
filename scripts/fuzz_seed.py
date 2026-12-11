#!/usr/bin/env python3
"""Seed the fuzz corpus of the `findings` target with the test corpora.

    python3 scripts/fuzz_seed.py
    cargo +nightly fuzz run findings

Each line of tests/disguised.json and tests/innocent.json becomes one input:
a first byte that picks the options, then the text. The fuzzer mutates from
real links and real sentences instead of starting from nothing.
"""

from __future__ import annotations

import hashlib
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "fuzz" / "corpus" / "findings"


def main() -> None:
    disguised = json.loads((ROOT / "tests" / "disguised.json").read_text(encoding="utf-8"))
    innocent = json.loads((ROOT / "tests" / "innocent.json").read_text(encoding="utf-8"))
    lines = [case["text"] for case in disguised["cases"]] + innocent["lines"]
    lines += [f"[{text}]({text})" for text in lines[:40]]
    lines += [f'<a href="{text}">{text}</a>' for text in lines[:40]]
    OUT.mkdir(parents=True, exist_ok=True)
    for n, line in enumerate(lines):
        data = bytes([n % 256]) + line.encode("utf-8")
        (OUT / hashlib.sha1(data).hexdigest()).write_bytes(data)
    print(f"wrote {len(lines)} inputs to {OUT}")


if __name__ == "__main__":
    main()
