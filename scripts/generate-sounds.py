#!/usr/bin/env python3
"""Synthesize Cotorra's dictation cues. Run python3 scripts/generate-sounds.py.

Every cue is the same soft knock on a block of wood, played at one or two
pitches. The mic opens on two notes that rise a fourth and closes on the same
two falling. A cancellation is one low knock, a failure two that step down,
and the lock sits an octave above the opening.

The knock is a formula, not a recording: ten partials that die away in a few
hundredths of a second and a breath of noise for the mallet. A higher note is
the same knock played faster, as a smaller block would sound. Mono 16-bit PCM,
44.1 kHz. No samples or third-party packages.

    --out DIR   write there instead of src-tauri/resources
"""

import math
import random
import struct
import sys
import wave
from pathlib import Path

RATE = 44100
OUT = Path(__file__).resolve().parent.parent / "src-tauri" / "resources"

# The pitch the ear gives the knock as written below.
PITCH = 298.0
# (Hz, level, rise in s, decay in s, phase). The lowest four are the block
# ringing; the rest are gone in a few milliseconds and are the knock itself.
PARTIALS = [
    (153.8, 0.063, 0.0001, 0.0019, 2.25),
    (203.9, 0.200, 0.0001, 0.0150, 1.46),
    (260.1, 0.143, 0.0100, 0.0153, 1.41),
    (297.9, 0.477, 0.0023, 0.0231, 5.47),
    (311.9, 0.339, 0.0044, 0.0135, 5.05),
    (445.4, 0.276, 0.0001, 0.0098, 2.12),
    (576.8, 0.999, 0.0001, 0.0020, 1.25),
    (677.1, 0.364, 0.0008, 0.0072, 0.15),
    (929.4, 0.198, 0.0004, 0.0059, 5.06),
    (1802.1, 0.058, 0.0003, 0.0056, 5.63),
]
MALLET_LEVEL = 0.740
MALLET_DECAY = 0.0037
MALLET_RATE = 4 * RATE


def mallet_noise() -> list[float]:
    """30 ms of noise between 1.2 and 6 kHz, the same on every run."""
    rng = random.Random(7)
    above = math.exp(-math.tau * 6000 / MALLET_RATE)
    below = math.exp(-math.tau * 1200 / MALLET_RATE)
    first = second = low = slow = 0.0
    out = []
    for _ in range(round(0.03 * MALLET_RATE)):
        # Three poles: one alone leaves a hiss above 10 kHz that wood has not.
        first = above * first + (1 - above) * rng.uniform(-1, 1)
        second = above * second + (1 - above) * first
        low = above * low + (1 - above) * second
        slow = below * slow + (1 - below) * low
        out.append(low - slow)
    return out


MALLET = mallet_noise()


def knock(t: float) -> float:
    if t <= 0:
        return 0.0
    value = sum(
        level * (1 - math.exp(-t / rise)) * math.exp(-t / decay) * math.sin(math.tau * hz * t + phase)
        for hz, level, rise, decay, phase in PARTIALS
    )
    at = t * MALLET_RATE
    index = int(at)
    if index + 1 < len(MALLET):
        noise = MALLET[index] + (at - index) * (MALLET[index + 1] - MALLET[index])
        value += MALLET_LEVEL * math.exp(-t / MALLET_DECAY) * noise
    return value


def note(t: float, hz: float, ring: float) -> float:
    """The knock at `hz`. `ring` cuts short what a low note would leave over
    the next one. Both edges meet silence without a click."""
    if t <= 0:
        return 0.0
    attack = math.sin(math.pi / 2 * min(t / 0.0005, 1)) ** 2
    return attack * math.exp(-t / ring) * knock(t * hz / PITCH)


def write(name: str, duration: float, peak_db: float, *notes: tuple) -> None:
    samples = []
    for i in range(round(RATE * duration)):
        t = i / RATE
        value = sum(note(t - delay, hz, ring) for delay, hz, ring in notes)
        samples.append(value * min(1, (duration - t) / 0.018))
    samples[0] = samples[-1] = 0.0
    scale = 32767 * 10 ** (peak_db / 20) / max(map(abs, samples))
    frames = b"".join(struct.pack("<h", round(s * scale)) for s in samples)
    path = OUT / f"cotorra_{name}.wav"
    with wave.open(str(path), "wb") as out:
        out.setnchannels(1)
        out.setsampwidth(2)
        out.setframerate(RATE)
        out.writeframes(frames)
    print(f"wrote {path}")


if "--out" in sys.argv:
    OUT = Path(sys.argv[sys.argv.index("--out") + 1])
    OUT.mkdir(parents=True, exist_ok=True)

# A knock is over sooner than a tone, so it peaks higher on the meter to be
# as loud to the ear as the tones these replaced (which peaked at -11 dB).
write("start", 0.27, -7.5, (0, 294, 0.104), (0.075, 392, 0.130))
write("stop", 0.27, -7.0, (0, 392, 0.104), (0.075, 294, 0.130))
write("cancel", 0.18, -10.5, (0, 196, 0.099))
write("error", 0.29, -10.0, (0, 330, 0.075), (0.115, 262, 0.099))
# The lock clicks into place an octave above the mic's opening notes.
write("lock", 0.19, -8.5, (0, 523, 0.060), (0.057, 698, 0.078))
write("success", 0.28, -6.0, (0, 587, 0.104), (0.083, 784, 0.122))
write("info", 0.21, -7.5, (0, 494, 0.101))
write("warning", 0.25, -7.0, (0, 392, 0.143), (0.090, 349, 0.088))
