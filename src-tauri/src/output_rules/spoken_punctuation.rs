//! Punctuation said aloud: "hola coma qué tal punto" → "hola, qué tal."
//!
//! Off unless the user turns it on (`spoken_punctuation`): "punto", "coma"
//! and "period" are ordinary words too, and the speech model already
//! punctuates from the voice. With it on, a mark's name is written as the
//! mark wherever it is said, on the transcript, before the voice commands
//! and the cleanup:
//!
//! - closing marks (`, . ; : ? ! … )`) go against the word before them, and
//!   take the place of the comma or stop the speech model wrote for the
//!   pause around the name; after `. ? ! …` the next word gets a capital;
//! - opening marks (`( ¿ ¡`) go against the word after them;
//! - "comillas" / "quote" opens a quotation, and closes it the next time.
//!
//! A name stays a word where it reads as one: after a determiner or a
//! preposition ("el punto de encuentro", "en coma", "a las tres en punto",
//! "the period"), and "punto" / "period" / "dot" before "de" / "of" or in an
//! address ("cotorra punto com").

use super::join::Casing;
use super::voice_commands::says;
use crate::cleanup::guard::fold_char;
use crate::text_shortcuts::{words, Word};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    /// Written against the word before; `true` when it ends a sentence.
    Close(&'static str, bool),
    /// Written against the word after.
    Open(&'static str),
    /// Opens a quotation, or closes the one that is open.
    Quote,
}

/// A mark's name (lowercase, accents folded), the mark, and whether the name
/// is also an ordinary word, which a determiner before it gives away.
/// Longer names come first, so "punto y coma" is not a stop.
const NAMES: &[(&[&str], Mark, bool)] = &[
    (
        &["signo", "de", "interrogacion"],
        Mark::Close("?", true),
        false,
    ),
    (
        &["signo", "de", "exclamacion"],
        Mark::Close("!", true),
        false,
    ),
    (&["punto", "y", "coma"], Mark::Close(";", false), false),
    (&["puntos", "suspensivos"], Mark::Close("…", true), true),
    (&["dos", "puntos"], Mark::Close(":", false), true),
    (&["abrir", "interrogacion"], Mark::Open("¿"), false),
    (&["abre", "interrogacion"], Mark::Open("¿"), false),
    (&["cerrar", "interrogacion"], Mark::Close("?", true), false),
    (&["cierra", "interrogacion"], Mark::Close("?", true), false),
    (&["abrir", "exclamacion"], Mark::Open("¡"), false),
    (&["abre", "exclamacion"], Mark::Open("¡"), false),
    (&["cerrar", "exclamacion"], Mark::Close("!", true), false),
    (&["cierra", "exclamacion"], Mark::Close("!", true), false),
    (&["abrir", "parentesis"], Mark::Open("("), false),
    (&["abre", "parentesis"], Mark::Open("("), false),
    (&["cerrar", "parentesis"], Mark::Close(")", false), false),
    (&["cierra", "parentesis"], Mark::Close(")", false), false),
    (&["abrir", "comillas"], Mark::Quote, false),
    (&["abre", "comillas"], Mark::Quote, false),
    (&["cerrar", "comillas"], Mark::Quote, false),
    (&["cierra", "comillas"], Mark::Quote, false),
    (&["question", "mark"], Mark::Close("?", true), false),
    (&["exclamation", "mark"], Mark::Close("!", true), false),
    (&["exclamation", "point"], Mark::Close("!", true), false),
    (&["full", "stop"], Mark::Close(".", true), true),
    (&["open", "parenthesis"], Mark::Open("("), false),
    (&["open", "paren"], Mark::Open("("), false),
    (&["close", "parenthesis"], Mark::Close(")", false), false),
    (&["close", "paren"], Mark::Close(")", false), false),
    (&["open", "quote"], Mark::Quote, false),
    (&["close", "quote"], Mark::Quote, false),
    (&["end", "quote"], Mark::Quote, false),
    (&["coma"], Mark::Close(",", false), true),
    (&["punto"], Mark::Close(".", true), true),
    (&["comillas"], Mark::Quote, true),
    (&["comma"], Mark::Close(",", false), true),
    (&["period"], Mark::Close(".", true), true),
    (&["colon"], Mark::Close(":", false), true),
    (&["semicolon"], Mark::Close(";", false), true),
    (&["ellipsis"], Mark::Close("…", true), true),
    (&["quote"], Mark::Quote, true),
    (&["unquote"], Mark::Quote, false),
];

/// Words a name follows when it is a word of the sentence.
const BEFORE_A_WORD: &[&str] = &[
    "el", "la", "los", "las", "un", "una", "unos", "unas", "al", "del", "este", "esta", "ese",
    "esa", "estos", "esos", "mi", "tu", "su", "mis", "tus", "sus", "en", "a", "de", "cada",
    "ningun", "algun", "otro", "otra", "primer", "segundo", "ultimo", "mismo", "the", "an", "this",
    "that", "these", "those", "my", "your", "his", "her", "its", "our", "their", "of", "no",
    "each", "every", "one", "another", "first", "second", "last", "same", "time", "trial", "grace",
];

/// Words that make "punto" / "period" a word, or part of an address.
const AFTER_A_WORD: &[&str] = &["de", "of", "com", "es", "org", "net", "io", "dev"];

/// The punctuation the speech model writes for the pause around a name.
const PAUSES: &[char] = &[',', ';', '.', ':'];

fn folded(word: &Word) -> String {
    word.lower.chars().flat_map(fold_char).collect()
}

/// The mark named at `all[index]`, and how many words name it.
fn named(all: &[Word], index: usize, text: &str) -> Option<(Mark, usize)> {
    let &(name, mark, also_a_word) = NAMES.iter().find(|(name, _, _)| {
        all.get(index..index + name.len())
            .is_some_and(|found| says(found, name, text))
    })?;
    if also_a_word {
        let before = index.checked_sub(1).map(|at| folded(&all[at]));
        if before.is_some_and(|word| BEFORE_A_WORD.contains(&word.as_str())) {
            return None;
        }
        let after = all.get(index + name.len()).map(folded);
        if name.len() == 1
            && matches!(mark, Mark::Close(".", _))
            && after.is_some_and(|word| AFTER_A_WORD.contains(&word.as_str()))
        {
            return None;
        }
    }
    Some((mark, name.len()))
}

/// `text` with every mark that was named written as the mark.
pub fn apply(text: &str, casing: &Casing) -> String {
    let all = words(text);
    let mut out = String::with_capacity(text.len());
    let mut copied_to = 0;
    let mut index = 0;
    // What the last mark asks of the words after it.
    let mut capital_next = false;
    let mut glue_next = false;
    let mut quote_open = false;
    let push = |out: &mut String, piece: &str, capital: &mut bool, glue: &mut bool| {
        let piece = if *glue { piece.trim_start() } else { piece };
        if piece.trim().is_empty() {
            out.push_str(piece);
            return;
        }
        if *capital {
            out.push_str(&casing.capitalise_start(piece));
        } else {
            out.push_str(piece);
        }
        *capital = false;
        *glue = false;
    };
    while index < all.len() {
        let Some((mark, length)) = named(&all, index, text) else {
            index += 1;
            continue;
        };
        let (start, end) = (all[index].start, all[index + length - 1].end);
        push(
            &mut out,
            &text[copied_to..start],
            &mut capital_next,
            &mut glue_next,
        );
        let mark = match mark {
            Mark::Quote => {
                quote_open = !quote_open;
                if quote_open {
                    Mark::Open("\"")
                } else {
                    Mark::Close("\"", false)
                }
            }
            mark => mark,
        };
        // The pause before the name, and an opening mark the speech model
        // put on the name itself.
        let kept = out.trim_end_matches([' ', '\t', '¿', '¡']).len();
        out.truncate(kept);
        match mark {
            Mark::Close(written, ends_sentence) => {
                let kept = out.trim_end_matches(PAUSES).trim_end().len();
                // A mark with nothing before it has nothing to close.
                if kept > 0 {
                    out.truncate(kept);
                    out.push_str(written);
                    capital_next = ends_sentence;
                }
            }
            Mark::Open(written) => {
                let kept = out.trim_end_matches([',', ';']).trim_end().len();
                out.truncate(kept);
                if !out.is_empty() && !out.ends_with(['\n', '(', '"']) {
                    out.push(' ');
                }
                out.push_str(written);
                glue_next = true;
            }
            Mark::Quote => {}
        }
        // The punctuation the speech model put on the name goes with it.
        let after = &text[end..];
        copied_to = text.len()
            - after
                .trim_start_matches(|c: char| PAUSES.contains(&c) || "!?…".contains(c))
                .len();
        index += length;
    }
    push(
        &mut out,
        &text[copied_to..],
        &mut capital_next,
        &mut glue_next,
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked(text: &str) -> String {
        apply(text, &Casing::default())
    }

    #[test]
    fn a_named_mark_is_written_against_its_word() {
        assert_eq!(marked("hola coma qué tal punto"), "hola, qué tal.");
        assert_eq!(
            marked("hello comma how are you question mark"),
            "hello, how are you?"
        );
        assert_eq!(marked("Lista dos puntos pan y leche"), "Lista: pan y leche");
        assert_eq!(marked("espera puntos suspensivos"), "espera…");
    }

    #[test]
    fn the_pause_the_speech_model_wrote_goes_with_the_name() {
        assert_eq!(marked("Hola, coma, qué tal. Punto."), "Hola, qué tal.");
        assert_eq!(
            marked("Ven mañana. Punto y coma. O no."),
            "Ven mañana; O no."
        );
    }

    #[test]
    fn a_capital_follows_a_mark_that_ends_a_sentence() {
        assert_eq!(marked("ven punto mañana hablamos"), "ven. Mañana hablamos");
        assert_eq!(
            marked("is it done question mark tell me"),
            "is it done? Tell me"
        );
    }

    #[test]
    fn opening_marks_go_against_the_next_word() {
        assert_eq!(
            marked("Lo vi abrir paréntesis creo cerrar paréntesis ayer"),
            "Lo vi (creo) ayer"
        );
        assert_eq!(
            marked("Dijo comillas hola comillas y se fue"),
            "Dijo \"hola\" y se fue"
        );
        assert_eq!(
            marked("abre interrogación vienes cierra interrogación"),
            "¿vienes?"
        );
    }

    #[test]
    fn a_name_that_is_a_word_of_the_sentence_stays() {
        for text in [
            "Quedamos a las tres en punto.",
            "Ese es el punto de encuentro.",
            "Estuvo en coma dos días.",
            "Escribe a cotorra punto com.",
            "No veo los dos puntos.",
            "It lasted for the period of a week.",
            "He was in a coma.",
        ] {
            assert_eq!(marked(text), text);
        }
    }
}
