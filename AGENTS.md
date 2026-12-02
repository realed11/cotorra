# AGENTS.md

Cotorra is an open-source, fully local voice dictation app for macOS on Apple Silicon. It is a hard fork of [Handy](https://github.com/cjpais/Handy) (Tauri 2, Rust backend, React/TypeScript frontend) that reproduces the Willow Voice experience with its own identity.

## Product decisions

These are settled; build on them.

- **macOS Apple Silicon only.** The code for Windows, Linux and Intel is gone: write no `cfg` branch, dependency, setting or OS check for another platform.
- **Local by default, no account, no telemetry.** Cloud providers and Ollama stay as an advanced bring-your-own-key option. Apple's system model is not used.
- **Pipeline:** audio → VAD → speech model (Parakeet by default) → voice commands → LLM cleanup with app context → deterministic rules → paste.
  - The LLM only cleans: fillers, punctuation, self-corrections, lists, tone per style.
  - Code handles text shortcuts, dictionary corrections, voice commands, and spacing/capitalisation around the cursor. On each reply the model gives, it also holds the conventions the model does not keep on its own, the same however the dictation was cut (`output_rules::cleaned`): clock times and percentages in figures ("a las 10:30", "3 p.m.", "10 %"; counts stay as said), no filler opening a sentence ("Bueno, a ver,", "Pues", "So, um,") or between commas as a hesitation, a list spoken a sentence per item ("Primero, … Segundo, …") numbered, and list items without a final stop. A preposition the model dropped between two words it kept is put back (`guard::restore_dropped_prepositions`).
  - Voice commands are carried out before the cleanup and each line is cleaned on its own: shown a command, the model obeys or drops it, and shown two lines, it joins them. Lines are also cut at sentence ends (never before a correction or a list item), and the pieces are cleaned at once on the server's four slots: generation (about 50 tokens/s per request) is where a long dictation's time goes. A reply is mostly its transcript again, so the server drafts it from the prompt and the model checks each draft in one pass (`SPECULATION` in `cleanup/server.rs`): the same tokens, three to four times sooner on a sentence. While the user speaks, a piece ends at the first sentence end after 25 words; whatever was not cleaned by the release is cut as before, only a line of over 60 words, into pieces of similar length. Each piece is told only the dictionary terms it may hold.
  - **Work is done while the user speaks**, so the wait after the key comes up does not grow with the dictation. The recording is transcribed in chunks cut at its pauses (`PauseCutter` in `audio_toolkit/chunking.rs`: when the voice detection stops sending audio, or at a breath once a chunk is 8 s long; Parakeet only, and only with long-form chunking on), and each time, the transcript so far goes through the voice commands and the split, and its pieces are sent to the cleanup (`cleanup/ahead.rs`). On release the dictation runs as a single pass would, from the whole transcript, with one difference: a piece that grew after part of it was cleaned ahead is cut where that part ends, if it ends a sentence (the speaker paused there). A piece whose prompt is identical to one cleaned ahead takes that reply; anything else is asked then. Only the last chunk and the last piece are left after the release, and a request for a piece that no longer exists is stopped then, so it does not share the server with the ones awaited. A live decode that fails falls back to one run over the whole recording; a cancel drops everything worked ahead.
  - **Both models stay on the GPU between dictations.** ggml-metal keeps a model's buffers wired for three minutes after their last use (residency sets; `HANDY_METAL_RESIDENCY=0` turns them off, as Handy had them). Without that the speech worker and `llama-server` evict each other and every dictation pays 0.2 to 0.9 s to bring them back. As a recording starts, each is warmed for the case where those minutes have passed: half a second of silence through the speech model, one token through the cleanup server. An unused model stays loaded for an hour by default (`model_unload_timeout`; the cleanup server follows the same setting, never under five minutes), so a short dictation after a break does not wait for a load; while the kernel reports memory pressure (`memory::is_tight`) both go after five minutes.
  - What a dictation does is a list of actions (paste text, press a key), not a string.
  - **Nothing waits between the text being ready and Cmd+V** beyond 10 ms after the clipboard write (`default_paste_delay_ms`): the history is written on its own thread, and the indicator goes when the keys are sent (`on_sent` in `run_output_actions`), not once the clipboard is back, unless there is a notice to show. Cmd is held 100 ms off the main thread and the clipboard restored after it; keep that tail off whatever the speaker waits for. The log line "Paste keys sent … after the release" is the wait a dictation really had.
  - If the LLM is late or drifts from what was said (most of its words never said, or a run of four words in a row that follow nothing said, two of them new: a made-up clause), paste the text without it (a piece that is late or refused stays as said; the others keep their cleanup). Late means past 2 s plus 2 ms per character, at most 12 s, counted once the model is loaded; a model still loading after an idle unload is waited for up to 8 s more. Dictations of up to 3 words, or over 6,000 characters, skip it.
- **Context** comes from the Accessibility API and the clipboard: frontmost app, window title, text around the cursor, selection, clipboard. No screenshots. An Electron app or a Chromium browser names no focused element until an assistive app asks, so the first read of one turns its accessibility on (`context::wake`: `AXManualAccessibility`, or `AXEnhancedUserInterface` for the browsers in `CHROMIUM_BROWSERS`) and waits up to 5 s for the field; it takes 2 to 4 s once per launch of that app, and nothing afterwards. Code editors are never woken: VS Code and its forks take the switch for a screen reader. Of the title, the text, the selection and the clipboard only the names in them are kept (`context::names_in`: proper nouns, words with inner capitals, code identifiers); each piece's vocabulary gets the ones it may have said and spelled otherwise (`cleanup::names_for`, after the user's dictionary, same cap). Every read is gated by the "use the app's context" setting; a password field gives nothing (nor the clipboard), and an app the user excluded (`context_excluded_apps`) or a password manager is not read at all, the auto-dictionary included. What is read goes into the prompt and nowhere else: logs count it, never show it, and nothing is written to disk. A copy marked concealed or transient on the pasteboard is skipped.
- **Indicator:** a small black pill that rises from the screen edge while dictating, and a card that grows from the same edge for notices. Nothing is shown while idle. There is no notch mode: it was tried twice and dropped. The pill shows the icon of the app being dictated into, a waveform that becomes a spinner, and a lock in a hands-free session. It can be dragged and snaps to one of six anchors (top or bottom, by left, centre or right). Its sizes, timings and behaviour copy Willow's bar as measured in `.research/willow-bar`; keep them in step with that reference rather than restyling. `COTORRA_DEBUG_NOTICE=1` on a debug build raises a sample notice after launch.
- **Identity:** own name, copy and visuals. Reproduce Willow's behaviour, never its assets or text. Icons come from Hugeicons (`@hugeicons/core-free-icons`, drawn through `src/components/ui/Icon.tsx`); never lucide or Phosphor. Neither package is installed any more; do not add them back.
- **Out of scope:** Scribe-style command mode, accounts, teams, billing, sync.

## Research notes

`.research/` is git-ignored and exists only on the maintainer's machine. Read the matching file before designing a feature that mirrors Willow, choosing a model, or changing the cleanup prompt:

- `willow-feature-inventory.md`, `willow-mac-release-notes.txt`: what Willow Voice does, down to sizes and copy. Reference for behaviour only.
- `stack-research.md`: Handy's internals, alternative apps, speech models, notch and Accessibility techniques, distribution.
- `llm-cleanup-research.md`: how other apps prompt and guard the cleanup model, and why the LLM must run as a separate `llama-server` process (two copies of ggml cannot share a binary with `transcribe-cpp`).

`bench/cleanup/` measures cleanup models and holds the prompt under test. `bench.py` asks the bare model; the real path, rules included, is a debug build's `cotorra --clean-text bench/cleanup/samples.json` (also `long-samples.json`), which prints a score; `--pieces` cuts each text as it is cut while it is spoken, `--cleanup-model spokenly-cleanup-1` runs the light model, `--json` gives one line per sample. A sample may hold `must_contain` (alternatives as `diez|10`), `must_not_contain`, `lines` and `list_item_period`. Add a case there for every failure fixed. `long-samples.json` also feeds the ignored test `cleanup::tests::real_model_cleans_long_dictations`, which checks they are cleaned within their deadline. `src-tauri/src/cleanup/prompt.rs` is that prompt in Rust: change the two together and run the benchmark again.

## Fork relationship

There are no merges from Handy. The interface never names Handy or links to its sites, except the credit in About; internal identifiers, crate names and the `HANDY_*` environment variables keep the name. `transcribe-cpp`, `handy-keys` and `handy-recorder` stay as external crates, so their fixes arrive by bumping versions. The `upstream` remote exists to cherry-pick macOS fixes by hand. Handy's platform switches were collapsed to their macOS arm and its Windows/Linux-only files deleted, so a fix there rarely applies as is: expect conflicts in `lib.rs`, `overlay.rs`, `clipboard.rs`, `settings.rs`, `tray.rs`, `paste_tx/`, `engine_supervisor/`, `managers/audio.rs`, `build.rs`, `Cargo.toml` and the keyboard helpers in `src/lib/utils/keyboard.ts`, and port the macOS part by hand.

## Development

Scripts live in `package.json`; `bun run tauri dev` runs the app.

- **Permissions follow the code signature.** Accessibility and Microphone grants are tied to the bundle's signing identity. An ad-hoc signed rebuild gets a new identity and the old grant silently stops working: run `tccutil reset Accessibility dev.cotorra.app` and grant again, or sign local bundles with a stable development certificate.
- App data lives in `~/Library/Application Support/dev.cotorra.app/`.
- **What's New** shows the notes in `src/content/release-notes/` after an update. Handy's were removed; there are none yet.
- **The updater is inert** until release signing exists: `createUpdaterArtifacts` is off and the public key in `tauri.conf.json` is still Handy's. Replace the key before the first release.
- `src/bindings.ts` is generated by `tauri-specta`; regenerate it by running the app in debug. `src-tauri/target/debug/cotorra --list-models` does it without opening a window.
- **The cleanup model runs in a `llama-server` sidecar** that is built, not committed. Run `scripts/build-llama-server.sh` once, and again after changing the llama.cpp tag it pins; `build.rs` stops the build while `src-tauri/binaries/` lacks it. Tauri bundles it as an `externalBin`, and an unbundled debug run uses the copy in `src-tauri/binaries/`.

## Architecture

Backend, `src-tauri/src/`:

- `lib.rs`: Tauri setup and manager initialisation.
- `managers/`: audio recording, model download, transcription, history.
- `transcription_coordinator.rs`, `actions.rs`: the dictation session from shortcut to paste.
- `cleanup/`: the local cleanup pass of the main shortcut. `models.rs` is the registry and download, `server.rs` the `llama-server` sidecar (started when a recording starts, stopped when idle, killed with the app), `prompt.rs` the prompt, `split.rs` where a dictation is cut into pieces, `ahead.rs` the pieces cleaned while the user speaks, `guard.rs` what skips the model and which replies are refused, `apps.rs` the app categories. A debug build runs a transcript through this path from the command line with `cotorra --clean-text FILE` (`--speak-ms`, `--repeat`).
- `dictate_cli.rs`: `cotorra --dictate-file WAV` (debug builds) feeds a speech file through the recording's voice detection at real-time pace, then runs the dictation as on release, and prints each stage's time after the release (`--repeat`, `--tail-ms`, `--single-pass`, `--json`). Make the file with `say -v Mónica -o x.aiff "…"` and `afconvert -f WAVE -d LEI16@16000 -c 1 x.aiff x.wav`; set `COTORRA_DATA_DIR` to a folder of its own (a debug build then keeps all its data there) with a `settings_store.json` and a `cleanup-models` folder. `tests/dictate_file.rs` is the ignored test built on it.
- `output_rules/`: the rules with one right answer, in code around the cleanup. `voice_commands.rs` runs before it; `numbers.rs`, `fillers.rs`, `lists.rs` and the list items of `punctuation.rs` on each reply it keeps; `corrections.rs`, `punctuation.rs` and `join.rs` (space and capital against the text before the cursor) after it. Each file documents the exact rule it applies. Prefer a rule here to a prompt change for anything with an exact answer: the model is slow to steer and easy to regress.
- `context.rs`: where the text goes, read through Accessibility (and the clipboard) when a recording starts, for the cleanup and for the join: the names around the cursor, the excluded apps (`is_excluded`), the running apps the settings offer to exclude; also whether the focused element can take a paste at all (`paste_target`). The paste is held back, and the text left on the clipboard, only on certain evidence: the focused element itself has a role that holds no text (`NON_TEXT_ROLES`: a file list, a button) outside web content, or the app has no window. Everything else pastes, because Chromium and Electron apps name no focused element at all while their accessibility is off, and a held-back dictation is the worse mistake. Check a change against real apps with the ignored tests `paste_target_of_running_apps` and `context_of_running_apps`.
- `learning/`: the auto-dictionary. After a paste it follows the field in a sequential Accessibility loop and adds a name or term the user corrects to `custom_words` (also listed in `learned_words`). `rules.rs` documents what counts.
- `recovery.rs`: a cancelled recording with speech is kept as a history entry marked cancelled, and can be transcribed and pasted after all.
- `llm_client.rs`: post-processing providers, used by the second shortcut.
- `shortcut/`: global hotkeys (`handy-keys` on macOS).
- `overlay.rs`: the indicator panel and its placement.
- `clipboard.rs`, `paste_tx/`, `input.rs`: text insertion.
- `mic_monitor.rs`: the main window's live microphone level outside a dictation, for the first run's meter. It opens a recorder of its own and sends `mic-level` to the main window only.
- `engine_supervisor/`: the speech engine runs in a separate worker process.
- `commands/`: Tauri command handlers. `settings.rs`: persisted settings.
- `notices.rs`: background error reporting (see below).

Frontend, `src/`: `App.tsx`, `components/`, `stores/` (Zustand), `overlay/` (indicator window entry point), `i18n/`.

- `components/shell/`: the main window. A tinted sidebar, one rounded panel for the page, and settings as a modal over it. The layout follows Willow's main window (`.research/willow-window`).
- `components/home/`, `components/dictations/`, `components/dictionary/`, `components/style/`, `components/shortcuts/`: the pages. The sidebar groups them: Summary and Dictations; "Your voice" (Tone, Vocabulary, Text shortcuts); "This Mac" (Models, Microphone and key, which open the matching settings section rather than duplicating it). Home is the summary: how to dictate, three figures from the `dictation_days` table (words, time saved, speed) and the latest dictations; Dictations is the whole history by day with search, and where an audio or video file is transcribed (its button beside the search, or a file dropped on the window: `dictations/transcribeFiles.ts`). Both list dictations through `dictations/useDictations.ts` and `DictationRow.tsx`. A page starts with `shell/Page.tsx`'s `PageHeader`.
- `components/onboarding/`: the first run, at most five screens (Welcome and languages, Permissions, Models, Your key and microphone, Try it), one thing each, on a plain page. `OnboardingShell.tsx` is the frame: the progress and the way back at the top, the screen's one button at the bottom, and only the screen between them moves from step to step. `OnboardingFlow.tsx` orders the steps and `onboardingStore.ts` keeps them across a relaunch. A returning user whose permission was revoked sees that screen alone (`StandaloneScreens.tsx`).
- `components/settings/`: the settings sections, drawn in the modal like the pages: `ui/SettingsGroup.tsx` is a grey label over rows between hairlines, `ui/SettingContainer.tsx` one row (title, one line of grey description, control on the right). No card around a group or a row; a group whose label would repeat the section's title has none. `settings/sections.ts` lists them (`SECTIONS_CONFIG`). Each thing is set in one place: the dictations and the vocabulary live on their pages, and settings hold only how they behave (History keeps how much is kept and the recordings folder). The Models section shows the shared model table with `plain` (no frame).

**Design system: Menta** (chosen 2026-11-30). A white page on a pale mint-grey frame, the active section in a mint tint and pill buttons in green. **Content sits straight on the page: no cards.** The owner finds a page of floating cards generic ("AI slop") and wants Willow's restraint: few figures, plain text, hairlines between rows, air between sections, and nothing shown that the user does not need. Where an item needs an edge (a term, a tone to pick) give it a one-pixel outline, not a shadow. Its tokens are the last block of `src/styles/theme.css`, with a dark version, and are exposed to Tailwind in `src/App.css`: `bg-sidebar`, `bg-card`, `bg-field`, `bg-mint`/`text-mint-ink`, `bg-primary`/`text-primary-ink`, `bg-c1-bg`/`text-c1` … `c4`, and the shadows `shadow-soft` (small raised controls only, never page sections), `shadow-frame` (the page), `shadow-press` (primary button) and `shadow-float` (dialogs and menus). Build new UI from these, not from raw colours.

An uncaught frontend error is written to the app log as `[frontend] ...` (see `index.html`). A window that is fully covered by another is not painted by WebKit, so bring it to the front before judging a blank capture.

Frontend calls the backend through Tauri commands; the backend answers with events. Settings flow Zustand → command → Rust state → `tauri-plugin-store`.

## Error notices

`notices::raise` is the one way to report a failure that happens while the user isn't looking at the settings window. A new error takes a few lines and needs no new UI.

1. Add a `NoticeCode` in `src-tauri/src/notices.rs`, with its level in `NoticeCode::level` and its title in `NoticeCode::tray_title`. **Error** means nothing came out, or the app can't do its job. **Warning** means the user got a result, but not the one they set up.
2. Add the title as `errors.<name>Title` in `src/i18n/locales/en/translation.json`, then to the other locales (`bun run check:translations` fails otherwise). The `Title` suffix is what makes `build.rs` give the tray `strings.<name>_title`.
3. Map the code in `NOTICE_DISPLAY` in `src/lib/notices.ts`. TypeScript won't compile until you do.
4. Call `notices::raise` where the failure happens.

Rules:

- Rust sends codes, never display strings. Use `with_detail` for what only Rust knows, such as a model name or a raw error.
- There is one notice per `NoticeSource`; a newer one replaces it. When a source next succeeds, call `notices::clear` before raising anything about that session.
- A message from the frontend goes through `notify` in `stores/noticeStore.ts`, the app's only toast.
- A dictation notice replaces the indicator, so call `raise` instead of hiding it. If a newer session owns the indicator by then, call `raise_without_overlay`.

**Informational notices** (level `Info`: a word learned, a dictation cancelled, the microphone changed) go through `notices::inform`. They show on the indicator's card only, are never stored, and never reach the tray or the main window. While a dictation owns the indicator, one waits for it to end. One may carry a `NoticeAction`, which the card offers as an Undo button and `run_notice_action` carries out. The card dismisses itself when the countdown ring around its close button runs out (4 s, 6 s with a button), and the pointer over it holds it.

## Conventions

- All user-facing strings go through i18next (`src/i18n/locales/en/translation.json` is the source); ESLint rejects hardcoded JSX strings. English and Spanish are the supported interface languages.
- Rust: `cargo fmt` and `cargo clippy` before committing; handle errors explicitly instead of `unwrap`.
- TypeScript: strict, functional components, Tailwind, `@/` → `./src/`.
- Conventional commit prefixes (`feat:`, `fix:`, `docs:`, `refactor:`, `chore:`); the message says why.
