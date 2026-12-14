//! The layout of an email: the greeting on a line of its own, a blank line,
//! the body, a blank line, and the sign-off with the name under it.
//!
//! "Hola Marta, te envío el informe. Un saludo, Daniel." →
//!
//! ```text
//! Hola Marta,
//!
//! Te envío el informe.
//!
//! Un saludo,
//! Daniel
//! ```
//!
//! Only in an email app (`apps::AppCategory::Email`) with the setting on,
//! and only on a dictation without line breaks: one that has them was laid
//! out by the speaker.
//!
//! - **Greeting:** the dictation opens with a greeting word ("Hola",
//!   "Buenos días", "Estimada", "Hi", "Dear"...) and at most four more
//!   words before the first `,` `.` `:` or `!`, and something follows.
//! - **Sign-off:** the last sentence is a closing ("Un saludo", "Gracias",
//!   "Best regards"...), alone or followed by up to three capitalised
//!   words. After a closing that is not thanks those words are the sender's
//!   name and go on the next line; after "Gracias" / "Thanks" they may be
//!   the reader's, so the sentence stays as said.

use super::join::Casing;
use crate::cleanup::guard::fold_char;
use crate::text_shortcuts::words;

const GREETINGS: &[&str] = &[
    "buenos dias",
    "buenas tardes",
    "buenas noches",
    "good morning",
    "good afternoon",
    "good evening",
    "hola",
    "buenas",
    "estimado",
    "estimada",
    "estimados",
    "querido",
    "querida",
    "hi",
    "hello",
    "hey",
    "dear",
];

/// Closings, and whether a name after one is the sender's.
const CLOSINGS: &[(&str, bool)] = &[
    ("un cordial saludo", true),
    ("saludos cordiales", true),
    ("un saludo", true),
    ("saludos", true),
    ("un abrazo", true),
    ("abrazos", true),
    ("atentamente", true),
    ("muchas gracias", false),
    ("mil gracias", false),
    ("gracias", false),
    ("best regards", true),
    ("kind regards", true),
    ("warm regards", true),
    ("all the best", true),
    ("regards", true),
    ("best", true),
    ("sincerely", true),
    ("cheers", true),
    ("take care", true),
    ("many thanks", false),
    ("thank you", false),
    ("thanks", false),
];

/// The most words a greeting holds after its opening ("Hola a todos los
/// compañeros").
const GREETING_NAME_WORDS: usize = 4;
const SIGNATURE_WORDS: usize = 3;

/// The folded words of `text`, with a space between them.
fn folded_words(text: &str) -> Vec<String> {
    words(text)
        .iter()
        .map(|word| word.lower.chars().flat_map(fold_char).collect())
        .collect()
}

/// How many of `said` are the words of `phrase`, when it opens with them.
fn opens_with(said: &[String], phrase: &str) -> Option<usize> {
    let phrase: Vec<&str> = phrase.split(' ').collect();
    (said.len() >= phrase.len() && said.iter().zip(&phrase).all(|(a, b)| a == b))
        .then_some(phrase.len())
}

/// The greeting `text` opens with, its mark included, and what follows it.
fn split_greeting(text: &str) -> Option<(&str, &str)> {
    let at = text.find([',', '.', ':', '!'])?;
    let said = folded_words(&text[..at]);
    let opening = GREETINGS
        .iter()
        .find_map(|greeting| opens_with(&said, greeting))?;
    let rest = text[at + 1..].trim_start();
    (said.len() <= opening + GREETING_NAME_WORDS && !rest.is_empty())
        .then_some((&text[..at + 1], rest))
}

/// The body of `text` and its sign-off as it is to be written, when its last
/// sentence is one.
fn split_sign_off(text: &str) -> Option<(&str, String)> {
    let trimmed = text.trim_end();
    let at = trimmed
        .char_indices()
        .filter(|&(index, c)| ".!?".contains(c) && trimmed[index + 1..].starts_with(' '))
        .map(|(index, _)| index)
        .next_back()?;
    let (body, last) = (&trimmed[..at + 1], trimmed[at + 1..].trim_start());
    let all = words(last);
    let said = folded_words(last);
    let (length, names_sender) = CLOSINGS
        .iter()
        .find_map(|&(closing, sender)| opens_with(&said, closing).map(|n| (n, sender)))?;
    let closing = &last[..all[length - 1].end];
    let tail = last[all[length - 1].end..]
        .trim_start_matches([',', ' '])
        .trim_end_matches(['.', '!']);
    if tail.is_empty() {
        return Some((body, last.to_string()));
    }
    let is_name = tail.split(' ').count() <= SIGNATURE_WORDS
        && tail
            .split(' ')
            .all(|word| word.chars().next().is_some_and(char::is_uppercase));
    if !is_name {
        return None;
    }
    Some((
        body,
        if names_sender {
            format!("{closing},\n{tail}")
        } else {
            last.to_string()
        },
    ))
}

/// `text` laid out as an email, when it has a greeting or a sign-off.
pub fn layout(text: &str, casing: &Casing) -> String {
    if text.contains('\n') {
        return text.to_string();
    }
    let (greeting, rest) = match split_greeting(text) {
        Some((greeting, rest)) => (Some(greeting), rest),
        None => (None, text),
    };
    let (body, sign_off) = match split_sign_off(rest) {
        Some((body, sign_off)) => (body, Some(sign_off)),
        None => (rest, None),
    };
    let mut out = String::with_capacity(text.len() + 4);
    if let Some(greeting) = greeting {
        out.push_str(greeting);
        out.push_str("\n\n");
        out.push_str(&casing.capitalise_start(body));
    } else {
        out.push_str(body);
    }
    if let Some(sign_off) = sign_off {
        out.push_str("\n\n");
        out.push_str(&sign_off);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn laid_out(text: &str) -> String {
        layout(text, &Casing::default())
    }

    #[test]
    fn greeting_body_and_sign_off_get_their_own_lines() {
        assert_eq!(
            laid_out("Hola Marta, te envío el informe. Un saludo, Daniel."),
            "Hola Marta,\n\nTe envío el informe.\n\nUn saludo,\nDaniel"
        );
        assert_eq!(
            laid_out("Hi John, the report is attached. Let me know. Best regards, Ana"),
            "Hi John,\n\nThe report is attached. Let me know.\n\nBest regards,\nAna"
        );
        assert_eq!(
            laid_out("Buenos días a todos: mañana no hay reunión."),
            "Buenos días a todos:\n\nMañana no hay reunión."
        );
    }

    #[test]
    fn either_part_is_enough() {
        assert_eq!(
            laid_out("Hola, ¿puedes mirarlo hoy?"),
            "Hola,\n\n¿Puedes mirarlo hoy?"
        );
        assert_eq!(
            laid_out("Te lo envío mañana. Un saludo."),
            "Te lo envío mañana.\n\nUn saludo."
        );
    }

    #[test]
    fn a_name_after_thanks_may_be_the_reader() {
        assert_eq!(
            laid_out("Lo reviso esta tarde. Gracias, Marta."),
            "Lo reviso esta tarde.\n\nGracias, Marta."
        );
    }

    #[test]
    fn text_that_is_no_email_part_stays() {
        for text in [
            "Te lo envío mañana.",
            "Hola Marta",
            "Un saludo.",
            "Me dijo hola, y se fue.",
            "No llegó. Gracias a Dios estaba Marta.",
            "Lo mejor está por llegar. Best of all, it is free.",
            "Hola Marta,\nya está.",
        ] {
            assert_eq!(laid_out(text), text);
        }
    }
}
