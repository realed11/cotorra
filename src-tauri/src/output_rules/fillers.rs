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

/// Openers removed with or without a comma after them.
const ALWAYS: &[&str] = &[
    "eh", "em", "ehm", "mm", "mmm", "este", "um", "uh", "uhm", "er", "erm", "hmm", "pues",
];

/// Openers removed only when a comma follows them. Longer first.
const WITH_COMMA: &[&str] = &[
    "pues nada",
    "pues bueno",
    "bueno pues",
    "y bueno",
    "o sea",
    "a ver",
    "bueno",
    "so um",
    "so uh",
    "you know",
    "so",
    "like",
    "basically",
];

/// "este" is a filler only with a comma ("Este, no sé"); "Este coche" is not.
fn needs_comma(phrase: &str) -> bool {
    phrase == "este" || WITH_COMMA.contains(&phrase)
}

/// The opener at the start of `text`, if any: how many bytes it takes,
/// with the comma and spaces after it.
fn opener(text: &str) -> Option<usize> {
    let candidates = WITH_COMMA.iter().chain(ALWAYS.iter());
    let mut best: Option<usize> = None;
    for phrase in candidates {
        let matches = text
            .get(..phrase.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(phrase));
        if !matches {
            continue;
        }
        let rest = &text[phrase.len()..];
        // "Pues nada." is a sentence; "Pues nada, …" is the longer opener.
        let nada = rest
            .trim_start()
            .get(..4)
            .is_some_and(|word| word.eq_ignore_ascii_case("nada"));
        if *phrase == "pues" && nada {
            continue;
        }
        if rest.starts_with(char::is_alphanumeric) {
            // "Este" in "Esteban", "so" in "sofá".
            continue;
        }
        let comma = rest.starts_with(',');
        if needs_comma(phrase) && !comma {
            continue;
        }
        if !comma && !rest.starts_with(char::is_whitespace) {
            continue;
        }
        let skipped = rest.len() - rest.trim_start_matches([',', ' ']).len();
        let len = phrase.len() + skipped;
        if best.is_none_or(|best| len > best) {
            best = Some(len);
        }
    }
    best
}

/// The start of `text` with its openers removed: how many bytes go.
fn openers_len(text: &str) -> usize {
    let mut at = 0;
    while let Some(len) = opener(&text[at..]) {
        at += len;
    }
    at
}

/// Removes the openers at `start` of `text` into `out`. Returns where the
/// text continues.
fn strip_at(text: &str, start: usize, out: &mut String) -> usize {
    let removed = openers_len(&text[start..]);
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

/// Hesitation sounds, which are never words of their own.
const HESITATIONS: &[&str] = &[
    "eh", "em", "ehm", "mm", "mmm", "um", "uh", "uhm", "er", "erm",
];

/// `text` without a hesitation set off by commas inside a sentence: "went
/// up by, uh, twenty percent" → "went up by twenty percent". The commas were
/// only there for it. Discourse words stay: "el lunes, o sea, mañana"
/// means something.
pub fn strip_hesitations(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(comma) = rest.find(", ") {
        out.push_str(&rest[..comma]);
        let after = &rest[comma + 2..];
        let hesitation = HESITATIONS.iter().find(|sound| {
            after
                .get(..sound.len())
                .is_some_and(|word| word.eq_ignore_ascii_case(sound))
                && after[sound.len()..].starts_with(", ")
        });
        match hesitation {
            Some(sound) => {
                // The comma after the filler goes too, and one space stays.
                out.push(' ');
                rest = &after[sound.len() + 2..];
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
pub fn strip_openers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at = strip_at(text, 0, &mut out);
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
            at = strip_at(text, index, &mut out);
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

    #[test]
    fn fillers_that_open_a_sentence_are_removed() {
        assert_eq!(
            strip_openers("Bueno, a ver, te cuento lo de ayer. Pues nada, al final no vino nadie. Y bueno, lo dejamos para el lunes."),
            "Te cuento lo de ayer. Al final no vino nadie. Lo dejamos para el lunes."
        );
        assert_eq!(
            strip_openers("Pues lo que quiero es que nos reunamos."),
            "Lo que quiero es que nos reunamos."
        );
        assert_eq!(
            strip_openers("Hola Marta.\nPues, trae el portátil.\nBueno, un saludo."),
            "Hola Marta.\nTrae el portátil.\nUn saludo."
        );
        assert_eq!(
            strip_openers("So, um, I talked to the client. Uh, they want it in writing."),
            "I talked to the client. They want it in writing."
        );
        assert_eq!(strip_openers("¿Vienes? Eh, avísame."), "¿Vienes? Avísame.");
    }

    #[test]
    fn a_hesitation_between_commas_goes_with_them() {
        assert_eq!(
            strip_hesitations("The rate went up by, uh, 20% because, um, legal waited."),
            "The rate went up by 20% because legal waited."
        );
        assert_eq!(
            strip_hesitations("Porque, eh, hubo bastantes cosas."),
            "Porque hubo bastantes cosas."
        );
        for text in [
            "El lunes, o sea, mañana.",
            "Un saludo, eh.",
            "Hola, Emma, ¿qué tal?",
            "Sí, umbral alto, vale.",
        ] {
            assert_eq!(strip_hesitations(text), text, "{text}");
        }
    }

    #[test]
    fn a_lowercase_text_stays_lowercase() {
        assert_eq!(
            strip_openers("bueno, nos vemos a las ocho"),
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
        ] {
            assert_eq!(strip_openers(text), text, "{text}");
        }
    }

    #[test]
    fn a_filler_that_is_the_whole_sentence_stays() {
        assert_eq!(strip_openers("Bueno."), "Bueno.");
        assert_eq!(strip_openers("Pues nada."), "Pues nada.");
        assert_eq!(strip_openers("Hecho. Bueno, vale."), "Hecho. Vale.");
    }

    #[test]
    fn list_items_are_left_alone() {
        let list = "Hay que comprar:\n1. Pan\n2. Leche";
        assert_eq!(strip_openers(list), list);
    }
}
