#!/usr/bin/env python3
"""What the speech model writes when a name is said to it.

    scripts/hear-names.py Vercel "Supabase|Supabeis" ...

Says each name with the Mac's own voices inside Spanish and English sentences,
feeds the clips to a debug build (`cotorra --dictate-file`) and prints, for
each name, what came back and how often. After a bar come other ways to write
the name so that a Spanish voice says it as a Spanish speaker would.

It is how the forms in `src-tauri/src/audio_toolkit/known_names.tsv` were
found. Pick by hand what goes there: a synthetic voice also makes the model
hear things nobody would say, and a form that is an ordinary word has no place
in the list (see `known_names.rs`).

Needs `COTORRA_DATA_DIR`, a test profile with a speech model, no vocabulary and
the cleanup off. Voices that are not installed are skipped.
"""

import collections
import json
import os
import pathlib
import re
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
COTORRA = ROOT / "src-tauri/target/debug/cotorra"
SPANISH = (
    ["Mónica", "Paulina", "Eddy (Español (España))", "Flo (Español (España))"],
    [
        ("Lo he subido a {} esta mañana.", r"subid[oa]s? (?:a |al )?(.*?) esta mañana"),
        ("Estamos usando {} en el proyecto.", r"usando (.*?) en el proyecto"),
        ("Hemos visto que {} funciona bastante bien.", r"visto que (.*?) funciona bastante"),
    ],
)
ENGLISH = (
    ["Samantha", "Daniel", "Reed (Inglés (EE. UU.))"],
    [
        ("We moved it to {} last week.", r"moved (?:it )?(?:to )?(.*?) last week"),
        ("I think {} is the best option.", r"think (?:that )?(.*?) is the best"),
    ],
)


def say(voice, text, wav):
    """Whether the clip was made: `say` hangs now and then."""
    aiff = wav.with_suffix(".aiff")
    try:
        subprocess.run(["say", "-v", voice, "-o", aiff, text], check=True, timeout=20)
        convert = ["afconvert", "-f", "WAVE", "-d", "LEI16@16000", "-c", "1"]
        subprocess.run([*convert, aiff, wav], check=True)
    except (subprocess.CalledProcessError, subprocess.TimeoutExpired):
        return False
    finally:
        aiff.unlink(missing_ok=True)
    return True


def main():
    if len(sys.argv) < 2 or "COTORRA_DATA_DIR" not in os.environ:
        sys.exit(__doc__)
    with tempfile.TemporaryDirectory() as folder:
        clips = {}
        for name, *respelt in (arg.split("|") for arg in sys.argv[1:]):
            for (voices, sentences), said in ((SPANISH, [name, *respelt]), (ENGLISH, [name])):
                for n, word in enumerate(said):
                    for m, voice in enumerate(voices):
                        sentence, pattern = sentences[(n + m) % len(sentences)]
                        wav = pathlib.Path(folder) / f"{len(clips):05}.wav"
                        if say(voice, sentence.format(word), wav):
                            clips[wav.name] = (name, pattern)
        lines = subprocess.run(
            [COTORRA, "--dictate-file", folder, "--fast", "--json"],
            check=True,
            capture_output=True,
            text=True,
            # What the model wrote, before the list mends it.
            env={**os.environ, "COTORRA_KNOWN_NAMES": "0"},
        ).stdout.splitlines()
    heard = collections.defaultdict(collections.Counter)
    for line in lines:
        if not line.startswith("{"):
            continue
        result = json.loads(line)
        name, pattern = clips[os.path.basename(result["file"])]
        found = re.search(pattern, result["transcript"], re.IGNORECASE)
        heard[name][found[1].strip(" ,.;:") if found else "?"] += 1
    for name, forms in heard.items():
        listed = ", ".join(f"{form} ×{times}" for form, times in forms.most_common())
        print(f"{name}\t{listed}")


if __name__ == "__main__":
    main()
