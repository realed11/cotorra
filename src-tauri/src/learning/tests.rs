use super::*;
use crate::output_rules::{rewrite, Rules};
use crate::settings::{CleanupTone, ExcludedApp};

#[test]
fn the_last_keystrokes_before_recording_count_even_if_the_previous_read_was_partial() {
    let pasted = "Mira post hoc.";
    let value = format!("{pasted} ");
    let anchor = Anchor::locate(&value, value.len(), pasted).unwrap();
    let mut reads = [("Mira PostH.", false), ("Mira PostHog.", true)].into_iter();
    let (edited, end) = watch(
        &anchor,
        pasted,
        |_| {
            let (value, recording) = reads.next().expect("must stop at the new recording");
            Ok((value.to_string(), recording))
        },
        |_| {},
    );
    assert_eq!(end, End::Recording);
    let terms = rules::learnable_terms(pasted, &edited, false, &[], &|_| true);
    assert_eq!(terms, ["PostHog"]);
}

#[test]
fn enter_or_a_chat_clearing_the_field_keeps_the_correction_not_the_next_message() {
    let pasted = "Habla con marta.";
    let anchor = Anchor::locate(pasted, pasted.len(), pasted).unwrap();
    for (next, expected) in [
        ("Habla con Marta.\nHola Paco", End::Enter),
        ("", End::ContentChanged),
    ] {
        let mut reads = ["Habla con Marta.", next].into_iter();
        let (edited, end) = watch(
            &anchor,
            pasted,
            |_| Ok((reads.next().expect("must stop on send").to_string(), false)),
            |_| {},
        );
        assert_eq!(end, expected);
        assert_eq!(edited, "Habla con Marta.");
    }
}

#[test]
fn a_privacy_change_discards_even_an_edit_already_seen() {
    let pasted = "Llama a marta";
    let anchor = Anchor::locate(pasted, pasted.len(), pasted).unwrap();
    let mut reads = [
        Ok(("Llama a Marta".to_string(), false)),
        Err(End::Cancelled),
    ]
    .into_iter();
    let (edited, end) = watch(
        &anchor,
        pasted,
        |_| reads.next().expect("cancelled"),
        |_| {},
    );
    assert_eq!(end, End::Cancelled);
    assert_eq!(edited, pasted);
}

#[test]
fn learning_respects_both_settings_and_exclusions() {
    let mut settings = AppSettings::default();
    for id in [
        "com.apple.Passwords",
        "com.apple.Terminal",
        "com.microsoft.VSCode",
    ] {
        assert!(!can_learn(&settings, id));
    }
    let notes = "com.apple.Notes";
    assert!(can_learn(&settings, notes));
    settings.learn_from_corrections = false;
    assert!(!can_learn(&settings, notes));
    settings.learn_from_corrections = true;
    settings.cleanup_use_context = false;
    assert!(!can_learn(&settings, notes));
    settings.cleanup_use_context = true;
    settings.context_excluded_apps.push(ExcludedApp {
        bundle_id: notes.into(),
        name: "Notes".into(),
    });
    assert!(!can_learn(&settings, notes));
}

#[test]
fn learned_spelling_survives_the_next_dictation_until_undo() {
    let mut settings = AppSettings::default();
    let terms = rules::learnable_terms("Mira post hoc.", "Mira PostHog.", false, &[], &|_| true);
    let added = add_terms(&mut settings, terms);
    assert_eq!(added, ["PostHog"]);
    let next = |settings: &AppSettings| {
        let rules = Rules::new(settings, None, Some("es")).in_tone(CleanupTone::VeryCasual);
        let text = "Abre posthog.";
        let transcript = crate::audio_toolkit::apply_custom_words_near_misses(
            text,
            &settings.custom_words,
            settings.word_correction_threshold,
        );
        rewrite(&transcript, &transcript, &rules)
    };
    assert_eq!(next(&settings), "abre PostHog");
    undo_terms(&mut settings, &added);
    assert_eq!(next(&settings), "abre posthog");
    assert!(settings.custom_words.is_empty());
    assert!(settings.learned_words.is_empty());
}

#[test]
fn undo_does_not_remove_a_manually_readded_term() {
    let mut settings = AppSettings::default();
    let added = add_terms(&mut settings, vec!["iPhone".into()]);
    settings.learned_words.clear();
    undo_terms(&mut settings, &added);
    assert_eq!(settings.custom_words, ["iPhone"]);
}

/// Exercise the Accessibility reads against a real NSTextView and
/// NSSecureTextField without ever asking for the user's active window.
/// Run with `heavy cargo test --lib synthetic_appkit_field -- --ignored`.
#[test]
#[ignore = "requires a macOS GUI session, swiftc and Accessibility permission"]
fn follows_only_the_synthetic_appkit_field() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};

    let dir = tempfile::tempdir().expect("temporary app directory");
    let binary = dir.path().join("field");
    assert!(Command::new("swiftc")
        .args(["tests/fixtures/learning-field.swift", "-o"])
        .arg(&binary)
        .status()
        .expect("swiftc")
        .success());
    let mut helper = Command::new(&binary)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("open the test field");
    let pid = helper.id() as i32;
    let mut input = helper.stdin.take().expect("fixture input");
    let mut lines = BufReader::new(helper.stdout.take().expect("fixture output")).lines();
    let mut step = |cmd: &str| {
        if cmd != "ready" {
            writeln!(input, "{cmd}").expect("command");
        }
        assert_eq!(lines.next().expect("fixture alive").expect("reply"), cmd);
    };
    step("ready");
    std::thread::sleep(START_DELAY);
    let original = "😀 Mira post hoc.";
    let field = tracker::focused(pid).expect("focused text view");
    let anchor = field
        .locate(original)
        .expect("read text")
        .expect("find paste");
    step("edit");
    let (observed, end) = watch(
        &anchor,
        original,
        |_| {
            let current = field.refocused(pid).expect("same text view");
            Ok((current.value().expect("read edit"), true))
        },
        |_| {},
    );
    assert_eq!(end, End::Recording);
    assert_eq!(observed, "😀 Mira PostHog.");
    assert_eq!(
        rules::learnable_terms(original, &observed, false, &[], &|_| true),
        ["PostHog"]
    );

    for pause in [700, 1000, 1500].map(Duration::from_millis) {
        step("prefix");
        let started = Instant::now();
        let mut complete = false;
        // The watch goes on after a term settles: stop it there.
        let settled: std::cell::RefCell<Option<String>> = Default::default();
        let (_, end) = watch(
            &anchor,
            original,
            |delay| {
                if settled.borrow().is_some() {
                    return Err(End::AccessFailure);
                }
                std::thread::sleep(delay);
                if !complete && started.elapsed() >= pause {
                    step("edit");
                    complete = true;
                }
                let current = field.refocused(pid).expect("same text view");
                Ok((current.value().expect("read edit"), false))
            },
            |edited| {
                settled
                    .borrow_mut()
                    .get_or_insert_with(|| edited.to_string());
            },
        );
        assert_eq!(end, End::AccessFailure);
        let observed = settled.into_inner().expect("the full term settles");
        assert_eq!(observed, "😀 Mira PostHog.", "paused for {pause:?}");
        let mut settings = AppSettings::default();
        let terms = rules::learnable_terms(original, &observed, false, &[], &|_| true);
        let added = add_terms(&mut settings, terms);
        assert_eq!(added, ["PostHog"]);
        assert_eq!(settings.learned_words, ["PostHog"]);
        undo_terms(&mut settings, &added);
        assert!(settings.learned_words.is_empty() && settings.custom_words.is_empty());
    }

    step("secret");
    assert!(matches!(
        field.refocused(pid),
        Err(tracker::Skip::ElementChanged)
    ));
    let secret = tracker::focused(pid).expect("focused secure field");
    assert_eq!(secret.value(), Err(tracker::Skip::SecureField));
    drop(input);
    assert!(helper.wait().expect("fixture exits on EOF").success());
}

/// Runs a watch over timed readings of the field (`ms` since the paste,
/// text, whether a recording started), and returns what was reported as
/// settled, with the time of each report, and how the watch ended. After the
/// last reading the field can no longer be read.
fn watched(pasted: &str, readings: &[(u64, &str, bool)]) -> (Vec<(u64, String)>, String, End) {
    let anchor = Anchor::locate(pasted, pasted.len(), pasted).unwrap();
    let start = Instant::now();
    let clock = std::cell::Cell::new(start);
    let mut readings = readings.iter();
    let mut settled = Vec::new();
    let (edited, end) = watch_with_clock(
        &anchor,
        pasted,
        |_| {
            let (ms, text, recording) = readings.next().ok_or(End::AccessFailure)?;
            clock.set(start + Duration::from_millis(*ms));
            Ok((text.to_string(), *recording))
        },
        |edited| {
            let at = clock.get().duration_since(start).as_millis() as u64;
            settled.push((at, edited.to_string()));
        },
        || clock.get(),
    );
    (settled, edited, end)
}

#[test]
fn a_prefix_is_not_a_complete_replacement_after_a_second() {
    for pause in [700, 1000, 1500] {
        let (settled, edited, _) = watched(
            "Mira post hoc aquí.",
            &[
                (0, "Mira Post aquí.", false),
                (pause - 1, "Mira Post aquí.", false),
                (pause, "Mira PostHog aquí.", false),
                (pause + 900, "Mira PostHog aquí.", false),
            ],
        );
        assert_eq!(
            settled,
            [(pause + 900, "Mira PostHog aquí.".to_string())],
            "pause of {pause} ms"
        );
        assert_eq!(edited, "Mira PostHog aquí.");
    }
}

#[test]
fn a_deliberately_shorter_name_can_still_settle_or_be_sent() {
    let pasted = "Llama a Alexandra.";
    let short = "Llama a Alex.";
    let (settled, edited, end) = watched(pasted, &[(0, short, false), (1500, short, true)]);
    assert!(settled.is_empty());
    assert_eq!((edited.as_str(), end), (short, End::Recording));

    let (settled, edited, _) = watched(
        pasted,
        &[
            (0, short, false),
            (1500, short, false),
            (3999, short, false),
            (4000, short, false),
        ],
    );
    assert_eq!(settled, [(4000, short.to_string())]);
    assert_eq!(edited, short);
}

#[test]
fn only_a_stable_replacement_settles_quickly_even_when_typing_continues() {
    let pasted = "Mira post hoc aquí.";
    let (settled, edited, _) = watched(
        pasted,
        &[
            (0, "Mira aquí.", false),
            (1150, "Mira aquí.", false), // still replacing a deletion
            (1200, "Mira PostH aquí.", false),
            (1950, "Mira PostHog aquí.", false),
            (2450, "Mira PostHog aquí. Y", false),
            (2890, "Mira PostHog aquí. Y ahora", false),
        ],
    );
    assert_eq!(settled, [(2890, "Mira PostHog aquí. Y ahora".to_string())]);
    assert_eq!(
        rules::learnable_terms(pasted, &edited, false, &[], &|_| true),
        ["PostHog"]
    );
}

#[test]
fn a_second_correction_of_the_same_paste_is_reported_too() {
    let pasted = "Habla con marta y con posthog mañana.";
    let (settled, edited, end) = watched(
        pasted,
        &[
            (2_000, "Habla con Marta y con posthog mañana.", false),
            (3_000, "Habla con Marta y con posthog mañana.", false),
            // Nine seconds reading before the second fix.
            (12_000, "Habla con Marta y con PostHog mañana.", false),
            (13_000, "Habla con Marta y con PostHog mañana.", false),
            (14_000, "Habla con Marta y con PostHog mañana.\n", false),
        ],
    );
    assert_eq!(
        settled,
        [
            (3_000, "Habla con Marta y con posthog mañana.".to_string()),
            (13_000, "Habla con Marta y con PostHog mañana.".to_string()),
        ]
    );
    assert_eq!(end, End::Enter);
    assert_eq!(edited, "Habla con Marta y con PostHog mañana.");
}

#[test]
fn a_paste_left_alone_is_followed_for_a_minute_and_read_less_often() {
    let pasted = "Llama a Marta mañana.";
    let anchor = Anchor::locate(pasted, pasted.len(), pasted).unwrap();
    let start = Instant::now();
    let clock = std::cell::Cell::new(start);
    let mut delays = Vec::new();
    let (edited, end) = watch_with_clock(
        &anchor,
        pasted,
        |delay| {
            delays.push(delay);
            clock.set(clock.get() + delay);
            Ok((pasted.to_string(), false))
        },
        |_| panic!("nothing was corrected"),
        || clock.get(),
    );
    assert_eq!((edited.as_str(), end), (pasted, End::Timeout));
    assert_eq!(clock.get().duration_since(start), IDLE_TIMEOUT);
    assert_eq!(delays.first(), Some(&POLL));
    assert_eq!(delays.last(), Some(&UNHURRIED_POLL));
}
