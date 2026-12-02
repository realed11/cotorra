//! What the speaker took back by saying it again.
//!
//! "El martes fui a comer. Digo, el lunes fui a comer y no tenían platos."
//! Whoever says a clause again after a word that takes it back wants the
//! second one, and the first goes. That has one right answer, so it is code:
//! the model kept both in three of four ways to write that sentence, and
//! naming "digo" in its prompt broke the short take-backs it does get right
//! ("el martes, digo, el miércoles"), which stay its call.

use std::borrow::Cow;

use super::plain::{ends_sentence, is_comma, phrase_at, words, Word};

/// What takes back the words before it, set off from them by a comma or a
/// stop and from what follows by a comma. Folded, as [`words`] gives them.
const TAKE_BACKS: &[&str] = &[
    "digo",
    "perdon",
    "mejor dicho",
    "quiero decir",
    "queria decir",
    "rectifico",
    "espera",
    "i mean",
    "sorry",
    "wait",
    "no wait",
    "scratch that",
    "or rather",
];

/// The fewest words said again that make a clause: two are a phrase the
/// model weighs ("el martes, digo, el miércoles").
const MIN_RESTATED: usize = 3;

/// The most words compared. A longer clause said twice was read aloud.
const MAX_RESTATED: usize = 14;

/// How many words of a clause said again may differ: the one the speaker
/// corrected, or two in a long clause.
fn may_differ(words: usize) -> usize {
    if words <= 5 {
        1
    } else {
        2
    }
}

/// `text` without the clauses the speaker said again after taking them
/// back, and without the words that took them back.
pub fn without_restated(text: &str) -> Cow<'_, str> {
    let mut said = Cow::Borrowed(text);
    // One pass for each take-back; a dictation holds a few at most.
    for _ in 0..8 {
        match without_one(&said) {
            Some(shorter) => said = Cow::Owned(shorter),
            None => break,
        }
    }
    said
}

/// `text` without its first clause said again, when it has one.
fn without_one(text: &str) -> Option<String> {
    let words = words(text);
    let gap = |i: usize| &text[words[i - 1].end..words[i].start];
    for at in 1..words.len() {
        let Some(len) = phrase_at(&words, at, TAKE_BACKS) else {
            continue;
        };
        let again = at + len;
        let set_off = (is_comma(gap(at)) || ends_sentence(gap(at)))
            && again < words.len()
            && is_comma(gap(again));
        if !set_off {
            continue;
        }
        // "..., no, perdón, ...": the "no" is part of the take-back.
        let no_before = at >= 2
            && words[at - 1].folded == "no"
            && is_comma(gap(at))
            && (is_comma(gap(at - 1)) || ends_sentence(gap(at - 1)));
        let taken_back = if no_before { at - 1 } else { at };
        let Some(restated) = restated(text, &words, taken_back, again) else {
            continue;
        };
        let from = words[taken_back - restated].start;
        let kept = &text[words[again].start..];
        let mut shorter = String::with_capacity(text.len());
        shorter.push_str(&text[..from]);
        // The clause said again takes the place, and the capital, of the
        // first.
        let mut letters = kept.chars();
        match letters.next() {
            Some(first) if text[from..].starts_with(char::is_uppercase) => {
                shorter.extend(first.to_uppercase());
                shorter.push_str(letters.as_str());
            }
            _ => shorter.push_str(kept),
        }
        return Some(shorter);
    }
    None
}

/// How many of the words that end at `taken_back` are said again from
/// `again` on: the longest run, within one sentence on each side, that
/// differs in no more words than [`may_differ`] allows.
fn restated(text: &str, words: &[Word], taken_back: usize, again: usize) -> Option<usize> {
    let one_sentence = |run: &[Word]| {
        run.windows(2)
            .all(|pair| !ends_sentence(&text[pair[0].end..pair[1].start]))
    };
    let longest = taken_back.min(words.len() - again).min(MAX_RESTATED);
    (MIN_RESTATED..=longest).rev().find(|&len| {
        let first = &words[taken_back - len..taken_back];
        let second = &words[again..again + len];
        let differ = first
            .iter()
            .zip(second)
            .filter(|(a, b)| a.folded != b.folded)
            .count();
        differ <= may_differ(len) && one_sentence(first) && one_sentence(second)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clause_said_again_after_a_take_back_replaces_the_first() {
        for (said, meant) in [
            (
                "Hola, ¿qué tal? El martes fui a comer. digo, el lunes fui a comer y no tenían platos.",
                "Hola, ¿qué tal? El lunes fui a comer y no tenían platos.",
            ),
            (
                "El martes fui a comer, digo, el lunes fui a comer y no tenían platos.",
                "El lunes fui a comer y no tenían platos.",
            ),
            (
                "El martes fui a comer. Digo, el lunes fui a comer y no tenían platos.",
                "El lunes fui a comer y no tenían platos.",
            ),
            (
                "La reunión es el jueves a las diez, no, perdón, el jueves a las once.",
                "La reunión es el jueves a las once.",
            ),
            (
                "Quedamos mañana en la plaza mayor, mejor dicho, en la plaza nueva a las ocho.",
                "Quedamos mañana en la plaza nueva a las ocho.",
            ),
            (
                "The meeting is on Tuesday at ten. I mean, on Wednesday at ten.",
                "The meeting is on Wednesday at ten.",
            ),
            (
                "Send the report to Carl today. Sorry, send the report to Lucy today.",
                "Send the report to Lucy today.",
            ),
            // Two in one dictation.
            (
                "Compra dos kilos de tomates, digo, tres kilos de tomates. Y paga con la tarjeta azul, perdón, con la tarjeta roja.",
                "Compra tres kilos de tomates. Y paga con la tarjeta roja.",
            ),
        ] {
            assert_eq!(without_restated(said), meant, "{said}");
        }
    }

    #[test]
    fn what_was_not_said_again_is_left_as_it_was() {
        for text in [
            // Two words are the model's call.
            "Quedamos el martes, digo, el miércoles por la tarde.",
            // The verb, not a take-back.
            "Eso es lo que digo, eso es lo que pienso.",
            "Yo digo que lo dejemos para mañana y ya está.",
            "I mean it, you do not have to come tomorrow.",
            // Something else follows the take-back.
            "No llego a la reunión, perdón, se me ha hecho tarde.",
            "Espera, que lo miro y te digo algo.",
            // A sentence that only starts alike is another sentence.
            "El lunes fui a comer. El martes fui a cenar.",
            "Mañana tengo reunión con el equipo de producto a las diez.",
            "",
        ] {
            assert!(matches!(without_restated(text), Cow::Borrowed(_)), "{text}");
        }
    }
}
