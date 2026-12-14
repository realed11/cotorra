//! Fillers that open a sentence: "Bueno, a ver, te cuento…", "Pues nada,
//! eso es todo", "So, um, I talked to them".
//!
//! The cleanup model removes fillers inside a sentence but keeps many that
//! open one, and more of them once a dictation is cleaned in pieces of a few
//! sentences: a piece that starts with "Pues," keeps it. Asked in the prompt
//! and shown in an example, the small model still kept half of them and got
//! worse elsewhere (see the issue on Rumbo), so they go here, after it.
//!
//! The rule: at the start of the text, of a sentence (after `.`, `?`, `!`,
//! `…`) or of a line, a run of the openers below is removed, and the next
//! word takes the capital the first opener had. Hesitation sounds ("eh",
//! "um") go with or without a comma; discourse words ("bueno", "pues", "a
//! ver", "so") only when a comma follows them, since "Bueno es saberlo" or
//! "So far" mean something, except "pues", which opens a sentence as a
//! filler with or without one ("Pues lo que quiero es…"). An opener that is
//! the whole sentence ("Bueno." or "Pues nada.") stays: it is what was said.
//!
//! Which sounds depends on the dictation's language, because one language's
//! sound is another's word ([`own_sounds`]). Taken out of every text alike,
//! "um" and "er" cost a Portuguese speaker the first word of "Um amigo meu
//! chega amanhã" and a German one that of "Er kommt morgen".

/// Hesitation sounds that are a word in no language: removed whatever the
/// dictation's language, and when it is not known.
const SOUNDS: &[&str] = &["eh", "ehm", "mm", "mmm", "hm", "hmm", "uh", "uhm", "erm"];

/// The sounds a language hesitates with that are a word in some other: "um"
/// opens a Portuguese sentence as "a" and a German one as "at", "em" is
/// Portuguese for "in", "er" German for "he", "hum" an English verb and
/// "heu" a Catalan one. Spanish and English share theirs, as before there
/// were lists by language: neither has a word among the other's sounds. A
/// language without a list here keeps to [`SOUNDS`], and so does a dictation
/// whose language is not known.
fn own_sounds(language: Option<&str>) -> &'static [&'static str] {
    match language.and_then(|code| code.split(['-', '_']).next()) {
        Some("es" | "en") => &["em", "um", "er"],
        Some("pt") => &["hum", "hã", "ahn"],
        Some("fr") => &["euh", "heu", "hum"],
        Some("de") => &["äh", "ähm", "öhm"],
        _ => &[],
    }
}

/// The hesitation sounds of a dictation in `language`, which are never words
/// of their own there.
fn sounds(language: Option<&str>) -> impl Iterator<Item = &'static str> {
    SOUNDS.iter().chain(own_sounds(language)).copied()
}

/// Discourse words that open a sentence as a filler with or without a comma
/// after them.
const WITHOUT_COMMA: &[&str] = &["pues"];

/// Openers removed only when a comma follows them: "Este, no sé" has a
/// filler, "Este coche" does not.
const WITH_COMMA: &[&str] = &[
    "pues nada",
    "pues bueno",
    "bueno pues",
    "y bueno",
    "o sea",
    "a ver",
    "bueno",
    "este",
    "so um",
    "so uh",
    "you know",
    "so",
    "like",
    "basically",
];

/// Whether `word` is a sound of hesitating in a dictation in `language`.
pub fn is_sound(word: &str, language: Option<&str>) -> bool {
    let word = word.to_lowercase();
    sounds(language).any(|sound| sound == word)
}

/// What may open a sentence of a dictation in `language` without being part
/// of it: its hesitation sounds and the discourse words.
fn openers(language: Option<&str>) -> impl Iterator<Item = &'static str> {
    sounds(language)
        .chain(WITH_COMMA.iter().copied())
        .chain(WITHOUT_COMMA.iter().copied())
}

/// How many bytes `phrase`, which is in lower case, takes at the start of
/// `text` in whatever case: "Ähm" is "ähm".
fn starts_with(text: &str, phrase: &str) -> Option<usize> {
    let mut letters = text.char_indices();
    for expected in phrase.chars() {
        let (_, letter) = letters.next()?;
        if !letter.to_lowercase().eq(std::iter::once(expected)) {
            return None;
        }
    }
    Some(letters.next().map_or(text.len(), |(at, _)| at))
}

/// The opener at the start of `text`, if any: how many bytes it takes,
/// with the comma and spaces after it.
fn opener(text: &str, language: Option<&str>) -> Option<usize> {
    let mut best: Option<usize> = None;
    for phrase in openers(language) {
        let Some(len) = starts_with(text, phrase) else {
            continue;
        };
        let rest = &text[len..];
        // "Pues nada." is a sentence; "Pues nada, …" is the longer opener.
        let nada = rest
            .trim_start()
            .get(..4)
            .is_some_and(|word| word.eq_ignore_ascii_case("nada"));
        if phrase == "pues" && nada {
            continue;
        }
        if rest.starts_with(char::is_alphanumeric) {
            // "Este" in "Esteban", "so" in "sofá".
            continue;
        }
        let comma = rest.starts_with(',');
        if WITH_COMMA.contains(&phrase) && !comma {
            continue;
        }
        if !comma && !rest.starts_with(char::is_whitespace) {
            continue;
        }
        let skipped = rest.len() - rest.trim_start_matches([',', ' ']).len();
        let len = len + skipped;
        if best.is_none_or(|best| len > best) {
            best = Some(len);
        }
    }
    best
}

/// The start of `text` with its openers removed: how many bytes go.
fn openers_len(text: &str, language: Option<&str>) -> usize {
    let mut at = 0;
    while let Some(len) = opener(&text[at..], language) {
        at += len;
    }
    at
}

/// Removes the openers at `start` of `text` into `out`. Returns where the
/// text continues.
fn strip_at(text: &str, start: usize, out: &mut String, language: Option<&str>) -> usize {
    let removed = openers_len(&text[start..], language);
    if removed == 0 {
        return start;
    }
    let rest = &text[start + removed..];
    // Nothing left of the sentence but its end: the opener was all of it.
    let sentence_has_words = rest
        .split(['.', '?', '!', '…', '\n'])
        .next()
        .is_some_and(|sentence| sentence.chars().any(char::is_alphanumeric));
    if !sentence_has_words {
        return start;
    }
    let capital = text[start..].chars().next().is_some_and(char::is_uppercase);
    let mut chars = rest.chars();
    if let Some(first) = chars.next() {
        if capital {
            out.extend(first.to_uppercase());
        } else {
            out.push(first);
        }
        return start + removed + first.len_utf8();
    }
    start + removed
}

/// What a sentence opens with when it greets or answers before it says
/// anything: the comma after these words is theirs, not the hesitation's.
const ADDRESSES: &[&str] = &[
    "hola", "buenas", "buenos", "oye", "mira", "sí", "no", "vale", "claro", "gracias", "perfecto",
    "hi", "hello", "hey", "yes", "yeah", "ok", "okay", "thanks", "sure",
];

/// How long a greeting or an answer is at most, in words: "Buenos días
/// Marta". A longer start is a clause that the sentence carries on.
const ADDRESS_WORDS: usize = 3;

/// Whether `lead`, a sentence up to a hesitation, is a greeting or an answer
/// that the rest does not carry on: "Hola, Marta", "Hi Marta", "Sí,
/// perfecto".
fn is_address(lead: &str) -> bool {
    let mut words = lead
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty());
    let first = words.next().map(str::to_lowercase).unwrap_or_default();
    ADDRESSES.contains(&first.as_str()) && words.count() < ADDRESS_WORDS
}

/// `text` without a hesitation sound set off by commas inside a sentence:
/// "went up by, uh, twenty percent" → "went up by twenty percent". The commas
/// were only there for it, unless what comes before is the sentence's
/// opener, whose comma stays with it ("So, um, I talked" → "So, I talked"),
/// or a greeting or an answer ("Hola, Marta, eh, al final no puedo" → "Hola,
/// Marta, al final no puedo").
/// Discourse words stay: "el lunes, o sea, mañana" means something.
pub fn strip_hesitations(text: &str, language: Option<&str>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(comma) = rest.find(", ") {
        out.push_str(&rest[..comma]);
        let after = &rest[comma + 2..];
        let hesitation = sounds(language)
            .filter_map(|sound| starts_with(after, sound))
            .find(|&len| after[len..].starts_with(", "));
        match hesitation {
            Some(len) => {
                let sentence = out
                    .rsplit(['.', '?', '!', '…', '\n'])
                    .next()
                    .unwrap_or_default()
                    .trim_start();
                let opener = format!("{sentence}, ");
                let opens = !sentence.is_empty()
                    && (openers_len(&opener, language) == opener.len() || is_address(sentence));
                // The comma after the filler goes too, and one space stays.
                out.push_str(if opens { ", " } else { " " });
                rest = &after[len + 2..];
            }
            None => {
                out.push_str(", ");
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `text` with the fillers that open its sentences removed.
pub fn strip_openers(text: &str, language: Option<&str>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = strip_at(text, 0, &mut out, language);
    let mut chars = text[at..].char_indices().peekable();
    let base = at;
    let mut sentence_start = false;
    while let Some((offset, c)) = chars.next() {
        let index = base + offset;
        if index < at {
            continue;
        }
        if sentence_start && !c.is_whitespace() && !"¿¡\"“«(".contains(c) {
            // List markers ("1. ", "- ") are not words to strip.
            at = strip_at(text, index, &mut out, language);
            sentence_start = false;
            if at > index {
                continue;
            }
        }
        out.push(c);
        if ".?!…".contains(c) {
            sentence_start = chars.peek().is_some_and(|&(_, next)| next.is_whitespace());
        } else if c == '\n' {
            sentence_start = true;
        } else if !c.is_whitespace() && !"¿¡\"“«(".contains(c) {
            sentence_start = false;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ES: Option<&str> = Some("es");
    const EN: Option<&str> = Some("en");

    #[test]
    fn fillers_that_open_a_sentence_are_removed() {
        assert_eq!(
            strip_openers("Bueno, a ver, te cuento lo de ayer. Pues nada, al final no vino nadie. Y bueno, lo dejamos para el lunes.", ES),
            "Te cuento lo de ayer. Al final no vino nadie. Lo dejamos para el lunes."
        );
        assert_eq!(
            strip_openers("Pues lo que quiero es que nos reunamos.", ES),
            "Lo que quiero es que nos reunamos."
        );
        assert_eq!(
            strip_openers(
                "Hola Marta.\nPues, trae el portátil.\nBueno, un saludo.",
                ES
            ),
            "Hola Marta.\nTrae el portátil.\nUn saludo."
        );
        assert_eq!(
            strip_openers(
                "So, um, I talked to the client. Uh, they want it in writing.",
                EN
            ),
            "I talked to the client. They want it in writing."
        );
        assert_eq!(
            strip_openers("¿Vienes? Eh, avísame.", ES),
            "¿Vienes? Avísame."
        );
    }

    #[test]
    fn a_hesitation_between_commas_goes_with_them() {
        assert_eq!(
            strip_hesitations(
                "The rate went up by, uh, 20% because, um, legal waited.",
                EN
            ),
            "The rate went up by 20% because legal waited."
        );
        assert_eq!(
            strip_hesitations("Porque, eh, hubo bastantes cosas.", ES),
            "Porque hubo bastantes cosas."
        );
        for text in [
            "El lunes, o sea, mañana.",
            "Un saludo, eh.",
            "Hola, Emma, ¿qué tal?",
            "Sí, umbral alto, vale.",
        ] {
            assert_eq!(strip_hesitations(text, ES), text, "{text}");
        }
    }

    /// "Hola, Marta al final no puedo" reads as if Marta could not.
    #[test]
    fn the_comma_of_a_greeting_or_an_answer_stays() {
        for (said, kept) in [
            (
                "Hola, Marta, eh, al final no puedo ir el jueves.",
                "Hola, Marta, al final no puedo ir el jueves.",
            ),
            (
                "Te escribo luego. Sí, perfecto, em, nos vemos allí.",
                "Te escribo luego. Sí, perfecto, nos vemos allí.",
            ),
        ] {
            assert_eq!(strip_hesitations(said, ES), kept);
        }
        assert_eq!(
            strip_hesitations("Hi Marta, um, I can't make it on Thursday.", EN),
            "Hi Marta, I can't make it on Thursday."
        );
        // A clause the sentence carries on keeps neither comma, whatever it
        // opens with.
        for (said, kept) in [
            (
                "No creo que deberíamos, eh, quedar.",
                "No creo que deberíamos quedar.",
            ),
            (
                "Mira lo que te dije ayer, eh, sigue igual.",
                "Mira lo que te dije ayer sigue igual.",
            ),
        ] {
            assert_eq!(strip_hesitations(said, ES), kept);
        }
    }

    /// Without its comma the opener would pass for a word of the sentence.
    #[test]
    fn the_comma_of_an_opener_stays_with_it() {
        assert_eq!(
            strip_hesitations("So, um, I talked to them. Bueno, a ver, eh, te cuento.", EN),
            "So, I talked to them. Bueno, a ver, te cuento."
        );
        assert_eq!(
            strip_openers(
                &strip_hesitations("So, um, I talked to the client.", EN),
                EN
            ),
            "I talked to the client."
        );
    }

    #[test]
    fn a_lowercase_text_stays_lowercase() {
        assert_eq!(
            strip_openers("bueno, nos vemos a las ocho", ES),
            "nos vemos a las ocho"
        );
    }

    #[test]
    fn words_that_only_look_like_fillers_stay() {
        for text in [
            "Bueno es saberlo.",
            "El vino estaba bueno, pero tardó.",
            "Este coche es nuevo.",
            "Esteban viene mañana.",
            "So far so good.",
            "Like I said, it works.",
            "A ver si vienes mañana.",
            "Vale, nos vemos luego.",
            "Un saludo, eh.",
            "Umbrella sales went up.",
            "Hum the melody for me.",
        ] {
            assert_eq!(strip_openers(text, ES), text, "{text}");
            assert_eq!(strip_openers(text, EN), text, "{text}");
        }
    }

    #[test]
    fn a_filler_that_is_the_whole_sentence_stays() {
        assert_eq!(strip_openers("Bueno.", ES), "Bueno.");
        assert_eq!(strip_openers("Pues nada.", ES), "Pues nada.");
        assert_eq!(strip_openers("Hecho. Bueno, vale.", ES), "Hecho. Vale.");
        assert_eq!(strip_openers("Eh.", ES), "Eh.");
    }

    #[test]
    fn list_items_are_left_alone() {
        let list = "Hay que comprar:\n1. Pan\n2. Leche";
        assert_eq!(strip_openers(list, ES), list);
    }

    /// The words these sentences open with were taken for an English "um",
    /// "em" and "er", whatever the dictation's language.
    #[test]
    fn a_sound_that_is_a_word_in_the_language_stays() {
        for (language, text) in [
            ("pt", "Um amigo meu chega amanhã ao Porto."),
            ("pt", "Em casa está tudo bem. Um dia destes passo por lá."),
            ("pt-BR", "Comprei dois, um, para ti, e outro para mim."),
            ("de", "Er kommt morgen mit dem Zug."),
            ("de", "Um sechs Uhr treffen wir uns. Er weiß es schon."),
            ("ca", "Em dic Marta. Heu vist el correu?"),
            ("nl", "Er is een probleem met de server."),
        ] {
            let language = Some(language);
            assert_eq!(strip_openers(text, language), text, "{text}");
            assert_eq!(strip_hesitations(text, language), text, "{text}");
        }
    }

    #[test]
    fn each_language_loses_its_own_sounds() {
        for (language, text, without) in [
            (
                "pt",
                "Hum, encontramo-nos na terça. Hã, às seis.",
                "Encontramo-nos na terça. Às seis.",
            ),
            (
                "fr",
                "Euh, on se voit mardi, euh, à six heures.",
                "On se voit mardi à six heures.",
            ),
            (
                "de",
                "Ähm, wir treffen uns am Dienstag. Äh, um sechs.",
                "Wir treffen uns am Dienstag. Um sechs.",
            ),
            (
                "it",
                "Ehm, ci vediamo martedì alle sei.",
                "Ci vediamo martedì alle sei.",
            ),
            (
                "en",
                "Um, let's meet on Tuesday. Er, at six.",
                "Let's meet on Tuesday. At six.",
            ),
        ] {
            let language = Some(language);
            let cleaned = strip_openers(&strip_hesitations(text, language), language);
            assert_eq!(cleaned, without, "{text}");
        }
    }

    /// With no language to go by, only what is a word nowhere goes.
    #[test]
    fn an_unknown_language_loses_the_sounds_that_are_words_nowhere() {
        assert_eq!(
            strip_openers("Eh, quedamos el martes. Hmm, a las seis.", None),
            "Quedamos el martes. A las seis."
        );
        for text in [
            "Um amigo meu chega amanhã.",
            "Er kommt morgen.",
            "Em casa está tudo bem.",
        ] {
            assert_eq!(strip_openers(text, None), text, "{text}");
        }
        assert!(is_sound("Ähm", Some("de")) && !is_sound("Ähm", None));
        assert!(is_sound("um", Some("en")) && !is_sound("um", Some("pt")));
    }
}
