# Cotorra

Open-source voice dictation for macOS that runs entirely on your Mac. Hold a key, speak, and cleaned-up text appears in whatever app you are using.

> Early development. There are no public builds yet.

## What it does

- **Dictation anywhere**: hold `Fn` to talk, double-tap for hands-free, `Esc` to cancel.
- **Local speech recognition**: open models (Parakeet, Whisper) running on Apple Silicon.
- **Local cleanup**: a small on-device language model removes fillers, fixes punctuation and applies your self-corrections, using the app you are in and your own vocabulary as context.
- **Out of the way**: a small pill appears only while you dictate, wherever you drag it.
- **No account, no telemetry**: audio and text stay on your computer.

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

## License

[MIT](LICENSE). Speech and language models are downloaded separately and carry their own licenses.
