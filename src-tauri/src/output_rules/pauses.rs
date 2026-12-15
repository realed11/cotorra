//! A pause in the middle of a sentence, which the speech model writes as an
//! ellipsis and a capital: "no sé, pero... Creo que estaría bien", "tengo
//! que empezar a... pensar en ello", "como... Como con más alegría".
//!
//! On 194 real dictations 17 had one, and all but three were a breath, not a
//! sentence trailing off. Each sent its piece to the cleanup model, which
//! took the ellipsis out and now and then reworded what was around it. Where
//! the text itself shows the sentence went on, the ellipsis goes here:
//!
//! - the next word is the same one said again ("como... Como"): one is kept;
//! - the next word is in lower case ("porque... no vas a romper nada");
//! - the word before is one no sentence ends on ("pero", "a", "la", "y",
//!   "si"): the capital the model gave the next word goes too, unless that
//!   word is written with capitals anywhere ("API", "iPhone", "I").
//!
//! A sentence given up and started over ("quiero ir a... Bueno, mejor no")
//! keeps its ellipsis. Any other ellipsis may end a thought ("ya directamente... Solo me ha
//! dejado") and stays for the model, as does one that ends the text.

use crate::audio_toolkit::chunking::NEVER_LAST;

/// Words a pause follows without ending the sentence, beside [`NEVER_LAST`],
/// which leaves them out because a chunk may end on them ("sí", written
/// without its accent, or "lo" in "no lo sé. Lo…").
const NEVER_BEFORE_A_PAUSE: &[&str] = &[
    "si", "como", "pues", "cuando", "para", "se", "when", "to", "for", "with",
];

/// Words a speaker starts over with: after one of these the sentence before
/// the pause was given up ("quiero ir a... Bueno, mejor no"), and what to
/// keep of it is the model's call.
const STARTS_OVER: &[&str] = &[
    "bueno", "perdón", "perdon", "digo", "mejor", "vale", "nada", "espera", "well", "sorry",
    "actually", "wait", "ok", "okay",
];

/// Whether the words after a pause start the sentence over.
fn starts_over(next: &str, then: Option<&str>) -> bool {
    let next = letters(next);
    STARTS_OVER.contains(&next.as_str())
        || (next == "o" && then.is_some_and(|word| letters(word) == "sea"))
        || (next == "i" && then.is_some_and(|word| letters(word) == "mean"))
}

fn letters(word: &str) -> String {
    word.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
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

/// Takes out the ellipses of `text` that only mark a pause; see the module
/// docs. The line breaks and spaces of `text` are kept.
pub fn close(text: &str) -> String {
    if !text.contains("...") && !text.contains('…') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    // Whether the word being read follows a pause that was closed, and what
    // was said before that pause.
    let mut after_pause: Option<(String, bool)> = None;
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

        let mut word = word.to_string();
        if let Some((said, never_last)) = after_pause.take() {
            if letters(&word) == said {
                // The same word again: the first one stands for both, with
                // whatever follows the second ("como... Como," keeps the comma).
                let tail_marks: String = word
                    .chars()
                    .rev()
                    .take_while(|c| !c.is_alphanumeric())
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                if before_ellipsis(&word).is_some() {
                    // "a... A... pensar": still pausing on the same word.
                    after_pause = Some((said, never_last));
                } else {
                    out.push_str(&tail_marks);
                }
                continue;
            }
            if never_last && only_a_sentence_capital(&word) {
                word = lowered(&word);
            }
        }

        let mut following = tail.split_whitespace();
        let next = following.next();
        let then = following.next();
        let closed = before_ellipsis(&word).and_then(|said| {
            let next = next?;
            // A line break after the ellipsis is the speaker's, or a list's.
            let gap = &tail[..tail.len() - tail.trim_start().len()];
            if gap.contains('\n') {
                return None;
            }
            let key = letters(said);
            let never_last =
                NEVER_LAST.contains(&key.as_str()) || NEVER_BEFORE_A_PAUSE.contains(&key.as_str());
            let goes_on = letters(next) == key
                || next.chars().next().is_some_and(char::is_lowercase)
                || (never_last && !starts_over(next, then));
            goes_on.then(|| (said.to_string(), key, never_last))
        });
        out.push_str(space);
        match closed {
            Some((said, key, never_last)) => {
                out.push_str(&said);
                after_pause = Some((key, never_last));
            }
            None => out.push_str(&word),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::close;

    #[test]
    fn a_pause_in_the_middle_of_a_sentence_is_closed() {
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
                "Cada uno de los vídeos... con su idioma.",
                "Cada uno de los vídeos con su idioma.",
            ),
            (
                "No sé si… Es porque no lo entiendo.",
                "No sé si es porque no lo entiendo.",
            ),
            (
                "I told them but... I think it is fine.",
                "I told them but I think it is fine.",
            ),
            (
                "Lo subo a la... API de pagos.",
                "Lo subo a la API de pagos.",
            ),
            ("Y, y... Y luego vamos.", "Y, y luego vamos."),
        ] {
            assert_eq!(close(said), written);
        }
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
            "Nothing to see here.",
        ] {
            assert_eq!(close(said), said);
        }
    }

    #[test]
    fn spaces_and_lines_are_kept() {
        assert_eq!(
            close("Hola.\n\nEs que a... veces pasa.\n"),
            "Hola.\n\nEs que a veces pasa.\n"
        );
    }
}
