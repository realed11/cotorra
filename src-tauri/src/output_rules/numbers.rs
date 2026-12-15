//! Clock times and percentages in figures, as a typist writes them.
//!
//! A dictation cleaned in one pass used to come out with "a las 10:30"
//! because the speech model wrote the figures itself on a long recording;
//! cleaned in pieces, or transcribed in short chunks, it wrote "a las diez y
//! media", and the cleanup model, asked or not, leaves number words as they
//! are. So the convention is set here, the same for every cut:
//!
//! - **Clock times** are figures. Spanish: "a las diez" → "a las 10", "las
//!   diez y media" → "las 10:30", "las nueve menos cuarto" → "las 8:45", "a
//!   la una y cuarto" → "a la 1:15"; "en punto" and "de la tarde" stay as
//!   words. English: "at ten thirty" → "at 10:30", "three p.m." → "3 p.m.",
//!   "at seven" → "at 7", "ten o'clock" → "10 o'clock".
//! - **Percentages** are figures: "diez por ciento" → "10 %" (the Spanish
//!   norm keeps a space), "twenty percent" → "20%".
//! - **Everything else stays as it was said or transcribed** ("tres cosas",
//!   "cinco segundos"): a count is right in words or in figures, and only
//!   context can say which.
//!
//! A number word is read as an hour only where a time is meant: after a
//! preposition that introduces one ("a las", "desde las", "at", "until"),
//! and not when a plural noun follows ("a las tres personas", "de las tres
//! opciones"). "de las" and "entre las" need more ("de las diez a las doce",
//! "de las tres y media"), since "de las tres" is as often "of the three".

use crate::cleanup::guard::fold_char;

/// A word of the text and where it is.
#[derive(Clone, Copy, Debug)]
struct Word<'a> {
    text: &'a str,
    start: usize,
    end: usize,
}

impl Word<'_> {
    fn folded(&self) -> String {
        self.text.chars().flat_map(fold_char).collect()
    }
}

/// The words of `text`: runs of letters and digits, with an apostrophe
/// inside one ("o'clock") kept.
fn words(text: &str) -> Vec<Word<'_>> {
    let mut found = Vec::new();
    let mut start = None;
    let mut chars = text.char_indices().peekable();
    while let Some((index, c)) = chars.next() {
        let inside = c.is_alphanumeric()
            || (matches!(c, '\'' | '’')
                && start.is_some()
                && chars.peek().is_some_and(|&(_, next)| next.is_alphabetic()));
        match (inside, start) {
            (true, None) => start = Some(index),
            (false, Some(from)) => {
                found.push(Word {
                    text: &text[from..index],
                    start: from,
                    end: index,
                });
                start = None;
            }
            _ => {}
        }
    }
    if let Some(from) = start {
        found.push(Word {
            text: &text[from..],
            start: from,
            end: text.len(),
        });
    }
    found
}

/// Whether only spaces (or, with `hyphen`, one hyphen) separate two words.
fn joined(text: &str, a: &Word, b: &Word, hyphen: bool) -> bool {
    let between = &text[a.end..b.start];
    between.chars().all(char::is_whitespace) && !between.is_empty() || (hyphen && between == "-")
}

const ES_UNITS: &[&str] = &[
    "cero",
    "uno",
    "dos",
    "tres",
    "cuatro",
    "cinco",
    "seis",
    "siete",
    "ocho",
    "nueve",
    "diez",
    "once",
    "doce",
    "trece",
    "catorce",
    "quince",
    "dieciseis",
    "diecisiete",
    "dieciocho",
    "diecinueve",
    "veinte",
    "veintiuno",
    "veintidos",
    "veintitres",
    "veinticuatro",
    "veinticinco",
    "veintiseis",
    "veintisiete",
    "veintiocho",
    "veintinueve",
];

const ES_TENS: &[(&str, u32)] = &[
    ("treinta", 30),
    ("cuarenta", 40),
    ("cincuenta", 50),
    ("sesenta", 60),
    ("setenta", 70),
    ("ochenta", 80),
    ("noventa", 90),
    ("cien", 100),
];

const EN_UNITS: &[&str] = &[
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];

const EN_TENS: &[(&str, u32)] = &[
    ("twenty", 20),
    ("thirty", 30),
    ("forty", 40),
    ("fifty", 50),
    ("sixty", 60),
    ("seventy", 70),
    ("eighty", 80),
    ("ninety", 90),
    ("hundred", 100),
];

/// The value of one Spanish number word, or of digits.
pub(crate) fn es_word(word: &str) -> Option<u32> {
    if word.chars().all(|c| c.is_ascii_digit()) {
        return word.parse().ok();
    }
    match word {
        "un" | "una" | "veintiun" | "veintiuna" => {
            return Some(if word.starts_with("veinti") { 21 } else { 1 })
        }
        _ => {}
    }
    ES_UNITS
        .iter()
        .position(|unit| *unit == word)
        .map(|value| value as u32)
        .or_else(|| {
            ES_TENS
                .iter()
                .find(|(name, _)| *name == word)
                .map(|(_, value)| *value)
        })
}

/// A Spanish number at `words[i]`: its value and how many words it takes
/// ("treinta y cinco" is three).
fn es_number(text: &str, words: &[Word], i: usize) -> Option<(u32, usize)> {
    let first = es_word(&words.get(i)?.folded())?;
    let is_tens = (30..=90).contains(&first) && first % 10 == 0;
    if is_tens {
        if let (Some(y), Some(unit)) = (words.get(i + 1), words.get(i + 2)) {
            let unit_value = es_word(&unit.folded()).filter(|value| (1..=9).contains(value));
            if y.folded() == "y"
                && joined(text, &words[i], y, false)
                && joined(text, y, unit, false)
            {
                if let Some(unit_value) = unit_value {
                    return Some((first + unit_value, 3));
                }
            }
        }
    }
    Some((first, 1))
}

pub(crate) fn en_word(word: &str) -> Option<u32> {
    if word.chars().all(|c| c.is_ascii_digit()) {
        return word.parse().ok();
    }
    EN_UNITS
        .iter()
        .position(|unit| *unit == word)
        .map(|value| value as u32)
        .or_else(|| {
            EN_TENS
                .iter()
                .find(|(name, _)| *name == word)
                .map(|(_, value)| *value)
        })
}

/// An English number at `words[i]` ("forty-five", "forty five", "a
/// hundred"): its value and how many words it takes.
fn en_number(text: &str, words: &[Word], i: usize) -> Option<(u32, usize)> {
    let word = words.get(i)?.folded();
    if (word == "a" || word == "one")
        && words
            .get(i + 1)
            .is_some_and(|next| next.folded() == "hundred" && joined(text, &words[i], next, false))
    {
        return Some((100, 2));
    }
    let first = en_word(&word).filter(|value| *value != 100)?;
    if (20..=90).contains(&first) && first % 10 == 0 {
        if let Some(unit) = words.get(i + 1) {
            if let Some(unit_value) =
                en_word(&unit.folded()).filter(|value| (1..=9).contains(value))
            {
                if joined(text, &words[i], unit, true) {
                    return Some((first + unit_value, 2));
                }
            }
        }
    }
    Some((first, 1))
}

/// One change to make: the bytes `start..end` become `with`.
struct Edit {
    start: usize,
    end: usize,
    with: String,
}

fn apply(text: &str, mut edits: Vec<Edit>) -> String {
    edits.sort_by_key(|edit| edit.start);
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for edit in edits {
        if edit.start < at {
            continue;
        }
        out.push_str(&text[at..edit.start]);
        out.push_str(&edit.with);
        at = edit.end;
    }
    out.push_str(&text[at..]);
    out
}

fn clock(hour: u32, minutes: Option<u32>) -> String {
    match minutes {
        Some(minutes) => format!("{hour}:{minutes:02}"),
        None => hour.to_string(),
    }
}

/// Words before "las" that make what follows a time.
const ES_TIME_PREPOSITIONS: &[&str] = &[
    "a", "desde", "hasta", "sobre", "hacia", "para", "son", "es", "eran", "era", "tras",
];

/// Words before "las" after which a number is as often a count: a time
/// there needs minutes, a part of the day, or a range ("de las diez a las
/// doce").
const ES_PARTITIVE_PREPOSITIONS: &[&str] = &["de", "entre"];

/// Words ending in -as or -es that may follow a time without being the noun
/// it counts.
const ES_NOT_NOUNS: &[&str] = &[
    "es", "pues", "despues", "antes", "entonces", "mientras", "mas", "menos", "les", "nos", "vas",
    "estas", "tienes", "puedes", "quieres", "sales", "llegas", "vienes", "vienen", "salimos",
];

fn es_plural_noun(word: &str) -> bool {
    word.chars().count() > 3
        && (word.ends_with("as") || word.ends_with("es"))
        && !ES_NOT_NOUNS.contains(&word)
}

const ES_DAY_PARTS: &[&str] = &["manana", "tarde", "noche", "madrugada", "mediodia"];

/// What follows an hour in Spanish: minutes, and whether a time-only phrase
/// ("en punto", "de la tarde") follows. Returns the minutes, the hour to
/// write (one less for "menos cuarto"), the index after the minutes, and
/// whether a time phrase follows.
fn es_minutes(
    text: &str,
    words: &[Word],
    hour: u32,
    after: usize,
) -> (Option<u32>, u32, usize, bool) {
    let folded = |i: usize| words.get(i).map(Word::folded);
    let next_joined = |i: usize| {
        i > 0
            && words
                .get(i)
                .is_some_and(|w| joined(text, &words[i - 1], w, false))
    };
    let mut minutes = None;
    let mut hour = hour;
    let mut end = after;
    match folded(after).as_deref() {
        Some("y") if next_joined(after) && next_joined(after + 1) => {
            match folded(after + 1).as_deref() {
                Some("media") => (minutes, end) = (Some(30), after + 2),
                Some("cuarto") => (minutes, end) = (Some(15), after + 2),
                _ => {
                    if let Some((value, taken)) = es_number(text, words, after + 1) {
                        // "a las tres y dos personas" is not 3:02.
                        let noun = folded(after + 1 + taken).is_some_and(|w| es_plural_noun(&w));
                        if (1..=59).contains(&value) && !noun {
                            (minutes, end) = (Some(value), after + 1 + taken);
                        }
                    }
                }
            }
        }
        Some("menos") if next_joined(after) && next_joined(after + 1) => {
            let value = match folded(after + 1).as_deref() {
                Some("cuarto") => Some((15, 1)),
                _ => {
                    es_number(text, words, after + 1).filter(|(value, _)| (1..=30).contains(value))
                }
            };
            if let Some((value, taken)) = value {
                hour = if hour == 1 { 12 } else { hour - 1 };
                (minutes, end) = (Some(60 - value), after + 1 + taken);
            }
        }
        _ => {}
    }
    let tail = match (folded(end).as_deref(), folded(end + 1), folded(end + 2)) {
        (Some("en"), Some(punto), _) if punto == "punto" => true,
        (Some("de"), Some(la), Some(part))
            if la == "la" && ES_DAY_PARTS.contains(&part.as_str()) =>
        {
            true
        }
        (Some("del"), Some(part), _) if ES_DAY_PARTS.contains(&part.as_str()) => true,
        _ => false,
    };
    (minutes, hour, end, tail)
}

fn spanish_times(text: &str, words: &[Word], edits: &mut Vec<Edit>) {
    for i in 1..words.len() {
        let article = words[i].folded();
        if article != "las" && article != "la" {
            continue;
        }
        let preposition = words[i - 1].folded();
        let direct = ES_TIME_PREPOSITIONS.contains(&preposition.as_str());
        let partitive = ES_PARTITIVE_PREPOSITIONS.contains(&preposition.as_str());
        if !(direct || partitive) || !joined(text, &words[i - 1], &words[i], false) {
            continue;
        }
        let Some(hour_word) = words.get(i + 1) else {
            continue;
        };
        if !joined(text, &words[i], hour_word, false) {
            continue;
        }
        let Some((hour, 1)) = es_number(text, words, i + 1) else {
            continue;
        };
        // "la una", "las dos" … "las doce".
        let fits = if article == "la" {
            hour == 1
        } else {
            (2..=24).contains(&hour)
        };
        if !fits {
            continue;
        }
        let (minutes, written_hour, end, tail) = es_minutes(text, words, hour, i + 2);
        let next = words.get(end);
        let next_folded = next.map(Word::folded);
        // A plural noun after the number makes it a count.
        let attached = next.is_some_and(|w| joined(text, &words[end - 1], w, false));
        if minutes.is_none() && attached && next_folded.as_deref().is_some_and(es_plural_noun) {
            continue;
        }
        if article == "la"
            && minutes.is_none()
            && !tail
            && attached
            && !next_folded
                .as_deref()
                .is_some_and(|w| ["y", "o", "a", "hasta", "que", "en", "para"].contains(&w))
        {
            // "a la una persona".
            continue;
        }
        if partitive && minutes.is_none() && !tail {
            // "de las diez a las doce".
            let range = matches!(next_folded.as_deref(), Some("a" | "y" | "hasta"))
                && words
                    .get(end + 1)
                    .is_some_and(|w| matches!(w.folded().as_str(), "las" | "la"));
            if !range {
                continue;
            }
        }
        if hour_word.text.chars().all(|c| c.is_ascii_digit()) && minutes.is_none() {
            continue;
        }
        edits.push(Edit {
            start: hour_word.start,
            end: words[end - 1].end,
            with: clock(written_hour, minutes),
        });
    }
}

/// Words before an hour that make it a time in English.
const EN_TIME_PREPOSITIONS: &[&str] = &[
    "at", "by", "until", "till", "from", "to", "around", "before", "after", "about",
];

/// Prepositions after which an hour alone, with nothing after it, is a time
/// ("see you at seven."), unlike "divide it by two."
const EN_BARE_HOUR_PREPOSITIONS: &[&str] = &["at", "until", "till", "around"];

/// Words that may follow a bare hour ("at seven tomorrow").
const EN_AFTER_BARE_HOUR: &[&str] = &[
    "tomorrow", "today", "tonight", "sharp", "on", "this", "next", "in", "then", "instead",
    "every", "and", "or", "so", "but",
];

/// "a.m.", "p.m.", "am", "pm" (any case) right after `end`: how long it is.
fn ampm_after(text: &str, end: usize) -> Option<(usize, usize)> {
    let rest = &text[end..];
    let spaces = rest.len() - rest.trim_start().len();
    if spaces == 0 {
        return None;
    }
    let after = &rest[spaces..];
    let lower = after.to_ascii_lowercase();
    for mark in ["a.m.", "p.m.", "a.m", "p.m", "am", "pm"] {
        if lower.starts_with(mark) {
            let next = after[mark.len()..].chars().next();
            if !next.is_some_and(char::is_alphanumeric) {
                return Some((end + spaces, end + spaces + mark.len()));
            }
        }
    }
    None
}

fn english_times(text: &str, words: &[Word], edits: &mut Vec<Edit>) {
    let mut i = 0;
    while i < words.len() {
        let preposition = i
            .checked_sub(1)
            .map(|p| words[p].folded())
            .filter(|_| i > 0 && joined(text, &words[i - 1], &words[i], false));
        let Some((hour, 1)) = en_number(text, words, i) else {
            i += 1;
            continue;
        };
        if !(1..=12).contains(&hour) || words[i].text.chars().all(|c| c.is_ascii_digit()) {
            i += 1;
            continue;
        }
        let mut end = i + 1;
        let mut minutes = None;
        let mut oclock = false;
        if let Some(next) = words.get(end) {
            let folded = next.folded();
            if joined(text, &words[i], next, false) {
                if folded == "o'clock" || folded == "o’clock" {
                    oclock = true;
                } else if folded == "oh" {
                    if let Some((value, 1)) =
                        en_number(text, words, end + 1).filter(|(value, _)| (1..=9).contains(value))
                    {
                        if joined(text, next, &words[end + 1], false) {
                            minutes = Some(value);
                            end += 2;
                        }
                    }
                } else if let Some((value, taken)) = en_number(text, words, end) {
                    if (10..=59).contains(&value) {
                        minutes = Some(value);
                        end += taken;
                    }
                }
            }
        }
        let ampm = ampm_after(text, words[end - 1].end);
        let after_time_word = preposition
            .as_deref()
            .is_some_and(|p| EN_TIME_PREPOSITIONS.contains(&p));
        let time = if ampm.is_some() || oclock {
            true
        } else if minutes.is_some() {
            after_time_word
        } else {
            let bare = preposition
                .as_deref()
                .is_some_and(|p| EN_BARE_HOUR_PREPOSITIONS.contains(&p));
            let rest = &text[words[end - 1].end..];
            let next_char = rest.trim_start().chars().next();
            let ends_here = next_char.is_none_or(|c| !c.is_alphanumeric());
            let follower_ok = words.get(end).is_some_and(|w| {
                joined(text, &words[end - 1], w, false)
                    && EN_AFTER_BARE_HOUR.contains(&w.folded().as_str())
            });
            bare && (ends_here || follower_ok)
        };
        if time {
            edits.push(Edit {
                start: words[i].start,
                end: words[end - 1].end,
                with: clock(hour, minutes),
            });
        }
        i = end;
    }
}

fn percentages(text: &str, words: &[Word], edits: &mut Vec<Edit>) {
    let mut i = 0;
    while i < words.len() {
        let mut matched = None;
        if let Some((value, taken)) = es_number(text, words, i) {
            let por = words.get(i + taken);
            let ciento = words.get(i + taken + 1);
            if let (Some(por), Some(ciento)) = (por, ciento) {
                if por.folded() == "por"
                    && ciento.folded() == "ciento"
                    && joined(text, &words[i + taken - 1], por, false)
                    && joined(text, por, ciento, false)
                {
                    matched = Some((value, i + taken + 2, " %"));
                }
            }
        }
        if matched.is_none() {
            if let Some((value, taken)) = en_number(text, words, i) {
                let next = words.get(i + taken);
                if let Some(next) = next.filter(|next| {
                    joined(text, &words[i + taken - 1], next, false) && next.folded() == "percent"
                }) {
                    let _ = next;
                    matched = Some((value, i + taken + 1, "%"));
                }
            }
        }
        match matched {
            Some((value, end, sign)) if value <= 100 => {
                edits.push(Edit {
                    start: words[i].start,
                    end: words[end - 1].end,
                    with: format!("{value}{sign}"),
                });
                i = end;
            }
            _ => i += 1,
        }
    }
}

/// `text` with its clock times and percentages in figures. `language` is the
/// dictation's code; without one, both languages' rules run, since their
/// words do not overlap.
pub fn in_figures(text: &str, language: Option<&str>) -> String {
    let primary = language
        .and_then(|code| code.split(['-', '_']).next())
        .map(str::to_ascii_lowercase);
    let spanish = primary.as_deref().is_none_or(|code| code == "es");
    let english = primary.as_deref().is_none_or(|code| code == "en");
    if !spanish && !english {
        return text.to_string();
    }
    let words = words(text);
    let mut edits = Vec::new();
    if spanish {
        spanish_times(text, &words, &mut edits);
    }
    if english {
        english_times(text, &words, &mut edits);
    }
    percentages(text, &words, &mut edits);
    apply(text, edits)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn es(text: &str) -> String {
        in_figures(text, Some("es"))
    }

    fn en(text: &str) -> String {
        in_figures(text, Some("en"))
    }

    #[test]
    fn spanish_clock_times_become_figures() {
        assert_eq!(es("Nos vemos a las diez."), "Nos vemos a las 10.");
        assert_eq!(
            es("La reunión es a las diez y media en la sala."),
            "La reunión es a las 10:30 en la sala."
        );
        assert_eq!(
            es("Quedamos a las nueve menos cuarto."),
            "Quedamos a las 8:45."
        );
        assert_eq!(es("Llego a la una y cuarto."), "Llego a la 1:15.");
        assert_eq!(es("Abre desde las ocho y veinte."), "Abre desde las 8:20.");
        assert_eq!(
            es("Te llamo a las seis de la tarde."),
            "Te llamo a las 6 de la tarde."
        );
        assert_eq!(es("Son las doce en punto."), "Son las 12 en punto.");
        assert_eq!(
            es("Cerramos a las tres, así que organizaos."),
            "Cerramos a las 3, así que organizaos."
        );
        assert_eq!(
            es("Estaré en la oficina desde las nueve."),
            "Estaré en la oficina desde las 9."
        );
        assert_eq!(es("A las diez nos vemos."), "A las 10 nos vemos.");
        assert_eq!(es("Es a las 10 y media."), "Es a las 10:30.");
        assert_eq!(
            es("Abierto de las diez a las dos."),
            "Abierto de las 10 a las 2."
        );
        assert_eq!(
            es("Llegamos a las once y treinta y cinco."),
            "Llegamos a las 11:35."
        );
    }

    #[test]
    fn spanish_counts_stay_as_they_were_said() {
        for text in [
            "De las tres opciones, la segunda es la más barata.",
            "Vinieron a las tres personas que invitamos.",
            "De las dos, prefiero la primera.",
            "Las dos son buenas.",
            "Hay que hacer tres cosas.",
            "Tarda más de cinco segundos.",
            "Le di la una a Marta y la otra a Luis.",
            "Entre las tres sumaban cien años.",
            "Fue a la una persona que quedaba.",
        ] {
            assert_eq!(es(text), text, "{text}");
        }
        assert_eq!(
            es("A las tres y dos personas más."),
            "A las 3 y dos personas más."
        );
    }

    #[test]
    fn english_clock_times_become_figures() {
        assert_eq!(
            en("The call is at ten thirty tomorrow."),
            "The call is at 10:30 tomorrow."
        );
        assert_eq!(en("The demo is at three p.m."), "The demo is at 3 p.m.");
        assert_eq!(en("Doors open at seven."), "Doors open at 7.");
        assert_eq!(en("Wake me at six forty-five AM."), "Wake me at 6:45 AM.");
        assert_eq!(en("It starts at nine oh five."), "It starts at 9:05.");
        assert_eq!(
            en("See you around ten o'clock."),
            "See you around 10 o'clock."
        );
        assert_eq!(
            en("Open until eleven, then closed."),
            "Open until 11, then closed."
        );
        assert_eq!(en("From two to four p.m."), "From two to 4 p.m.");
    }

    #[test]
    fn english_counts_stay_as_they_were_said() {
        for text in [
            "At one point we stopped.",
            "Divide it by two.",
            "I went to two meetings.",
            "We need three things.",
            "Ten thirty-year-olds came.",
            "He is the one.",
            "Amazon is at one hundred dollars.",
        ] {
            assert_eq!(en(text), text, "{text}");
        }
    }

    #[test]
    fn percentages_become_figures() {
        assert_eq!(
            es("Un diez por ciento de descuento."),
            "Un 10 % de descuento."
        );
        assert_eq!(es("Sube un treinta y cinco por ciento."), "Sube un 35 %.");
        assert_eq!(en("It went up by twenty percent."), "It went up by 20%.");
        assert_eq!(en("About seventy five percent done."), "About 75% done.");
        assert_eq!(en("A hundred percent sure."), "100% sure.");
        assert_eq!(es("Cien por cien seguro."), "Cien por cien seguro.");
    }

    #[test]
    fn other_languages_are_left_alone() {
        let text = "Rendez-vous à dix heures.";
        assert_eq!(in_figures(text, Some("fr")), text);
        // Without a language both run.
        assert_eq!(in_figures("a las diez y media", None), "a las 10:30");
    }
}
