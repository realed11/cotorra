//! The rules between the cleanup and the paste.
//!
//! Everything here has one right answer, so it is code and not a prompt:
//! the model cleans, and these rules decide the rest. They run on whatever
//! is about to be pasted: the cleanup's text, the raw transcript when the
//! cleanup was skipped or refused, or the other shortcut's post-processing.
//!
//! In order:
//!
//! 1. [`dictated`], before the cleanup: the voice commands are carried out
//!    on the transcript ([`voice_commands`]). A "press enter" comes off its
//!    end and line commands become line breaks, so the model never sees a
//!    command. Shown one, it tends to obey it or to drop it as noise.
//! 2. [`cleaned`], on each reply of the cleanup model that was kept: the
//!    conventions the model does not hold to on its own, the same however
//!    the dictation was cut ([`numbers`], [`fillers`], [`lists`], list
//!    items in [`punctuation`]). A transcript pasted without the cleanup keeps what
//!    was said.
//! 3. [`rewrite`], after the cleanup: leaked tags are stripped and a looping
//!    text gives way to the transcript (both from `cleanup::guard`), the
//!    app's [`tone`] sets the capitals and the final stop,
//!    dictionary [`corrections`] and text shortcuts are applied, and doubled
//!    [`punctuation`] is collapsed.
//! 4. [`Rules::join`]: the text meets what is before the cursor.
//! 5. [`compose`]: the result is a list of [`OutputAction`]s, so "press
//!    Enter" is a step of its own and never text.

pub mod corrections;
pub mod fillers;
pub mod join;
pub mod lists;
pub mod numbers;
pub mod punctuation;
pub mod tone;
pub mod voice_commands;

use crate::cleanup::{apps, guard};
use crate::context::DictationContext;
use crate::settings::{AppSettings, CleanupTone};
use crate::text_shortcuts;
use join::{Casing, CursorBefore};

/// A key a dictation can press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputKey {
    Enter,
}

/// One step of what a dictation does in the focused app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutputAction {
    /// Insert this text at the cursor.
    Paste(String),
    /// Press this key, once what came before it has landed.
    PressKey(OutputKey),
}

/// Languages that capitalise every noun.
const CAPITAL_NOUN_LANGUAGES: &[&str] = &["de", "lb"];

/// What the rules need to know about one dictation.
#[derive(Clone, Debug)]
pub struct Rules<'a> {
    corrections: &'a [corrections::DictionaryCorrection],
    shortcuts: &'a [text_shortcuts::TextShortcut],
    casing: Casing,
    /// The tone of the app the text goes into, when the app is known.
    tone: CleanupTone,
}

impl<'a> Rules<'a> {
    /// `context` is where the text goes, when it was read; `language` the
    /// code the dictation was transcribed in, when known.
    pub fn new(
        settings: &'a AppSettings,
        context: Option<&DictationContext>,
        language: Option<&str>,
    ) -> Self {
        let protected = settings
            .custom_words
            .iter()
            .cloned()
            .chain(
                settings
                    .dictionary_corrections
                    .iter()
                    .map(|correction| correction.right.clone()),
            )
            .chain(
                settings
                    .text_shortcuts
                    .iter()
                    .map(|shortcut| shortcut.replacement.clone()),
            )
            .collect();
        let tone = context.map(|context| {
            settings.cleanup_tones.for_category(apps::category_for(
                &context.bundle_id,
                context.window_title.as_deref(),
            ))
        });
        let primary_language = language.and_then(|code| code.split(['-', '_']).next());
        Self {
            corrections: &settings.dictionary_corrections,
            shortcuts: &settings.text_shortcuts,
            tone: tone.unwrap_or(CleanupTone::None),
            casing: Casing {
                protected,
                lowercase_tone: tone == Some(CleanupTone::VeryCasual),
                capital_nouns: primary_language.is_some_and(|code| {
                    CAPITAL_NOUN_LANGUAGES.contains(&code.to_ascii_lowercase().as_str())
                }),
            },
        }
    }

    /// These rules for an app whose tone is `tone`, for the benchmark, which
    /// names a sample's tone and no app.
    pub fn in_tone(mut self, tone: CleanupTone) -> Self {
        self.tone = tone;
        self.casing.lowercase_tone = tone == CleanupTone::VeryCasual;
        self
    }

    /// `text`, joined to what is before the cursor in `context`.
    pub fn join(&self, text: &str, context: Option<&DictationContext>) -> String {
        join::join(text, cursor_before(context), &self.casing)
    }
}

/// What `context` says about the text before the cursor.
fn cursor_before(context: Option<&DictationContext>) -> CursorBefore<'_> {
    match context {
        Some(context) if !context.secure_field => match &context.text_before_cursor {
            Some(before) => CursorBefore::Text(before),
            None if context.at_field_start => CursorBefore::FieldStart,
            None => CursorBefore::Unknown,
        },
        _ => CursorBefore::Unknown,
    }
}

/// A transcript with its voice commands carried out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dictated {
    /// What is left to clean and to write, with a line break wherever one
    /// was asked for.
    pub text: String,
    /// The dictation ended with "press enter".
    pub press_enter: bool,
}

/// Carries out the voice commands in `transcript`. `press_enter` is the
/// setting: with it off, "press enter" is words like any other.
pub fn dictated(transcript: &str, press_enter: bool, rules: &Rules) -> Dictated {
    let without_enter = press_enter
        .then(|| voice_commands::split_press_enter(transcript))
        .flatten();
    Dictated {
        text: voice_commands::apply_line_breaks(without_enter.unwrap_or(transcript), &rules.casing),
        press_enter: without_enter.is_some(),
    }
}

/// A reply of the cleanup model, once the guard kept it, with the rules the
/// model was asked to follow and does not reliably: clock times and
/// percentages in figures, no filler opening a sentence, a list spoken a
/// sentence per item numbered, list items without a final stop. `language` is the dictation's code, when known.
pub fn cleaned(reply: &str, language: Option<&str>) -> String {
    let text = numbers::in_figures(reply, language);
    let text = fillers::strip_hesitations(&text, language);
    let text = fillers::strip_openers(&text, language);
    let text = lists::sentences_to_lists(&text);
    punctuation::list_items_without_period(&text)
}

/// Whether `word` is a sound of hesitating ("eh", "um") in a dictation in
/// `language`, when that is known: never a word of what was said.
pub fn is_hesitation_sound(word: &str, language: Option<&str>) -> bool {
    fillers::is_sound(word, language)
}

/// The line breaks `text` opens and closes with.
fn edge_breaks(text: &str) -> (&str, &str) {
    let inner = text.trim();
    let start = text.len() - text.trim_start().len();
    if inner.is_empty() {
        // Nothing but a break: it is the opening one.
        return (text.trim_matches([' ', '\t']), "");
    }
    (
        text[..start].trim_matches([' ', '\t']),
        text[start + inner.len()..].trim_matches([' ', '\t']),
    )
}

/// The text to paste for `text`, before it is joined to the field. `spoken`
/// is the dictated text it was made from (see [`dictated`]), which takes its
/// place when it loops.
pub fn rewrite(text: &str, spoken: &str, rules: &Rules) -> String {
    let scrubbed = guard::strip_leaked_tags(spoken, text);
    let text = if guard::is_looping(&scrubbed) && !guard::is_looping(spoken) {
        spoken
    } else {
        scrubbed.as_str()
    };
    let text = tone::in_tone(text, rules.tone, &rules.casing.protected);
    let text = corrections::apply(&text, rules.corrections);
    let text = text_shortcuts::expand(&text, rules.shortcuts);
    let text = punctuation::collapse_doubled(&text);
    // A line break asked for at either end is not something a model keeps,
    // and a stray space there is not something anyone asked for.
    let (opening, closing) = edge_breaks(spoken);
    format!("{opening}{}{closing}", text.trim())
}

/// The steps of a dictation whose text is `text`; `press_enter` when it
/// ended with that command. Nothing to paste and no key is no steps.
pub fn compose(text: String, press_enter: bool) -> Vec<OutputAction> {
    let mut actions = Vec::new();
    if !text.is_empty() {
        actions.push(OutputAction::Paste(text));
    }
    if press_enter {
        actions.push(OutputAction::PressKey(OutputKey::Enter));
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::corrections::DictionaryCorrection;
    use super::*;
    use crate::settings::get_default_settings;
    use crate::text_shortcuts::TextShortcut;

    fn settings() -> AppSettings {
        let mut settings = get_default_settings();
        settings.custom_words = vec!["Plumify".to_string()];
        settings.dictionary_corrections = vec![DictionaryCorrection {
            wrong: "supa base".to_string(),
            right: "Supabase".to_string(),
        }];
        settings.text_shortcuts = vec![TextShortcut {
            trigger: "mi firma".to_string(),
            replacement: "Un saludo, Ana.".to_string(),
        }];
        settings
    }

    fn context(before: Option<&str>) -> DictationContext {
        DictationContext {
            app_name: "Notes".to_string(),
            bundle_id: "com.apple.Notes".to_string(),
            text_before_cursor: before.map(str::to_string),
            at_field_start: before.is_none(),
            ..DictationContext::default()
        }
    }

    #[test]
    fn the_rules_run_in_order_on_one_dictation() {
        let settings = settings();
        let rules = Rules::new(&settings, None, Some("es"));
        let said = dictated(
            "Eh, la migración a supa base ya está, nueva línea, mi firma. Pulsa enter.",
            true,
            &rules,
        );
        assert_eq!(
            said,
            Dictated {
                text: "Eh, la migración a supa base ya está\nMi firma.".to_string(),
                press_enter: true,
            }
        );
        // The cleanup's reply to that, with a tag it leaked.
        let cleaned = "<transcript>La migración a supa base ya está.\nMi firma.";
        assert_eq!(
            rewrite(cleaned, &said.text, &rules),
            "La migración a Supabase ya está.\nUn saludo, Ana."
        );
    }

    #[test]
    fn press_enter_is_a_command_only_when_switched_on() {
        let settings = settings();
        let rules = Rules::new(&settings, None, None);
        let said = "Te veo mañana. Pulsa enter.";
        // Off by default: the words are text.
        assert_eq!(
            dictated(said, false, &rules),
            Dictated {
                text: said.to_string(),
                press_enter: false,
            }
        );
        assert_eq!(
            dictated(said, true, &rules),
            Dictated {
                text: "Te veo mañana.".to_string(),
                press_enter: true,
            }
        );
        assert_eq!(
            dictated("Para enviarlo pulsa enter.", true, &rules),
            Dictated {
                text: "Para enviarlo pulsa enter.".to_string(),
                press_enter: false,
            }
        );
        // Nothing but the command: no text, and the key.
        assert_eq!(
            dictated("Pulsa enter.", true, &rules),
            Dictated {
                text: String::new(),
                press_enter: true,
            }
        );
    }

    #[test]
    fn a_break_at_either_end_survives_the_cleanup() {
        let settings = settings();
        let rules = Rules::new(&settings, None, None);
        let said = dictated(
            "Nueva línea. Eh, hola a todos. Nuevo párrafo.",
            false,
            &rules,
        );
        assert_eq!(said.text, "\nEh, hola a todos.\n\n");
        // A model trims what it is given.
        assert_eq!(
            rewrite("Hola a todos.", &said.text, &rules),
            "\nHola a todos.\n\n"
        );
        assert_eq!(rewrite(&said.text, &said.text, &rules), said.text);
        // A dictation that was only the command.
        let only = dictated("Nueva línea.", false, &rules);
        assert_eq!(rewrite(&only.text, &only.text, &rules), "\n");
        assert_eq!(rewrite(" Hola. ", " Hola. ", &rules), "Hola.");
    }

    #[test]
    fn a_looping_text_gives_way_to_the_transcript() {
        let settings = settings();
        let rules = Rules::new(&settings, None, None);
        let spoken = "Muchas gracias por venir a todos.";
        assert_eq!(
            rewrite(&"Muchas gracias. ".repeat(6), spoken, &rules),
            spoken
        );
        // What the speaker repeated is theirs.
        let chant = "vamos equipo ".repeat(5);
        assert_eq!(rewrite(&chant, &chant, &rules), chant.trim_end());
    }

    #[test]
    fn a_raw_transcript_gets_the_same_rules() {
        // The cleanup was skipped: the text and the transcript are the same.
        let settings = settings();
        let rules = Rules::new(&settings, None, None);
        let raw = dictated("Supa base. Nuevo párrafo. Mi firma.", false, &rules).text;
        assert_eq!(rewrite(&raw, &raw, &rules), "Supabase.\n\nUn saludo, Ana.");
    }

    #[test]
    fn a_dictation_that_is_only_a_shortcut_loses_its_punctuation() {
        let settings = settings();
        let rules = Rules::new(&settings, None, None);
        assert_eq!(rewrite("Mi firma.", "Mi firma.", &rules), "Un saludo, Ana.");
    }

    #[test]
    fn the_text_is_joined_to_the_field() {
        let settings = settings();
        let continued = context(Some("Creo que lo mejor sería"));
        let rules = Rules::new(&settings, Some(&continued), Some("es"));
        assert_eq!(
            rules.join("Esperar a mañana.", Some(&continued)),
            " esperar a mañana."
        );
        // A dictionary term keeps its capital.
        assert_eq!(
            rules.join("Plumify lo sabe.", Some(&continued)),
            " Plumify lo sabe."
        );
        let empty = context(None);
        assert_eq!(rules.join("hola.", Some(&empty)), "Hola.");
        assert_eq!(rules.join("hola.", None), "hola.");
    }

    #[test]
    fn a_secure_field_or_an_unread_one_is_left_alone() {
        let settings = settings();
        let rules = Rules::new(&settings, None, None);
        let secure = DictationContext {
            secure_field: true,
            at_field_start: true,
            ..DictationContext::default()
        };
        assert_eq!(rules.join("hola", Some(&secure)), "hola");
        // The app is known but the field said nothing.
        let unread = DictationContext::default();
        assert_eq!(rules.join("hola", Some(&unread)), "hola");
    }

    #[test]
    fn a_very_casual_app_is_not_capitalised() {
        let mut settings = settings();
        settings.cleanup_tones.personal = CleanupTone::VeryCasual;
        let messages = DictationContext {
            app_name: "Messages".to_string(),
            bundle_id: "com.apple.MobileSMS".to_string(),
            at_field_start: true,
            ..DictationContext::default()
        };
        let rules = Rules::new(&settings, Some(&messages), Some("en"));
        assert_eq!(rules.join("sounds good", Some(&messages)), "sounds good");
        assert_eq!(
            dictated("ok, new line, see you", false, &rules).text,
            "ok\nsee you"
        );
    }

    #[test]
    fn german_keeps_its_capitals() {
        let settings = settings();
        let continued = context(Some("das"));
        let rules = Rules::new(&settings, Some(&continued), Some("de-DE"));
        assert_eq!(
            rules.join("Haus ist groß", Some(&continued)),
            " Haus ist groß"
        );
    }

    #[test]
    fn the_result_is_a_list_of_actions() {
        assert_eq!(
            compose("Hola.".to_string(), false),
            vec![OutputAction::Paste("Hola.".to_string())]
        );
        assert_eq!(
            compose("Hola.".to_string(), true),
            vec![
                OutputAction::Paste("Hola.".to_string()),
                OutputAction::PressKey(OutputKey::Enter)
            ]
        );
        // "Pulsa enter" on its own.
        assert_eq!(
            compose(String::new(), true),
            vec![OutputAction::PressKey(OutputKey::Enter)]
        );
        assert!(compose(String::new(), false).is_empty());
    }
}
