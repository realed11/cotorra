<p align="center">
  <img src="src-tauri/icons/128x128.png" width="92" alt="">
</p>
<h1 align="center">Cotorra</h1>
<p align="center">
  <strong>Offline voice dictation for Mac</strong><br>
  An open-source alternative to Wispr Flow and Willow.
</p>
<p align="center">
  <a href="https://cotorra-mac.vercel.app/">Website</a> ·
  <a href="#install">Install</a> ·
  <a href="https://cotorra-mac.vercel.app/privacy/">Privacy</a> ·
  <a href="README.es.md">Español</a>
</p>

Hold <kbd>Fn</kbd> and speak in the app you’re using. Change your mind halfway through a sentence. When you let go, Cotorra inserts the corrected text at your cursor. Speech recognition and cleanup run on your Mac, even offline after setup.

<p align="center">
  <a href="https://cotorra-mac.vercel.app/#demo"><img width="720" src="docs/demo-en.gif" alt="Simulated dictation. The speaker changes Tuesday to Wednesday. Cotorra inserts “Let’s meet on Wednesday at 10:30.”"></a>
</p>

## Install

Free, for Apple Silicon Macs (M1 or later) running macOS 14 or newer. With [Homebrew](https://brew.sh/):

```sh
brew install --cask realed11/cotorra/cotorra
```

Or download the [disk image](https://github.com/realed11/cotorra/releases/latest/download/Cotorra.dmg), open it and drag Cotorra to Applications. The app is signed and notarised by Apple and checks for new versions itself. You can also [build it from source](#build).

1. Choose your languages and grant Microphone and Accessibility access so Cotorra can hear you and insert text.
2. Download the models. The default pair takes about 1.4 GB on Macs with less than 16 GB of memory and 3.9 GB on larger Macs. Your language choices can change the download.
3. Open a note, hold <kbd>Fn</kbd>, speak and release. Double-tap <kbd>Fn</kbd> to dictate hands-free and tap again to finish. Press <kbd>Esc</kbd> to cancel.

## Try it in your own words

- **Write a message.** Say “Um, let’s meet on Tuesday, no, sorry, Wednesday at ten thirty.” Cotorra writes “Let’s meet on Wednesday at 10:30.”
- **Dictate a list.** Say “first”, “second” and “third” to number items. Pause around “new line” or “new paragraph” to control the layout.
- **Teach it a name.** Add a spelling to Vocabulary, or let Cotorra learn from names you correct after dictating.
- **Reuse a phrase.** Set up “my office” as a text shortcut for your full address. Choose a tone for different apps.
- **Transcribe a recording.** Drop an audio or video file onto the window and find the result in Dictations.

<details>
<summary>See the Summary screen with sample data</summary>

![Cotorra’s Summary screen with recent dictations, word count and estimated time saved](site/public/summary-en.png)

</details>

## Build

Install the Xcode Command Line Tools, [Rust](https://rustup.rs/), [Bun](https://bun.sh/) and [CMake](https://cmake.org/download/). Then run the following in Terminal.

```sh
git clone https://github.com/realed11/cotorra.git
cd cotorra
bun install --frozen-lockfile
scripts/build-llama-server.sh
bun run tauri dev
```

The script builds the local cleanup server. Run it once and again when the pinned version of llama.cpp changes. For subsequent development sessions, use `bun run tauri dev`. The first run is the same as after [installing](#install).

## Privacy

No account, subscription, word limit or app telemetry. By default, Cotorra keeps the last 200 dictations and their recordings locally. Cancelled audio may be kept for recovery. You can change retention in Settings.

The app connects to download models and check for updates. Optional processing services and custom hooks can receive text if you configure them. Read [what Cotorra stores, reads and sends](https://cotorra-mac.vercel.app/privacy/) before sharing logs or changing integrations.

## Contribute

[Report a bug or suggest a feature](https://github.com/realed11/cotorra/issues/new). For dictation issues, include a fictional sentence, the result you expected, the actual result, your language and the selected models. Keep private recordings, logs and keys out of public issues.

For code changes, see the [architecture and conventions](AGENTS.md). If you fix a cleanup error, add a regression case to [the sample set](bench/cleanup/samples.json) and describe how you tested it in your pull request.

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
