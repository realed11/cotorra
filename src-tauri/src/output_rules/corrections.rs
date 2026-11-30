//! Dictionary corrections: "what Cotorra writes" → "what it should write".
//!
//! A term in the dictionary is a hint, and the speech model or the cleanup
//! may still write it their own way. A correction is not a hint: wherever
//! the wrong text appears as whole words, the right one replaces it, in
//! code, after the cleanup.

use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct DictionaryCorrection {
    /// What Cotorra writes.
    pub wrong: String,
    /// What it should write.
    pub right: String,
}

/// Trims every correction, drops the ones with nothing to find or to write
/// and the ones that would change nothing, and keeps the first of any two
/// for the same text.
pub fn sanitize(corrections: Vec<DictionaryCorrection>) -> Vec<DictionaryCorrection> {
    let mut seen = Vec::new();
    corrections
        .into_iter()
        .filter_map(|correction| {
            let wrong = correction
                .wrong
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let right = correction
                .right
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let key = wrong.to_lowercase();
            if wrong.is_empty() || right.is_empty() || wrong == right || seen.contains(&key) {
                return None;
            }
            seen.push(key);
            Some(DictionaryCorrection { wrong, right })
        })
        .collect()
}

/// Where `pattern` (lowercase, single spaces) stops matching `text`, when it
/// matches from the start: any case, and any run of spaces for a space.
fn match_end(text: &str, pattern: &[char]) -> Option<usize> {
    let mut chars = text.char_indices().peekable();
    let mut end = 0;
    let mut position = 0;
    while position < pattern.len() {
        if pattern[position] == ' ' {
            let mut spaces = 0;
            while let Some((index, c)) = chars.next_if(|&(_, c)| c.is_whitespace()) {
                end = index + c.len_utf8();
                spaces += 1;
            }
            if spaces == 0 {
                return None;
            }
            position += 1;
            continue;
        }
        let (index, c) = chars.next()?;
        for lower in c.to_lowercase() {
            if pattern.get(position) != Some(&lower) {
                return None;
            }
            position += 1;
        }
        end = index + c.len_utf8();
    }
    Some(end)
}

/// Replaces every wrong text in `text` with its right one.
///
/// A wrong text matches whatever its case, and only as whole words: the
/// character before it and the one after it must not be a letter or a digit,
/// in any script. (A `\b` in a regex splits "años" at the "ñ".) The
/// punctuation after it is not part of the match, so it stays: "teh." becomes
/// "the.". The longest wrong text wins where two could match, and what a
/// correction wrote is not corrected again.
pub fn apply(text: &str, corrections: &[DictionaryCorrection]) -> String {
    let mut patterns: Vec<(Vec<char>, &str)> = corrections
        .iter()
        .map(|correction| {
            let pattern = correction
                .wrong
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
                .chars()
                .collect::<Vec<_>>();
            (pattern, correction.right.as_str())
        })
        .filter(|(pattern, _)| !pattern.is_empty())
        .collect();
    if patterns.is_empty() {
        return text.to_string();
    }
    patterns.sort_by_key(|(pattern, _)| std::cmp::Reverse(pattern.len()));

    let mut out = String::with_capacity(text.len());
    let mut previous: Option<char> = None;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let found = (!previous.is_some_and(char::is_alphanumeric))
            .then(|| {
                patterns.iter().find_map(|(pattern, right)| {
                    let end = match_end(rest, pattern)?;
                    let whole = !rest[end..]
                        .chars()
                        .next()
                        .is_some_and(char::is_alphanumeric);
                    whole.then_some((end, *right))
                })
            })
            .flatten();
        match found {
            Some((end, right)) => {
                out.push_str(right);
                previous = rest[..end].chars().next_back();
                rest = &rest[end..];
            }
            None => {
                out.push(c);
                previous = Some(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn correction(wrong: &str, right: &str) -> DictionaryCorrection {
        DictionaryCorrection {
            wrong: wrong.to_string(),
            right: right.to_string(),
        }
    }

    #[test]
    fn a_wrong_word_is_replaced_whatever_its_case() {
        let corrections = [correction("plumifai", "Plumify")];
        assert_eq!(
            apply("He hablado con Plumifai y con PLUMIFAI hoy.", &corrections),
            "He hablado con Plumify y con Plumify hoy."
        );
    }

    #[test]
    fn the_punctuation_after_it_stays() {
        let corrections = [correction("teh", "the")];
        assert_eq!(apply("teh.", &corrections), "the.");
        assert_eq!(apply("¿Teh?", &corrections), "¿the?");
        assert_eq!(apply("(teh), teh; teh!", &corrections), "(the), the; the!");
    }

    #[test]
    fn only_whole_words_match_also_with_accents() {
        let corrections = [correction("ano", "año"), correction("cas", "X")];
        assert_eq!(apply("El ano pasado", &corrections), "El año pasado");
        // "ñ", "á" and digits are part of a word, on either side.
        assert_eq!(apply("Un anónimo", &corrections), "Un anónimo");
        assert_eq!(apply("El piano suena", &corrections), "El piano suena");
        assert_eq!(apply("campañano", &corrections), "campañano");
        assert_eq!(apply("ano2 y 2ano", &corrections), "ano2 y 2ano");
        assert_eq!(
            apply("La casa del casco", &corrections),
            "La casa del casco"
        );
    }

    #[test]
    fn a_wrong_text_with_an_accent_matches() {
        let corrections = [correction("málaga", "Málaga"), correction("ñu", "Ñu")];
        assert_eq!(
            apply("Voy a málaga y a MÁLAGA.", &corrections),
            "Voy a Málaga y a Málaga."
        );
        assert_eq!(apply("Un ñu, dos ñus", &corrections), "Un Ñu, dos ñus");
    }

    #[test]
    fn several_words_and_punctuation_can_be_corrected() {
        let corrections = [
            correction("supa base", "Supabase"),
            correction("next.yes", "Next.js"),
            correction("c plus plus", "C++"),
        ];
        assert_eq!(
            apply("La migración a Supa  Base va bien.", &corrections),
            "La migración a Supabase va bien."
        );
        assert_eq!(
            apply("Está hecho con next.yes y c plus plus.", &corrections),
            "Está hecho con Next.js y C++."
        );
    }

    #[test]
    fn the_longest_wrong_text_wins() {
        let corrections = [
            correction("supa", "Súper"),
            correction("supa base", "Supabase"),
        ];
        assert_eq!(apply("supa base y supa", &corrections), "Supabase y Súper");
    }

    #[test]
    fn a_correction_is_not_corrected_again() {
        let corrections = [correction("a", "b"), correction("b", "c")];
        assert_eq!(apply("a b", &corrections), "b c");
    }

    #[test]
    fn text_without_a_wrong_word_is_untouched() {
        let corrections = [correction("teh", "the")];
        assert_eq!(
            apply("Nada que cambiar.", &corrections),
            "Nada que cambiar."
        );
        assert_eq!(apply("Nada que cambiar.", &[]), "Nada que cambiar.");
        assert_eq!(apply("", &corrections), "");
    }

    #[test]
    fn sanitize_trims_and_drops_empty_repeated_and_idle_corrections() {
        let cleaned = sanitize(vec![
            correction("  supa   base ", " Supabase "),
            correction("Supa Base", "otra"),
            correction("", "x"),
            correction("x", "   "),
            correction("igual", "igual"),
            correction("github", "GitHub"),
        ]);
        assert_eq!(
            cleaned,
            vec![
                correction("supa base", "Supabase"),
                correction("github", "GitHub")
            ]
        );
    }
}
