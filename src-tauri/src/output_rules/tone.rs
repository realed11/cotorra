//! The tone of the app a dictation goes into: capitals and the final stop,
//! never the words.
//!
//! The rule, on the whole text about to be pasted:
//!
//! - casual: the full stop that ends the dictation goes ("Nos vemos
//!   mañana"). A question mark, an exclamation mark and an ellipsis stay,
//!   and so does every stop before the last.
//! - very casual: the same, and every letter in lower case. A dictionary
//!   term, a correction's right side and a text shortcut's replacement keep
//!   the capitals the user gave them.
//! - no tone: the text as it is.
//!
//! The model was asked for this and did not hold to it: over six texts and
//! two models, "formal" never differed from no tone (it is no longer a
//! tone), the chat model wrote "casual" as it was said or all in lower case
//! from one text to the next, and "very casual" kept or dropped every stop.
//! So the model is no longer told the tone, and a dictation is not sent to
//! it for the tone alone.

use crate::settings::CleanupTone;

/// `text` in `tone`. `protected` holds the texts whose capitals are the
/// user's own.
pub fn in_tone(text: &str, tone: CleanupTone, protected: &[String]) -> String {
    match tone {
        CleanupTone::None => text.to_string(),
        CleanupTone::Casual => without_final_stop(text).to_string(),
        CleanupTone::VeryCasual => lowered(without_final_stop(text), protected),
    }
}

/// `text` without the full stop it ends with: one stop after a word, a
/// figure or a closing mark, not the last of an ellipsis.
fn without_final_stop(text: &str) -> &str {
    let end = text.trim_end();
    let Some(body) = end.strip_suffix('.') else {
        return text;
    };
    let ends_a_sentence = body
        .chars()
        .next_back()
        .is_some_and(|last| last.is_alphanumeric() || ")]»”\"'%".contains(last));
    if ends_a_sentence {
        body
    } else {
        text
    }
}

/// `text` in lower case, but for the `protected` texts written as given.
fn lowered(text: &str, protected: &[String]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(letter) = text[at..].chars().next() {
        let starts_a_word = !text[..at]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric);
        let term = protected.iter().find(|term| {
            starts_a_word
                && term.chars().any(char::is_uppercase)
                && text[at..].starts_with(term.as_str())
                && !text[at + term.len()..].starts_with(char::is_alphanumeric)
        });
        match term {
            Some(term) => {
                out.push_str(term);
                at += term.len();
            }
            None => {
                out.extend(letter.to_lowercase());
                at += letter.len_utf8();
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn in_plain(text: &str, tone: CleanupTone) -> String {
        in_tone(text, tone, &[])
    }

    #[test]
    fn no_tone_changes_nothing() {
        let text = "Gracias, Marta. Nos vemos mañana.";
        assert_eq!(in_plain(text, CleanupTone::None), text);
    }

    #[test]
    fn casual_drops_only_the_stop_that_ends_the_dictation() {
        for (said, written) in [
            (
                "Gracias, Marta. Nos vemos mañana.",
                "Gracias, Marta. Nos vemos mañana",
            ),
            ("Sube un 10 %.", "Sube un 10 %"),
            ("Lo dijo (creo).", "Lo dijo (creo)"),
            (
                "Primera línea.\nSegunda línea.",
                "Primera línea.\nSegunda línea",
            ),
            // What is not a full stop stays.
            ("¿Te viene bien mañana?", "¿Te viene bien mañana?"),
            ("¡Gracias!", "¡Gracias!"),
            ("No sé...", "No sé..."),
            ("No sé…", "No sé…"),
            ("Nos vemos mañana", "Nos vemos mañana"),
            ("", ""),
        ] {
            assert_eq!(in_plain(said, CleanupTone::Casual), written, "{said}");
        }
    }

    #[test]
    fn very_casual_is_lower_case_without_the_final_stop() {
        for (said, written) in [
            (
                "Gracias, Marta. Nos vemos mañana.",
                "gracias, marta. nos vemos mañana",
            ),
            ("¿Vienes el Jueves? Sí.", "¿vienes el jueves? sí"),
            ("ÁRBOL Ñandú Über", "árbol ñandú über"),
        ] {
            assert_eq!(in_plain(said, CleanupTone::VeryCasual), written, "{said}");
        }
    }

    #[test]
    fn the_users_own_terms_keep_their_capitals() {
        let terms = vec![
            "PostHog".to_string(),
            "Sabrosia".to_string(),
            "rumbo".to_string(),
        ];
        assert_eq!(
            in_tone(
                "Lo he visto en PostHog. Sabrosia va bien, y PostHogs no existe.",
                CleanupTone::VeryCasual,
                &terms
            ),
            "lo he visto en PostHog. Sabrosia va bien, y posthogs no existe"
        );
    }
}
