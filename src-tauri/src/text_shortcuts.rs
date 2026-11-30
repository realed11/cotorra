//! Text shortcuts: a phrase the user says that stands for a longer text,
//! such as "my email" for their address.
//!
//! They are expanded in code after the cleanup, never by the model: a
//! shortcut has one right answer.

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct TextShortcut {
    /// What the user says.
    pub trigger: String,
    /// What gets written.
    pub replacement: String,
}

/// Trims every shortcut, drops the ones with nothing to say or to write, and
/// keeps the first of any two with the same trigger.
pub fn sanitize(shortcuts: Vec<TextShortcut>) -> Vec<TextShortcut> {
    let mut seen = Vec::new();
    shortcuts
        .into_iter()
        .filter_map(|shortcut| {
            let trigger = shortcut
                .trigger
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let replacement = shortcut.replacement.trim().to_string();
            let key = trigger.to_lowercase();
            if words(&key).is_empty() || replacement.is_empty() || seen.contains(&key) {
                return None;
            }
            seen.push(key);
            Some(TextShortcut {
                trigger,
                replacement,
            })
        })
        .collect()
}

/// A run of letters and digits, with where it sits in the text.
pub(crate) struct Word {
    pub start: usize,
    pub end: usize,
    pub lower: String,
}

pub(crate) fn words(text: &str) -> Vec<Word> {
    let mut found = Vec::new();
    let mut start = None;
    for (index, ch) in text.char_indices() {
        if ch.is_alphanumeric() {
            start.get_or_insert(index);
        } else if let Some(from) = start.take() {
            found.push(Word {
                start: from,
                end: index,
                lower: text[from..index].to_lowercase(),
            });
        }
    }
    if let Some(from) = start {
        found.push(Word {
            start: from,
            end: text.len(),
            lower: text[from..].to_lowercase(),
        });
    }
    found
}

/// Replaces every spoken trigger in `text` with its replacement.
///
/// A trigger matches whole words only, whatever their case, and its words may
/// be separated by spaces alone. A dictation that is nothing but one trigger
/// becomes the replacement exactly, without the full stop the speech model or
/// the cleanup added.
pub fn expand(text: &str, shortcuts: &[TextShortcut]) -> String {
    // Longest trigger first, so "my work email" wins over "my email".
    let mut ordered: Vec<(&TextShortcut, Vec<String>)> = shortcuts
        .iter()
        .map(|shortcut| {
            let trigger = words(&shortcut.trigger)
                .into_iter()
                .map(|word| word.lower)
                .collect::<Vec<_>>();
            (shortcut, trigger)
        })
        .filter(|(_, trigger)| !trigger.is_empty())
        .collect();
    ordered.sort_by_key(|(_, trigger)| std::cmp::Reverse(trigger.len()));

    let mut result = text.to_string();
    for (shortcut, trigger) in ordered {
        result = expand_one(&result, &trigger, &shortcut.replacement);
    }
    result
}

fn expand_one(text: &str, trigger: &[String], replacement: &str) -> String {
    let text_words = words(text);
    let mut out = String::with_capacity(text.len());
    let mut copied_to = 0;
    let mut index = 0;
    let mut matches = 0;
    while index + trigger.len() <= text_words.len() {
        let window = &text_words[index..index + trigger.len()];
        let same_words = window
            .iter()
            .zip(trigger)
            .all(|(word, want)| &word.lower == want);
        // Only spaces may sit between the words of a trigger: "my, email" is
        // two things being said, not the shortcut.
        let only_spaces = window.windows(2).all(|pair| {
            text[pair[0].end..pair[1].start]
                .chars()
                .all(char::is_whitespace)
        });
        if same_words && only_spaces {
            let (start, end) = (window[0].start, window[trigger.len() - 1].end);
            out.push_str(&text[copied_to..start]);
            out.push_str(replacement);
            copied_to = end;
            index += trigger.len();
            matches += 1;
        } else {
            index += 1;
        }
    }
    if matches == 0 {
        return text.to_string();
    }
    out.push_str(&text[copied_to..]);

    // The whole dictation was the trigger: write the replacement and nothing
    // else.
    let only_the_trigger = matches == 1
        && text_words.len() == trigger.len()
        && text.chars().all(|ch| {
            ch.is_alphanumeric()
                || ch.is_whitespace()
                || ch.is_ascii_punctuation()
                || "¿¡…".contains(ch)
        });
    if only_the_trigger {
        return replacement.to_string();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shortcut(trigger: &str, replacement: &str) -> TextShortcut {
        TextShortcut {
            trigger: trigger.to_string(),
            replacement: replacement.to_string(),
        }
    }

    #[test]
    fn a_trigger_is_replaced_inside_a_sentence() {
        let shortcuts = [shortcut("mi correo", "ana@example.com")];
        assert_eq!(
            expand("Escríbeme a mi correo cuando puedas.", &shortcuts),
            "Escríbeme a ana@example.com cuando puedas."
        );
    }

    #[test]
    fn matching_ignores_case_and_extra_spaces() {
        let shortcuts = [shortcut("my address", "1 Main Street")];
        assert_eq!(
            expand("Send it to My  Address please", &shortcuts),
            "Send it to 1 Main Street please"
        );
    }

    #[test]
    fn a_dictation_that_is_only_the_trigger_drops_its_punctuation() {
        let shortcuts = [shortcut("mi correo", "ana@example.com")];
        assert_eq!(expand("Mi correo.", &shortcuts), "ana@example.com");
        assert_eq!(expand("¿Mi correo?", &shortcuts), "ana@example.com");
    }

    #[test]
    fn only_whole_words_match() {
        let shortcuts = [shortcut("cas", "X"), shortcut("año", "Y")];
        assert_eq!(expand("La casa del casco", &shortcuts), "La casa del casco");
        // An accented letter is part of the word, on either side.
        assert_eq!(expand("Un añoso roble", &shortcuts), "Un añoso roble");
        assert_eq!(expand("Este año no", &shortcuts), "Este Y no");
    }

    #[test]
    fn punctuation_between_its_words_breaks_a_trigger() {
        let shortcuts = [shortcut("mi correo", "ana@example.com")];
        assert_eq!(
            expand("Es mi, correo aparte.", &shortcuts),
            "Es mi, correo aparte."
        );
    }

    #[test]
    fn the_longest_trigger_wins() {
        let shortcuts = [
            shortcut("mi correo", "ana@example.com"),
            shortcut("mi correo de trabajo", "ana@work.example"),
        ];
        assert_eq!(
            expand("Usa mi correo de trabajo.", &shortcuts),
            "Usa ana@work.example."
        );
    }

    #[test]
    fn text_without_a_trigger_is_untouched() {
        let shortcuts = [shortcut("mi correo", "ana@example.com")];
        assert_eq!(expand("Nada que cambiar.", &shortcuts), "Nada que cambiar.");
        assert_eq!(expand("Nada que cambiar.", &[]), "Nada que cambiar.");
    }

    #[test]
    fn sanitize_trims_and_drops_empty_and_repeated_shortcuts() {
        let cleaned = sanitize(vec![
            shortcut("  mi   correo ", " ana@example.com "),
            shortcut("Mi Correo", "otra@example.com"),
            shortcut("", "x"),
            shortcut("...", "x"),
            shortcut("firma", "   "),
        ]);
        assert_eq!(cleaned, vec![shortcut("mi correo", "ana@example.com")]);
    }
}
