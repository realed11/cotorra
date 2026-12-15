//! A pause in the middle of a sentence, which the speech model writes as an
//! ellipsis and often a capital: "no sé, pero... Creo que estaría bien",
//! "tengo que empezar a... pensar en ello", "como... Como con más alegría".
//!
//! On 194 real dictations 17 had one, and all but three were a breath, not a
//! sentence trailing off. Each sent its piece to the cleanup model, which
//! took the ellipsis out and now and then reworded what was around it. The
//! ellipsis goes here only where the word before it settles the matter: a
//! word no sentence ends on ("pero", "a", "la", "y", "si"), written in lower
//! case. Then:
//!
//! - the next word is the same one again ("como... Como"): one is kept;
//! - the next word is in lower case ("porque... no vas a romper nada"), or
//!   is written with capitals anywhere ("API", "iPhone", "I"): it stays;
//! - the next word has a sentence's capital: it is lowered when it is an
//!   ordinary word ("pero... Creo"), and kept when it is not, because then
//!   it is a name ("se lo paso a... Marta"). With nothing to ask which
//!   ([`crate::audio_toolkit::ordinary_word`]) the ellipsis stays.
//!
//! Everything else is the model's call, and keeps its ellipsis: a pause
//! after any other word, which may end a thought ("ya directamente... Solo
//! me ha dejado") or want a comma ("No sé... igual mañana lo vemos"), a
//! sentence given up and started over ("quiero ir a... Bueno, mejor no"), a
//! question that opens after it, and an ellipsis that ends the text or a
//! line. Only Spanish and English are read this way.

use icu_normalizer::ComposingNormalizerBorrowed;

use crate::audio_toolkit::chunking::NEVER_LAST;
use crate::audio_toolkit::ordinary_word;

/// Words a pause follows without ending the sentence, beside [`NEVER_LAST`],
/// which leaves them out because a chunk may end on a word spelt the same
/// ("sí" written without its accent).
const NEVER_BEFORE_A_PAUSE: &[&str] = &["si", "pues", "se"];

/// Words said twice around a pause, the second time to carry on. Beside the
/// two lists above: these do end sentences ("no para", "what for"), so only
/// the word said again closes the pause after them.
const SAID_AGAIN: &[&str] = &[
    "como", "para", "cuando", "lo", "me", "te", "le", "to", "for", "with", "when",
];

/// Words a speaker starts over with: after one of these the sentence before
/// the pause was given up ("quiero ir a... Bueno, mejor no"), and what to
/// keep of it is the model's call.
const STARTS_OVER: &[&str] = &[
    "bueno", "perdón", "perdon", "digo", "mejor", "vale", "nada", "espera", "well", "sorry",
    "actually", "wait", "ok", "okay",
];

/// The letters and digits of `word`, composed and in lower case.
fn letters(word: &str) -> String {
    ComposingNormalizerBorrowed::new_nfc()
        .normalize(word)
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Whether the words after a pause start the sentence over.
fn starts_over(next: &str, then: Option<&str>) -> bool {
    let next = letters(next);
    STARTS_OVER.contains(&next.as_str())
        || (next == "o" && then.is_some_and(|word| letters(word) == "sea"))
        || (next == "i" && then.is_some_and(|word| letters(word) == "mean"))
}

/// `word` without the ellipsis it ends in, if it ends in one after a word.
fn before_ellipsis(word: &str) -> Option<&str> {
    let stem = word
        .strip_suffix('…')
        .or_else(|| word.strip_suffix("..."))?;
    let said = stem.trim_end_matches(['.', '…']);
    (said == stem && said.chars().last().is_some_and(char::is_alphabetic)).then_some(said)
}

/// Whether `word` is capitalised only because a sentence seemed to start:
/// one capital and lower case after it, and not the English "I".
fn only_a_sentence_capital(word: &str) -> bool {
    let mut letters = word.chars().filter(|c| c.is_alphanumeric());
    let Some(first) = letters.next() else {
        return false;
    };
    let rest: Vec<char> = letters.collect();
    first.is_uppercase()
        && !(first == 'I' && (rest.is_empty() || word.contains(['\'', '’'])))
        && rest.iter().all(|c| c.is_lowercase())
}

fn lowered(word: &str) -> String {
    let mut done = false;
    word.chars()
        .flat_map(|c| {
            if !done && c.is_alphabetic() {
                done = true;
                c.to_lowercase().collect::<Vec<_>>()
            } else {
                vec![c]
            }
        })
        .collect()
}

/// What a pause does to the word after it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Next {
    /// It is the word before the pause again: it goes.
    Again,
    /// It carries the sentence on, with its capital lowered.
    Lowered,
    /// It carries the sentence on as it is written.
    Kept,
}

/// How the pause after `said` is closed, given the two words after it; `None`
/// when the ellipsis stays.
fn closes(said: &str, next: &str, then: Option<&str>) -> Option<Next> {
    if next.starts_with(['¿', '¡']) {
        return None;
    }
    let key = letters(said);
    let goes_on =
        NEVER_LAST.contains(&key.as_str()) || NEVER_BEFORE_A_PAUSE.contains(&key.as_str());
    if letters(next) == key {
        return (goes_on || SAID_AGAIN.contains(&key.as_str())).then_some(Next::Again);
    }
    // "Plan A... Then we go": a capital is no function word.
    if !goes_on || said.chars().any(char::is_uppercase) || starts_over(next, then) {
        return None;
    }
    if !only_a_sentence_capital(next) {
        return Some(Next::Kept);
    }
    match ordinary_word(&letters(next))? {
        true => Some(Next::Lowered),
        false => Some(Next::Kept),
    }
}

/// Takes out the ellipses of `text` that only mark a pause; see the module
/// docs. The line breaks and spaces of `text` are kept. `language` is the
/// dictation's code, when known.
pub fn close(text: &str, language: Option<&str>) -> String {
    let read = language.is_none_or(|code| {
        let code = code.to_ascii_lowercase();
        code.starts_with("es") || code.starts_with("en")
    });
    if !read || (!text.contains("...") && !text.contains('…')) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    // What the pause just closed does to the word being read, and the word
    // before that pause.
    let mut after_pause: Option<(String, Next)> = None;
    let mut rest = text;
    while !rest.is_empty() {
        let start = rest.len() - rest.trim_start().len();
        let (space, from_word) = rest.split_at(start);
        let end = from_word
            .find(char::is_whitespace)
            .unwrap_or(from_word.len());
        let (word, tail) = from_word.split_at(end);
        rest = tail;
        if word.is_empty() {
            out.push_str(space);
            break;
        }
        let mut following = tail.split_whitespace();
        let next = following.next();
        let then = following.next();
        // A line break after the ellipsis is the speaker's, or a list's.
        let gap = &tail[..tail.len() - tail.trim_start().len()];
        let next = next.filter(|_| !gap.contains('\n'));

        let mut word = word.to_string();
        match after_pause.take() {
            Some((said, Next::Again)) => {
                // The first one stands for both, with whatever follows the
                // second ("como... Como," keeps the comma).
                match (before_ellipsis(&word), next) {
                    // "a... A... pensar": still pausing on the same word.
                    (Some(_), Some(next)) => match closes(&said, next, then) {
                        Some(how) => after_pause = Some((said, how)),
                        None => out.push_str("..."),
                    },
                    // "Voy a... A...": the text trails off after all.
                    (Some(_), None) => out.push_str("..."),
                    (None, _) => {
                        let marks = word.trim_start_matches(|c: char| !c.is_alphanumeric());
                        out.push_str(marks.trim_start_matches(char::is_alphanumeric));
                    }
                }
                continue;
            }
            Some((_, Next::Lowered)) => word = lowered(&word),
            Some((_, Next::Kept)) | None => {}
        }

        let closed = before_ellipsis(&word).and_then(|said| {
            let how = closes(said, next?, then)?;
            Some((said.to_string(), how))
        });
        out.push_str(space);
        match closed {
            Some((said, how)) => {
                out.push_str(&said);
                after_pause = Some((said, how));
            }
            None => out.push_str(&word),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::close;
    use crate::audio_toolkit::text::with_ordinary_words;

    const ORDINARY: &[&str] = &["creo", "es", "extensión", "luego", "no", "tenemos", "marta"];

    fn closed(text: &str) -> String {
        with_ordinary_words(ORDINARY, || close(text, Some("es")))
    }

    #[test]
    fn a_pause_after_a_word_no_sentence_ends_on_is_closed() {
        for (said, written) in [
            (
                "No sé, pero... Creo que estaría guay.",
                "No sé, pero creo que estaría guay.",
            ),
            (
                "No tengas miedo porque... no vas a causar nada.",
                "No tengas miedo porque no vas a causar nada.",
            ),
            (
                "Tengo que empezar a... pensar en cómo hacerlo.",
                "Tengo que empezar a pensar en cómo hacerlo.",
            ),
            (
                "Debería hacerlo como... Como con más alegría, como con... más alto.",
                "Debería hacerlo como con más alegría, como con más alto.",
            ),
            (
                "El funcionamiento de la... Extensión del navegador.",
                "El funcionamiento de la extensión del navegador.",
            ),
            (
                "No sé si… Es porque no lo entiendo.",
                "No sé si es porque no lo entiendo.",
            ),
            (
                "Lo subo a la... API de pagos.",
                "Lo subo a la API de pagos.",
            ),
            ("Y, y... Y luego vamos.", "Y, y luego vamos."),
            ("Voy a... A... pensar en ello.", "Voy a pensar en ello."),
            ("Voy a... A...", "Voy a..."),
        ] {
            assert_eq!(closed(said), written);
        }
        assert_eq!(
            with_ordinary_words(&["think"], || close(
                "I told them but... I think it is fine.",
                Some("en")
            )),
            "I told them but I think it is fine."
        );
    }

    #[test]
    fn a_name_after_a_pause_keeps_its_capital() {
        for (said, written) in [
            (
                "Se lo paso a... Pedro, que sabe más.",
                "Se lo paso a Pedro, que sabe más.",
            ),
            ("Hablé con... Pedro ayer.", "Hablé con Pedro ayer."),
            ("Vamos a... Madrid el lunes.", "Vamos a Madrid el lunes."),
        ] {
            assert_eq!(closed(said), written);
        }
        // With nothing to ask, a capital may be a name or a sentence's.
        let said = "No sé, pero... Creo que estaría guay.";
        assert_eq!(close(said, Some("es")), said);
        let lower = "No tengas miedo porque... no vas a causar nada.";
        assert_eq!(
            close(lower, Some("es")),
            "No tengas miedo porque no vas a causar nada."
        );
    }

    #[test]
    fn an_ellipsis_that_may_end_a_thought_stays() {
        for said in [
            "Y cuando pinche ahí ya directamente... Solo me ha dejado escoger.",
            "Yo no puedo... O sea, Eduardo no puede hacerlo.",
            "No sé qué decirte...",
            "Tengo tres opciones...\n- La primera",
            "Del 1... al 10.",
            "Quiero ir a... Bueno, mejor no.",
            "Lo mando por... O sea, lo subo yo.",
            "Se lo paso a... Perdón, se lo paso a Marta.",
            // The same word, in two sentences.
            "No sé qué es... Es que no lo entiendo.",
            "Me dijo que no... No sé qué hacer.",
            "No sé qué... ¿Qué hacemos?",
            // Words a sentence does end on.
            "El coche no para... Tenemos que arreglarlo.",
            "Dime cuando... Yo estoy listo.",
            // A pause that may want a comma.
            "No sé... igual mañana lo vemos.",
            "Cada uno de los vídeos... con su idioma.",
            "Trae pan, leche, etc... y lo que veas.",
            "Elige el plan A... Luego vemos el otro.",
            "Nothing to see here.",
        ] {
            assert_eq!(closed(said), said);
        }
        for said in [
            "I didn't want to... She made me.",
            "That's what I was looking for... Thanks a lot.",
            "I don't know what to do... Do you have any idea?",
        ] {
            assert_eq!(
                with_ordinary_words(&["she", "thanks", "do"], || close(said, Some("en"))),
                said
            );
        }
    }

    #[test]
    fn other_languages_and_decomposed_accents_are_left_alone() {
        let french = "Je viens de... Paris.";
        assert_eq!(close(french, Some("fr")), french);
        // "cómo" with a combining accent is not "como".
        let decomposed = "No sé co\u{301}mo... Como siempre, supongo.";
        assert_eq!(closed(decomposed), decomposed);
    }

    #[test]
    fn spaces_and_lines_are_kept() {
        assert_eq!(
            closed("Hola.\n\nEs que a... veces pasa.\n"),
            "Hola.\n\nEs que a veces pasa.\n"
        );
    }
}
