# Cotorra

Open-source voice dictation for macOS that runs entirely on your Mac. Hold a key, speak, and cleaned-up text appears in whatever app you are using.

> Early development. There are no public builds yet.

## What it does

- **Dictation anywhere**: hold `Fn` to talk, double-tap for hands-free, `Esc` to cancel.
- **Local speech recognition**: open models (Parakeet, Whisper) running on Apple Silicon.
- **Local cleanup**: a small on-device language model removes fillers, fixes punctuation and applies your self-corrections, using the app you are in and your own vocabulary as context.
- **Out of the way**: a small pill appears only while you dictate, wherever you drag it.
- **No account or telemetry.** Dictation runs locally. Optional post-processing providers and custom hooks can receive text if you configure them. See [Privacy](site/src/pages/privacy.astro) for storage, permissions and network access.

## Requirements

macOS 14 or later on Apple Silicon.

## Development

You need [Rust](https://rustup.rs/), [Bun](https://bun.sh/), CMake (`brew install cmake`) and the Xcode Command Line Tools.

```bash
bun install
scripts/build-llama-server.sh   # once: builds the sidecar that runs the cleanup model
bun run tauri dev
```

See [AGENTS.md](AGENTS.md) for the architecture and conventions.

## Credits

Cotorra is a fork of [Handy](https://github.com/cjpais/Handy) by CJ Pais, which provides the speech engine, recording and text insertion this app builds on. It is not affiliated with or endorsed by Handy.

## Models

Cotorra downloads its speech and cleanup models during setup, or later when you pick another in Settings. Only the small voice detector ships inside the app.

| Model                                                             | Used for                                     | By                                                                                                                                                            | License                                                   |
| ----------------------------------------------------------------- | -------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------- |
| [Parakeet Ultra](https://huggingface.co/moondream/parakeet-ultra) | Speech recognition (default)                 | Moondream, trained from NVIDIA's Parakeet TDT; [converted to GGUF](https://huggingface.co/handy-computer/parakeet-ultra-gguf) by Handy, weights not retrained | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| [Gemma 4 E2B](https://huggingface.co/google/gemma-4-E2B-it)       | Cleanup (default on Macs with 16 GB or more) | Google; [converted to GGUF](https://huggingface.co/unsloth/gemma-4-E2B-it-GGUF) by Unsloth                                                                    | [Apache 2.0](https://www.apache.org/licenses/LICENSE-2.0) |
| [Cleanup 1](https://huggingface.co/spokenly/cleanup-1)            | Cleanup (default on Macs with less memory)   | Spokenly, trained from Alibaba's Qwen3                                                                                                                        | [Apache 2.0](https://www.apache.org/licenses/LICENSE-2.0) |
| [Silero VAD](https://github.com/snakers4/silero-vad)              | Telling speech from silence (bundled)        | Silero Team                                                                                                                                                   | [MIT](src-tauri/resources/models/silero-vad-LICENSE.txt)  |

The app can download other speech models as well; each is published on Hugging Face under its own license.

## License

[MIT](LICENSE). The models above carry their own licenses.
