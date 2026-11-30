#!/usr/bin/env python3
"""Generate the app's own feedback sounds.

Two soft notes a fourth apart: rising when dictation starts, falling when it
ends. Each note is a sine with two quiet overtones, a 4 ms attack and a fast
exponential decay, so it reads as a small tap rather than a beep.

    python3 scripts/generate-sounds.py

Writes src-tauri/resources/cotorra_start.wav and cotorra_stop.wav. Standard library only.
"""

import math
import struct
import wave
from pathlib import Path

RATE = 44100
OUT = Path(__file__).resolve().parent.parent / "src-tauri" / "resources"

LOW, HIGH = 493.88, 659.25  # B4, E5
PEAK = 0.30  # about -10 dBFS: present, never startling
ATTACK = 0.004
DECAY = 0.055  # time constant of the exponential tail
GAP = 0.075  # second note starts this long after the first
LENGTH = 0.36


def note(freq: float, t: float) -> float:
    if t < 0:
        return 0.0
    envelope = min(1.0, t / ATTACK) * math.exp(-t / DECAY)
    tone = (
        math.sin(2 * math.pi * freq * t)
        + 0.22 * math.sin(2 * math.pi * 2 * freq * t)
        + 0.06 * math.sin(2 * math.pi * 3 * freq * t)
    )
    return envelope * tone


def render(first: float, second: float) -> bytes:
    samples = [
        note(first, i / RATE) + 0.85 * note(second, i / RATE - GAP)
        for i in range(int(RATE * LENGTH))
    ]
    scale = PEAK / max(abs(s) for s in samples)
    return b"".join(struct.pack("<h", int(s * scale * 32767)) for s in samples)


def write(name: str, frames: bytes) -> None:
    with wave.open(str(OUT / name), "wb") as out:
        out.setnchannels(1)
        out.setsampwidth(2)
        out.setframerate(RATE)
        out.writeframes(frames)
    print(f"wrote {OUT / name}")


write("cotorra_start.wav", render(LOW, HIGH))
write("cotorra_stop.wav", render(HIGH, LOW))
