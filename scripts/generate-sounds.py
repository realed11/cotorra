#!/usr/bin/env python3
"""Synthesize Cotorra's dictation cues. Run python3 scripts/generate-sounds.py.

A soft tap that lifts as the mic opens and settles when it closes. Cancellation
falls further and dies away faster. A missed dictation gets two muted knocks.
Mono 16-bit PCM, 44.1 kHz. No samples or third-party packages.
"""

import math
import struct
import wave
from pathlib import Path

RATE = 44100
OUT = Path(__file__).resolve().parent.parent / "src-tauri" / "resources"


def tap(t: float, start: float, end: float, decay: float) -> float:
    if t <= 0:
        return 0.0
    # Integrate an exponential pitch glide. A short, brighter attack softens
    # into the fundamental. Both edges meet silence without a click.
    glide = 0.045
    phase = math.tau * (end * t + (start - end) * glide * (1 - math.exp(-t / glide)))
    attack = math.sin(math.pi / 2 * min(t / 0.006, 1)) ** 2
    body = math.sin(phase) + 0.18 * math.exp(-t / 0.035) * math.sin(2 * phase)
    return attack * math.exp(-t / decay) * body


def write(name: str, duration: float, *taps: tuple, peak_db: float = -11) -> None:
    samples = []
    for i in range(round(RATE * duration)):
        t = i / RATE
        value = sum(tap(t - delay, *note) for delay, *note in taps)
        samples.append(value * min(1, (duration - t) / 0.018))
    scale = 32767 * 10 ** (peak_db / 20) / max(map(abs, samples))
    frames = b"".join(struct.pack("<h", round(s * scale)) for s in samples)
    path = OUT / f"cotorra_{name}.wav"
    with wave.open(str(path), "wb") as out:
        out.setnchannels(1)
        out.setsampwidth(2)
        out.setframerate(RATE)
        out.writeframes(frames)
    print(f"wrote {path}")


write("start", 0.25, (0, 294, 350, 0.050))
write("stop", 0.25, (0, 350, 294, 0.050))
write("cancel", 0.18, (0, 310, 196, 0.038), peak_db=-13)
write("error", 0.29, (0, 350, 330, 0.029), (0.115, 294, 262, 0.038), peak_db=-12)
# The lock clicks into place a fifth above the mic's opening tone.
write("lock", 0.19, (0, 488, 523, 0.023), (0.057, 634, 698, 0.030), peak_db=-13)
write("success", 0.28, (0, 522, 587, 0.040), (0.083, 740, 784, 0.047), peak_db=-13)
write("info", 0.21, (0, 442, 494, 0.039), peak_db=-13)
write("warning", 0.25, (0, 466, 392, 0.055), (0.090, 392, 349, 0.034), peak_db=-13)
