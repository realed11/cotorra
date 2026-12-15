//! What the speaker took back by saying it again.
//!
//! "El martes fui a comer. Digo, el lunes fui a comer y no tenían platos."
//! Whoever says a clause again after a word that takes it back wants the
//! second one, and the first goes. That has one right answer, so it is code:
//! the model kept both in three of four ways to write that sentence. Short
//! corrections need stronger evidence: two values of the same kind around
//! an explicit correction ("el martes, digo, el miércoles").

use std::borrow::Cow;

use super::plain::{ends_sentence, is_comma, phrase_at, words, Word, CORRECTIONS};
use crate::output_rules::numbers;

const ES_DAYS: &[&str] = &[
    "lunes",
    "martes",
    "miercoles",
    "jueves",
    "viernes",
    "sabado",
    "domingo",
];
const EN_DAYS: &[&str] = &[
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
];

pub(super) fn is_weekday(word: &str) -> bool {
    ES_DAYS.contains(&word) || EN_DAYS.contains(&word)
}

pub(super) fn contrasts(word: &str) -> bool {
    matches!(word, "si" | "yes" | "tampoco" | "either" | "no")
}

const ES_MONTHS: &[&str] = &[
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "octubre",
    "noviembre",
    "diciembre",
];
const EN_MONTHS: &[&str] = &[
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

/// The fewest words said again that make a clause.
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

/// A day can be followed by a time and *then* a new fact. Keep looking
/// after "por la tarde" or "at five" before treating it as a replacement.
fn time_qualifier(text: &str, words: &[Word], last: usize) -> Option<usize> {
    let i = last + 1;
    let word = |at: usize| words.get(at).map_or("", |w| w.folded.as_str());
    match (word(i), word(i + 1), word(i + 2)) {
        ("por" | "en" | "de", "la", "manana" | "tarde" | "noche" | "madrugada") => Some(3),
        ("a", "la" | "las", hour) if numbers::es_word(hour).is_some() => Some(3),
        ("y" | "menos", "media" | "cuarto", _) => Some(2),
        ("y" | "menos", mins, _) if numbers::es_word(mins).is_some() => Some(2),
        ("in", "the", "morning" | "afternoon" | "evening") => Some(3),
        ("morning" | "afternoon" | "evening" | "am" | "pm", _, _) => Some(1),
        ("at", "noon" | "midnight", _) => Some(2),
        ("at", hour, _) if numbers::en_word(hour).is_some() => Some(2),
        ("a" | "p", "m", _) if &text[words[i].end..words[i + 1].start] == "." => Some(2),
        (mins, _, _)
            if mins.parse::<u8>().is_ok_and(|n| n < 60)
                && &text[words[last].end..words[i].start] == ":" =>
        {
            Some(1)
        }
        _ => None,
    }
}

/// Don't splice a new clause onto an existing one ("Te lo envío el
/// lunes. Perdón, el viernes se me pasó"). At a sentence opening the
/// speaker may still be about to give the verb. Elsewhere require the
/// replacement to end there or lead into a date or time qualifier.
fn fits_sentence(text: &str, words: &[Word], first: usize, mut last: usize) -> bool {
    while let Some(next) = words.get(last + 1) {
        let between = &text[words[last].end..next.start];
        if between.contains(['.', '!', '?', ';', '\n']) {
            return true;
        }
        let after = next.folded.as_str();
        if contrasts(after) && !(after == "no" && is_comma(between)) {
            return false;
        }
        if is_comma(between.trim_end_matches(['¿', '¡']))
            || first == 0
            || ends_sentence(&text[words[first - 1].end..words[first].start])
        {
            return true;
        }
        if let Some(size) = time_qualifier(text, words, last) {
            last += size;
        } else {
            return matches!(
                after,
                "por" | "a" | "en" | "de" | "para" | "at" | "in" | "after" | "before"
            );
        }
    }
    true
}

/// A date or time said twice. Keep the original article or preposition:
/// "on Tuesday, no wait, Thursday" and "on Tuesday, sorry, on Thursday"
/// both keep "on". A month needs its preposition ("I may" isn't a date).
fn value_pair(text: &str, words: &[Word], at: usize, again: usize) -> Option<(usize, usize)> {
    let word = |i: usize| words.get(i).map(|w| w.folded.as_str());
    let old = word(at.checked_sub(1)?)?;
    let repeats = |prefix: &[&str]| {
        let Some(first) = at.checked_sub(prefix.len() + 1) else {
            return false;
        };
        [first, again].into_iter().all(|start| {
            prefix.iter().enumerate().all(|(offset, &part)| {
                let i = start + offset;
                word(i) == Some(part)
                    && words.get(i + 1).is_some_and(|next| {
                        text[words[i].end..next.start].chars().all(|c| c == ' ')
                    })
            })
        })
    };
    let (new, valid) = if is_weekday(old) {
        let repeated = ["el", "al", "on", "by", "for"]
            .iter()
            .any(|prefix| repeats(&[prefix]));
        let days = if ES_DAYS.contains(&old) {
            ES_DAYS
        } else {
            EN_DAYS
        };
        let new = again + usize::from(repeated);
        (new, days.contains(&word(new)?))
    } else if repeats(&["en"]) || repeats(&["in"]) {
        let months = if word(again) == Some("en") {
            ES_MONTHS
        } else {
            EN_MONTHS
        };
        (
            again + 1,
            months.contains(&old) && months.contains(&word(again + 1)?),
        )
    } else if repeats(&["a", "las"]) || repeats(&["a", "la"]) {
        let hour = |s: &str| numbers::es_word(s).is_some_and(|h| (1..=23).contains(&h));
        (again + 2, hour(old) && hour(word(again + 2)?))
    } else if repeats(&["at"]) {
        let hour = |s: &str| numbers::en_word(s).is_some_and(|h| (1..=12).contains(&h));
        (again + 1, hour(old) && hour(word(again + 1)?))
    } else {
        return None;
    };
    let first = at.checked_sub(1 + new - again)?;
    (valid && word(new)? != old).then_some((first, new))
}

/// In "No digo el jueves, digo el martes" both uses are the verb.
/// Removing the first date reverses the negation.
fn paired_digo(text: &str, words: &[Word], at: usize) -> bool {
    words[at].folded == "digo"
        && words[..at].windows(2).rev().any(|pair| {
            pair[0].folded == "no"
                && pair[1].folded == "digo"
                && !ends_sentence(&text[pair[0].end..words[at].start])
        })
}

fn apology(word: &str) -> bool {
    matches!(word, "perdon" | "perdona" | "disculpa" | "sorry")
}

/// Two facts, not a retraction. Keep their positions so the guard can
/// check both if another sign, such as a hesitation, still needs a model.
fn independent_values(
    text: &str,
    words: &[Word],
    at: usize,
    again: usize,
) -> Option<(usize, usize)> {
    let marker = words[at].folded.as_str();
    if let Some((first, new)) = value_pair(text, words, at, again) {
        // Explicit retractions followed by an unfamiliar qualifier
        // ("digo, el viernes temprano") are still the model's call.
        let contrast = words.get(new + 1).is_some_and(|w| contrasts(&w.folded));
        let aside = apology(marker) || matches!(marker, "actually" | "i");
        return ((contrast || aside) && !fits_sentence(text, words, first, new))
            .then_some((at - 1, new));
    }
    // "Es para Julia, perdón, para Laura ya he hecho otra cosa." An
    // apology followed by a second action is not a change of recipient.
    if !apology(marker) {
        return None;
    }
    let (old, new) = recipient_pair(text, words, at, again)?;
    let after = words.get(new + 1)?;
    let following = words.get(new + 2)?;
    let clause = match after.folded.as_str() {
        "le" | "les" | "se" | "yo" | "me" | "te" | "nos" | "no" => true,
        "i" | "we" | "you" | "she" | "he" | "they" => true,
        // "para Laura ya he hecho …", but not "para Laura ya mismo".
        "ya" => matches!(
            following.folded.as_str(),
            "he" | "ha" | "hemos" | "han" | "habia" | "le" | "les" | "se" | "lo" | "la"
        ),
        _ => false,
    };
    (clause && !ends_sentence(&text[words[new].end..following.start])).then_some((old, new))
}

pub(super) fn lost_after_apology(text: &str, before: &[String], after: &[String]) -> bool {
    if before == after || !before.iter().any(|w| apology(w)) {
        return false;
    }
    let tokens = words(text);
    (1..tokens.len()).any(|at| {
        if !apology(&tokens[at].folded) {
            return false;
        }
        let Some((old, new)) = independent_values(text, &tokens, at, at + 1) else {
            return false;
        };
        // A time can legitimately be rewritten in figures.
        [old, new].iter().any(|&i| {
            let value = &tokens[i].folded;
            numbers::es_word(value).is_none()
                && numbers::en_word(value).is_none()
                && !after.contains(value)
        })
    })
}

/// A model can turn "El lunes, no, el martes tampoco" into just "El
/// martes tampoco". The same sentence check that stops us from merging
/// two facts also stops this marker alone from calling the model.
pub(super) fn separate_facts(text: &str, words: &[Word], at: usize, again: usize) -> bool {
    if paired_digo(text, words, at) || independent_values(text, words, at, again).is_some() {
        return true;
    }
    // "Actually, I sent the invoice too" adds something to the report
    // already sent, even if the two sentences start with the same words.
    at > 0
        && words[at].folded == "actually"
        && ends_sentence(&text[words[at - 1].end..words[at].start])
        && words[again..]
            .iter()
            .any(|w| matches!(w.folded.as_str(), "too" | "also"))
}

/// A price ("cuesta cuarenta, digo, cincuenta euros") or a repeated unit
/// ("3 kilos, perdón, 4 kilos"). Never replace just the tail of a number.
fn quantity(text: &str, words: &[Word], at: usize, again: usize) -> Option<usize> {
    let word = |i: usize| words.get(i).map(|w| w.folded.as_str());
    let joined = |i: usize| {
        text[words[i].end..words[i + 1].start]
            .trim_matches(' ')
            .is_empty()
    };
    let unit = word(again + 1)?;
    let currency = matches!(unit, "euros" | "dolares" | "dollars" | "pounds");
    if !joined(again) || !(currency || matches!(unit, "kilos" | "unidades" | "units")) {
        return None;
    }
    let old = if word(at - 1) == Some(unit) {
        let i = at.checked_sub(2)?;
        if !joined(i) {
            return None;
        }
        i
    } else if currency
        && at >= 2
        && matches!(word(at - 2), Some("cuesta" | "cuestan" | "costs" | "cost"))
    {
        at - 1
    } else {
        return None;
    };
    let number = |s: &str| numbers::es_word(s).or_else(|| numbers::en_word(s));
    if old > 0 {
        let prev = word(old - 1)?;
        if !joined(old - 1)
            || prev.ends_with("cientos")
            || number(prev).is_some()
            || matches!(
                prev,
                "y" | "and" | "ciento" | "mil" | "thousand" | "hundred" | "coma" | "point"
            )
        {
            return None;
        }
    }
    (number(word(old)?)? != number(word(again)?)? && fits_sentence(text, words, old, again + 1))
        .then_some(old)
}

/// Two capitalised names with the same preposition.
fn recipient_pair(text: &str, words: &[Word], at: usize, again: usize) -> Option<(usize, usize)> {
    let prep = words.get(at.checked_sub(2)?)?;
    let old = &words[at - 1];
    let new = words.get(again + 1)?;
    let name = |w: &Word| {
        let mut chars = text[w.start..w.end].chars();
        chars.next().is_some_and(char::is_uppercase)
            && chars.as_str().chars().count() >= 2
            && chars.all(char::is_lowercase)
    };
    if !matches!(prep.folded.as_str(), "a" | "para" | "to")
        || words[again].folded != prep.folded
        || &text[prep.end..old.start] != " "
        || &text[words[again].end..new.start] != " "
        || !name(old)
        || !name(new)
        || old.folded == new.folded
    {
        return None;
    }

    Some((at - 1, again + 1))
}

/// Require a single name at the end of the phrase. A second person
/// with "también", a surname or a new clause stays intact.
fn recipient(text: &str, words: &[Word], at: usize, again: usize) -> Option<String> {
    let (old, new) = recipient_pair(text, words, at, again)?;
    let (old, new) = (&words[old], &words[new]);
    let tail = &text[new.end..];
    // Drop the comma before a coordinated action. An infinitive suffix
    // alone could also be another name ("Óscar") or adverb ("ayer").
    // "enviar a Laura, perdón, a Marta, y poner …" → "enviar a Marta y poner …".
    let rest = if matches!(tail.trim_end(), "" | "." | "!" | "?") {
        tail
    } else {
        let action = tail.strip_prefix(", y ")?.split_whitespace().next()?;
        if !matches!(
            action,
            "pon" | "poner" | "copiar" | "enviar" | "mandar" | "avisar" | "añadir" | "adjuntar"
        ) {
            return None;
        }
        &tail[1..]
    };
    Some(format!(
        "{}{}{rest}",
        &text[..old.start],
        &text[new.start..new.end]
    ))
}

/// Try the correction that starts at `at`.
fn without_at(text: &str, words: &[Word], at: usize) -> Option<String> {
    let gap = |i: usize| &text[words[i - 1].end..words[i].start];
    let no = words[at].folded == "no";
    let marker = at + usize::from(no);
    // "Actually" can add a second, similar fact. Only a preceding "no"
    // makes it decisive enough to delete the first one without the model.
    if !no && (words[at].folded == "actually" || paired_digo(text, words, at)) {
        return None;
    }
    let len = phrase_at(words, marker, CORRECTIONS).unwrap_or(0);
    if len == 0 && !no {
        return None;
    }
    let again = marker + len;
    if again >= words.len()
        || (at + 1..again).any(|i| !gap(i).chars().all(|c| matches!(c, ',' | ' ')))
    {
        return None;
    }
    let comma = is_comma(gap(at));
    let stop = gap(at).trim_matches(' ') == ".";
    let after_comma = is_comma(gap(again));
    if len > 0 && (comma || stop) && after_comma {
        if let Some(size) = restated(text, words, at, again) {
            return Some(splice(text, words, at, at - size, again));
        }
    }
    // A lower-case next chunk may have lost the stop just before "digo,".
    // A bare "no" needs both commas: "el martes, no el miércoles" stays.
    let joined = gap(at).trim_matches(' ').is_empty();
    // An explicit repair to a Spanish question can follow its closing
    // mark. Only move the mark across the final, unbroken replacement.
    let question = gap(at).trim() == "?"
        && len > 0
        && matches!(
            words[at].folded.as_str(),
            "queria" | "quiero" | "rectifico" | "digo"
        )
        && text[..words[at - 1].end]
            .rsplit_once('¿')
            .is_some_and(|(_, s)| !ends_sentence(s))
        && text[words[again].start..]
            .strip_suffix(['.', '?'])
            .is_some_and(|s| !ends_sentence(s));
    if !(comma || stop || question || (joined && len > 0)) {
        return None;
    }
    if !no && matches!(words[at].folded.as_str(), "espera" | "wait") {
        return None;
    }
    let extra = no && matches!(words[again].folded.as_str(), "mejor" | "actually");
    if !(after_comma || (no && (extra || len > 0) && gap(again).trim_matches(' ').is_empty())) {
        return None;
    }
    if extra
        && (again + 1 >= words.len() || !gap(again + 1).chars().all(|c| matches!(c, ',' | ' ')))
    {
        return None;
    }
    let again = again + usize::from(extra);
    if let Some((first, new)) = value_pair(text, words, at, again) {
        return fits_sentence(text, words, first, new)
            .then(|| splice(text, words, at, at - 1, new));
    }
    if len > 0 && (comma || stop) && after_comma {
        if comma
            && matches!(
                words[marker].folded.as_str(),
                "perdon" | "digo" | "rectifico" | "queria" | "quiero" | "i" | "sorry"
            )
        {
            if let Some(changed) = recipient(text, words, at, again) {
                return Some(changed);
            }
        }
        return quantity(text, words, at, again).map(|from| splice(text, words, at, from, again));
    }
    None
}

/// `text` without its first clause said again, when it has one.
fn without_one(text: &str) -> Option<String> {
    let words = words(text);
    (1..words.len()).find_map(|at| without_at(text, &words, at))
}

/// Replace the retracted span with the correction, preserving its opening case.
fn splice(text: &str, words: &[Word], at: usize, from: usize, again: usize) -> String {
    let from = words[from].start;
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
    if text[words[at - 1].end..words[at].start].contains('?') && shorter.ends_with('.') {
        shorter.pop();
        shorter.push('?');
    }
    shorter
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
        // "a las cuatro" is three words but still just one value. A
        // repeated preposition and article alone don't make a clause.
        // Leave that case to value_pair and its check of what comes next.
        if len == 3 && first[0].folded == "a" && matches!(first[1].folded.as_str(), "la" | "las") {
            return false;
        }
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
    fn a_retracted_weekday_or_month_keeps_the_last_value_and_the_rest() {
        for (said, meant) in [
            (
                "Quedamos el martes, no, perdón, el miércoles por la mañana.",
                "Quedamos el miércoles por la mañana.",
            ),
            (
                "Nos vemos el sábado. Perdón, el jueves en la oficina.",
                "Nos vemos el jueves en la oficina.",
            ),
            (
                "Lo revisamos el lunes. Perdón, el martes por la tarde a las cinco y media.",
                "Lo revisamos el martes por la tarde a las cinco y media.",
            ),
            (
                "Let's talk on Monday. Sorry, on Tuesday at 5:30 pm.",
                "Let's talk on Tuesday at 5:30 pm.",
            ),
            (
                "El martes, digo, el miércoles nos reunimos.",
                "El miércoles nos reunimos.",
            ),
            (
                "Sale el lunes, mejor dicho, el viernes a las siete.",
                "Sale el viernes a las siete.",
            ),
            (
                "En mayo, rectifico, en junio viajamos.",
                "En junio viajamos.",
            ),
            (
                "La entrega es el lunes, no, el martes, digo, el viernes.",
                "La entrega es el viernes.",
            ),
            ("Sale el lunes, no perdón, el martes.", "Sale el martes."),
            ("Sale el lunes no, perdón, el martes.", "Sale el martes."),
            ("Sale el lunes, no, perdón el martes.", "Sale el martes."),
            ("Sale el lunes digo, el martes.", "Sale el martes."),
            (
                "Mejor lo dejamos para el jueves, digo, el viernes, ¿te parece?",
                "Mejor lo dejamos para el viernes, ¿te parece?",
            ),
            (
                "¿Me puedes enviar el correo el martes? Quería decir, el miércoles por la mañana.",
                "¿Me puedes enviar el correo el miércoles por la mañana?",
            ),
            (
                "Nos vemos el miércoles, no, perdona, el sábado.",
                "Nos vemos el sábado.",
            ),
            (
                "Ship on Tuesday, no wait, actually Thursday, after the review.",
                "Ship on Thursday, after the review.",
            ),
            (
                "See you Monday, I mean, Tuesday at noon.",
                "See you Tuesday at noon.",
            ),
            (
                "It starts in January. Sorry, in March after all.",
                "It starts in March after all.",
            ),
        ] {
            assert_eq!(without_restated(said), meant, "{said}");
        }
    }

    #[test]
    fn a_recipient_replaces_a_recipient_only_in_the_same_position() {
        for (said, written) in [
            (
                "Envía los documentos a Laura, perdón, a Marta.",
                "Envía los documentos a Marta.",
            ),
            (
                "Envía la factura a Laura, perdón, a Marta, y pon al equipo en copia.",
                "Envía la factura a Marta y pon al equipo en copia.",
            ),
            (
                "Era para José, no, quería decir, para Inés.",
                "Era para Inés.",
            ),
            (
                "Send the report to Paula, I mean, to Maria.",
                "Send the report to Maria.",
            ),
        ] {
            assert_eq!(without_restated(said), written, "{said}");
        }
        for said in [
            "Envía el mensaje a Laura, no a Marta.",
            "Envía la propuesta a Laura, perdón, a Marta también.",
            "Escribí a Ana. Perdón, a María le escribí ayer.",
            "Envía la factura a Laura, perdón, a Marta no le toca.",
            "Entrega a Laura, perdón, de parte de Clara.",
            "Es para mañana, digo, para hoy.",
            "Escribe a Jose@example.com, perdón, a Marta.",
            "Envía la carta a Ana, perdón, a María José.",
            "Envía la carta a Ana, perdón, a María-José.",
            "Mándalo a Ana, perdón, a Ana.",
            "Díselo a Laura, perdón, a @Marta.",
            "Send it to Jack, actually, to Mike too.",
            "Fue para Laura, perdón, para Marta, y para Clara.",
            "Fue para Laura, perdón, para Marta, y Óscar también.",
            "Fue para Laura, perdón, para Marta, y ayer te lo dije.",
        ] {
            assert!(matches!(without_restated(said), Cow::Borrowed(_)), "{said}");
        }
    }

    #[test]
    fn a_retracted_quantity_has_a_unit_and_two_simple_values() {
        for (said, written) in [
            (
                "Cuesta cuarenta, digo, cincuenta euros.",
                "Cuesta cincuenta euros.",
            ),
            ("Pesaba 3 kilos, perdón, 4 kilos.", "Pesaba 4 kilos."),
            (
                "We need ten units, I mean, twenty units.",
                "We need twenty units.",
            ),
            (
                "It costs five, sorry, six dollars.",
                "It costs six dollars.",
            ),
        ] {
            assert_eq!(without_restated(said), written);
        }
    }

    #[test]
    fn keeps_an_opposition_an_apology_and_a_different_kind_of_value() {
        for said in [
            "We planned it for Tuesday. Actually, Thursday works better.",
            "We could do Thursday. I mean, Friday is fine too.",
            "Te lo envío el lunes. Perdón, el viernes se me pasó.",
            "Lo revisamos el lunes. Perdón, el martes por la tarde yo estaré fuera.",
            "Te lo envío el lunes. Perdón, el viernes a las cuatro tengo clase.",
            "We can meet on Monday. Sorry, on Friday morning I have a call.",
            "Voy a viajar en mayo. Perdón, en junio estaré fuera.",
            "Llego a las cuatro. Perdona, a las cinco tengo otra reunión.",
            "I sent the report to Maria on Friday. Actually, I sent the invoice to Maria on Friday too.",
            "Cuesta doscientos veinte euros, perdón, treinta euros.",
            "El martes no, el miércoles sí.",
            "El martes, no el miércoles, es cuando abre.",
            "El martes, no, el miércoles sí.",
            "El martes no puedo, perdón, el miércoles sí.",
            "La del lunes, digo, el miércoles.",
            "¿El martes? Perdón, el viernes no puedo.",
            "El lunes, espera, el martes viene Marta.",
            "El lunes, no, el martes tampoco.",
            "El lunes, no, el martes no puedo.",
            "No digo el jueves, digo, el martes.",
            "El lunes no, el miércoles tampoco.",
            "A la una, no, a las ocho.",
            "Espera cinco, perdón, seis personas distintas.",
            "Pesa 3 kilos, perdón, 4 libras.",
            "Cuesta ciento cuarenta, digo, cincuenta euros.",
            "Cuesta 12,40, perdón, 50 euros.",
            "Compra diez, no quince kilos de arroz.",
            "Faltan dos, digo, tres minutos para llegar.",
            "El jueves, no, el martes sí que iré.",
            "La reunión es en marzo, perdón, el jueves.",
            "El martes, perdón, no puedo ir.",
            "El martes, digo el miércoles y el jueves.",
            "No lo digo el viernes. Lo digo el sábado.",
            "La semana que viene el lunes,\nperdón, el jueves.",
            "I said Tuesday, not Wednesday.",
            "On Friday, sorry, we may need more time.",
            "I may, sorry, I might not be there.",
            "I said Tuesday, I mean, Tuesday.",
        ] {
            assert!(matches!(without_restated(said), Cow::Borrowed(_)), "{said}");
        }
    }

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
            // Two arbitrary words are still the model's call.
            "Voy con Laura, digo, con Marta por la tarde.",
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
