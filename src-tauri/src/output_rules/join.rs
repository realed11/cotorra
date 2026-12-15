//! How a dictation meets the text already in the field: a space before it
//! when it continues that text, and the case of its first letter.
//!
//! The cleanup model is also shown the text before the cursor ("Before:" in
//! its prompt) and usually gets the first letter right. It does not own the
//! decision: this module runs after it, and where a rule here is sure, the
//! rule wins. Where none is (after a colon, on a new line), what the model
//! wrote stays.

use crate::context::ends_sentence;

/// What is known about the text before the cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorBefore<'a> {
    /// The app did not say; the dictation is pasted as it is.
    Unknown,
    /// Nothing: the cursor is at the start of the field, or the field shows
    /// only its placeholder.
    FieldStart,
    Text(&'a str),
}

/// What may change the case of a word's first letter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Casing {
    /// Texts the user wrote themselves (dictionary terms, the right side of
    /// corrections, shortcut expansions): a dictation that opens with one
    /// keeps its case.
    pub protected: Vec<String>,
    /// The tone for this app is all lowercase, so nothing is capitalised.
    pub lowercase_tone: bool,
    /// The language capitalises its nouns (German), so a capital in the
    /// middle of a sentence is never lowered.
    pub capital_nouns: bool,
}

/// Punctuation a dictation may open with before its first word.
const OPENERS: &[char] = &['¿', '¡', '"', '\'', '(', '[', '{', '«', '“', '‘'];

/// Punctuation that closes what came before it; text goes on after a space.
const CLOSERS: &[char] = &[')', ']', '}', '»', '”', '’'];

/// The first word of `text`: where it starts, and the word itself, with the
/// apostrophes and hyphens inside it.
fn first_word(text: &str) -> Option<(usize, &str)> {
    let start = text.find(|c: char| !c.is_whitespace() && !OPENERS.contains(&c))?;
    let rest = &text[start..];
    if !rest.chars().next()?.is_alphabetic() {
        return None;
    }
    let end = rest
        .char_indices()
        .find(|&(index, c)| {
            let inside = matches!(c, '\'' | '’' | '-')
                && rest[index + c.len_utf8()..]
                    .chars()
                    .next()
                    .is_some_and(char::is_alphanumeric);
            !c.is_alphanumeric() && !inside
        })
        .map_or(rest.len(), |(index, _)| index);
    Some((start, &rest[..end]))
}

/// Whether `text` begins with `term`, whatever its case, as whole words.
fn starts_with_term(text: &str, term: &str) -> bool {
    let term = term.trim();
    if term.is_empty() {
        return false;
    }
    let mut rest = text.chars();
    for expected in term.chars() {
        match rest.next() {
            Some(found) if found.to_lowercase().eq(expected.to_lowercase()) => {}
            _ => return false,
        }
    }
    !rest.next().is_some_and(char::is_alphanumeric)
}

/// Whether the run of characters `word` opens (up to the next space) is an
/// address, a path or a file name rather than a word: `ana@example.com`,
/// `next.config.js`, `src/main.rs`.
fn opens_a_literal(from_word: &str) -> bool {
    let token = from_word.split_whitespace().next().unwrap_or_default();
    let mut chars = token.chars().peekable();
    while let Some(c) = chars.next() {
        if matches!(c, '@' | '/' | '\\' | '_') {
            return true;
        }
        if matches!(c, '.' | ':') && chars.peek().is_some_and(|next| next.is_alphanumeric()) {
            return true;
        }
    }
    false
}

/// Whether `word`, capitalised as it is, also appears in `text` somewhere a
/// sentence does not start: after a letter, a digit or a comma. A word
/// written that way twice is a name.
fn is_capitalised_mid_sentence(word: &str, text: &str) -> bool {
    text.match_indices(word).any(|(index, _)| {
        let whole = !text[index + word.len()..]
            .chars()
            .next()
            .is_some_and(char::is_alphanumeric)
            && !text[..index]
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric);
        let previous = text[..index]
            .trim_end_matches([' ', '\t'])
            .chars()
            .next_back();
        whole
            && text[..index].ends_with([' ', '\t'])
            && previous.is_some_and(|c| c.is_alphanumeric() || matches!(c, ',' | ';'))
    })
}

impl Casing {
    fn is_protected(&self, from_word: &str) -> bool {
        self.protected
            .iter()
            .any(|term| starts_with_term(from_word, term))
    }

    /// `text` with its first letter capitalised, when its first word is a
    /// plain lowercase one. A word with a capital of its own (`iPhone`), a
    /// protected text and an address or file name are left as they are.
    pub fn capitalise_start(&self, text: &str) -> String {
        let Some((start, word)) = first_word(text) else {
            return text.to_string();
        };
        let from_word = &text[start..];
        if self.lowercase_tone
            || word.chars().any(char::is_uppercase)
            || self.is_protected(from_word)
            || opens_a_literal(from_word)
        {
            return text.to_string();
        }
        let Some(first) = word.chars().next() else {
            return text.to_string();
        };
        format!(
            "{}{}{}",
            &text[..start],
            first.to_uppercase(),
            &text[start + first.len_utf8()..]
        )
    }

    /// `text` with its first letter lowered, for a dictation that goes on in
    /// the middle of a sentence. Only a word that is capitalised the way a
    /// sentence start is ("Mañana") is lowered. These keep their capital,
    /// because it is probably theirs:
    ///
    /// - all capitals (`NASA`) or a capital further in (`GitHub`);
    /// - the English "I" and its contractions;
    /// - a protected text, and an address or file name;
    /// - a word that is also capitalised mid-sentence in `before` or later in
    ///   the dictation;
    /// - any word, in a language that capitalises its nouns.
    pub fn lowercase_start(&self, text: &str, before: &str) -> String {
        let Some((start, word)) = first_word(text) else {
            return text.to_string();
        };
        let from_word = &text[start..];
        let mut letters = word.chars();
        let Some(first) = letters.next() else {
            return text.to_string();
        };
        let sentence_case = first.is_uppercase() && !letters.any(char::is_uppercase);
        let english_i = word == "I" || word.starts_with("I'") || word.starts_with("I’");
        if !sentence_case
            || english_i
            || self.capital_nouns
            || self.is_protected(from_word)
            || opens_a_literal(from_word)
            || is_capitalised_mid_sentence(word, before)
            || is_capitalised_mid_sentence(word, &from_word[word.len()..])
        {
            return text.to_string();
        }
        format!(
            "{}{}{}",
            &text[..start],
            first.to_lowercase(),
            &text[start + first.len_utf8()..]
        )
    }
}

/// Scripts written without spaces between words.
fn is_unspaced_script(c: char) -> bool {
    matches!(c as u32,
        0x0E00..=0x0E7F // Thai
        | 0x3040..=0x30FF // Hiragana, Katakana
        | 0x3400..=0x4DBF // CJK extension A
        | 0x4E00..=0x9FFF // CJK
        | 0xF900..=0xFAFF // CJK compatibility
        | 0xFF00..=0xFFEF // Full-width forms
    ) || matches!(c, '。' | '、' | '「' | '」' | '『' | '』')
}

/// Whether the text before the cursor ends in something a new word follows
/// after a space: a word, or punctuation that closes one.
fn wants_space_after(before: &str) -> bool {
    let mut chars = before.chars().rev();
    let Some(last) = chars.next() else {
        return false;
    };
    let previous = chars.next();
    if last.is_alphanumeric() {
        return true;
    }
    match last {
        '.' | ',' | ';' | ':' | '!' | '?' | '…' | '%' => true,
        // A straight quote closes when it follows a word or its punctuation,
        // and opens after a space or a bracket.
        '"' | '\'' => previous.is_some_and(|c| !c.is_whitespace() && !OPENERS.contains(&c)),
        c => CLOSERS.contains(&c),
    }
}

/// Whether `text` opens with something that attaches to the word before it.
fn attaches_to_previous(text: &str) -> bool {
    text.chars().next().is_some_and(|c| {
        c.is_whitespace()
            || matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '…' | '%')
            || CLOSERS.contains(&c)
    })
}

/// The last character of `line` that says how the sentence stands: closing
/// quotes and brackets after it do not count (`dijo "vale."`).
fn last_significant(line: &str) -> Option<char> {
    line.chars()
        .rev()
        .find(|c| !CLOSERS.contains(c) && !matches!(c, '"' | '\''))
}

/// `text` as it should be pasted after `before`.
///
/// Space: one is added in front when the text before the cursor ends in a
/// letter, a digit, `. , ; : ! ? … %` or a closing bracket or quote, unless
/// the dictation itself opens with a space, a line break or closing
/// punctuation. Nothing is added after a space, an opening bracket or quote,
/// any other symbol (`/`, `@`, `-`, `=`: a path, a handle, code), or between
/// two characters of a script written without spaces.
///
/// Case of the first letter, judged on the line the cursor is on:
///
/// - nothing before the cursor, or only spaces: capitalised;
/// - after `. ! ? …`: capitalised;
/// - after a letter, a digit, a comma or a semicolon: lowered, under the
///   conditions of [`Casing::lowercase_start`];
/// - anything else (a colon, an opening bracket, the start of a new line):
///   left as the cleanup wrote it.
pub fn join(text: &str, before: CursorBefore, casing: &Casing) -> String {
    if text.is_empty() {
        return String::new();
    }
    let before = match before {
        CursorBefore::Unknown => return text.to_string(),
        CursorBefore::FieldStart => return casing.capitalise_start(text),
        CursorBefore::Text(before) if before.trim().is_empty() && !before.contains('\n') => {
            return casing.capitalise_start(text)
        }
        CursorBefore::Text(before) => before,
    };

    // A dictation that opens with a line break of its own starts a line.
    let line = before
        .rsplit(['\n', '\r'])
        .next()
        .unwrap_or_default()
        .trim_end_matches([' ', '\t']);
    let cased = if text.starts_with(['\n', '\r']) {
        text.to_string()
    } else {
        match last_significant(line) {
            Some(last) if ends_sentence(last) => casing.capitalise_start(text),
            Some(last) if last.is_alphanumeric() || matches!(last, ',' | ';') => {
                casing.lowercase_start(text, before)
            }
            _ => text.to_string(),
        }
    };

    let unspaced = before.chars().next_back().is_some_and(is_unspaced_script)
        || text.chars().next().is_some_and(is_unspaced_script);
    if wants_space_after(before) && !attaches_to_previous(&cased) && !unspaced {
        format!(" {cased}")
    } else {
        cased
    }
}

/// `text`, already joined to `before`, as it should meet `after`, the text
/// that follows the cursor on its line.
///
/// A dictation put in the middle of a sentence is part of it: when the text
/// before does not end a sentence and the text after goes on in lower case
/// or with punctuation ("Quedamos | en la oficina", "Hola|, ¿qué tal?"),
/// the full stop that ends a one-sentence dictation goes. A space follows
/// the dictation when the next character is a letter, a digit or an opening
/// mark, so "mañana" before "en la oficina" does not paste as "mañanaen".
/// Nothing changes at the end of a line, before a line break, or in a
/// dictation that ends a line of its own.
pub fn meet(text: &str, before: CursorBefore, after: &str) -> String {
    let line = after.split(['\n', '\r']).next().unwrap_or_default();
    let next_word = line.trim_start_matches([' ', '\t']);
    let Some(next) = next_word.chars().next() else {
        return text.to_string();
    };
    let Some(last) = text.chars().next_back() else {
        return String::new();
    };
    if last.is_whitespace() {
        return text.to_string();
    }
    let adjacent = next_word.len() == line.len();

    // Whether the cursor sits inside a sentence: something of it before,
    // and its rest after.
    let sentence_before = match before {
        CursorBefore::Text(before) => before
            .rsplit(['\n', '\r'])
            .next()
            .and_then(|line| last_significant(line.trim_end_matches([' ', '\t'])))
            .is_some_and(|c| c.is_alphanumeric() || matches!(c, ',' | ';')),
        CursorBefore::FieldStart | CursorBefore::Unknown => false,
    };
    let closes = matches!(next, ',' | ';' | ':' | '.' | '!' | '?' | '…') || CLOSERS.contains(&next);
    let goes_on = next.is_lowercase() || (adjacent && closes);

    let mut joined = text.to_string();
    if sentence_before && goes_on && ends_with_its_only_stop(text) {
        joined.pop();
    }
    let unspaced =
        is_unspaced_script(next) || joined.chars().next_back().is_some_and(is_unspaced_script);
    // A straight quote right after the cursor closes what is before it.
    let opens = OPENERS.contains(&next) && !matches!(next, '"' | '\'');
    if adjacent && !unspaced && (next.is_alphanumeric() || opens) {
        joined.push(' ');
    }
    joined
}

/// Whether `text` is one sentence that ends in a full stop: no other
/// sentence end or line break inside it, and no ellipsis or abbreviation's
/// stop at its end ("etc.", "p.m.").
fn ends_with_its_only_stop(text: &str) -> bool {
    let Some(sentence) = text.strip_suffix('.') else {
        return false;
    };
    let last_word = sentence
        .rsplit(|c: char| c.is_whitespace())
        .next()
        .unwrap_or_default();
    sentence
        .chars()
        .next_back()
        .is_some_and(char::is_alphanumeric)
        && !last_word.contains('.')
        && !crate::audio_toolkit::chunking::ABBREVIATIONS
            .contains(&last_word.to_lowercase().as_str())
        && !sentence.contains(['\n', '\r', '!', '?', '…'])
        && !sentence.contains(". ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn met(before: &str, text: &str, after: &str) -> String {
        let before = CursorBefore::Text(before);
        meet(&join(text, before, &Casing::default()), before, after)
    }

    #[test]
    fn a_dictation_inside_a_sentence_loses_its_stop_and_gets_a_space() {
        assert_eq!(
            met("Quedamos ", "Mañana por la tarde.", "en la oficina."),
            "mañana por la tarde "
        );
        assert_eq!(
            met("Quedamos", "Mañana por la tarde.", " en la oficina."),
            " mañana por la tarde"
        );
        assert_eq!(met("Hola", "Buenos días.", ", ¿qué tal?"), " buenos días");
        assert_eq!(
            met("I will send it ", "Tomorrow morning.", "to the team."),
            "tomorrow morning "
        );
    }

    #[test]
    fn a_dictation_between_sentences_keeps_its_stop() {
        assert_eq!(
            met(
                "Hola Marta. ",
                "Te escribo por lo de ayer.",
                "Luego hablamos."
            ),
            "Te escribo por lo de ayer. "
        );
        assert_eq!(
            met("Hola Marta.", "Te escribo.", " Luego hablamos."),
            " Te escribo."
        );
        // A sentence before a word in lower case may be a sentence of its own.
        assert_eq!(
            met("", "Hola a todos.", "mañana seguimos"),
            "Hola a todos. "
        );
        assert_eq!(
            met("Listo. ", "Lo reviso.", "y luego te digo"),
            "Lo reviso. "
        );
    }

    #[test]
    fn the_end_of_a_line_changes_nothing() {
        assert_eq!(met("Quedamos ", "Mañana.", ""), "mañana.");
        assert_eq!(met("Quedamos ", "Mañana.", "\nOtra línea"), "mañana.");
        assert_eq!(met("Quedamos ", "Mañana.", "   "), "mañana.");
        assert_eq!(met("Quedamos ", "Mañana.\n", "en la oficina"), "mañana.\n");
    }

    #[test]
    fn only_the_stop_of_a_single_sentence_goes() {
        assert_eq!(
            met("Quedamos ", "Mañana. O pasado.", "en la oficina"),
            "mañana. O pasado. "
        );
        assert_eq!(met("Quedamos ", "¿Mañana?", "en la oficina"), "¿mañana? ");
        assert_eq!(
            met("Quedamos ", "A las 5 p.m.", "en la oficina"),
            "a las 5 p.m. "
        );
        assert_eq!(
            met("Trae pan, leche, ", "Huevos, etc.", "y lo que veas"),
            "huevos, etc. "
        );
        assert_eq!(met("今日は", "いい天気です。", "明日も"), "いい天気です。");
        assert_eq!(
            met("Trabajo en ", "La sede de Acme Inc.", "desde 2020"),
            "la sede de Acme Inc. "
        );
        assert_eq!(met("Dijo \"", "Hola.", "\" y se fue"), "Hola.");
    }

    fn joined(before: &str, text: &str) -> String {
        join(text, CursorBefore::Text(before), &Casing::default())
    }

    #[test]
    fn a_dictation_that_continues_gets_a_space() {
        assert_eq!(joined("Hola Marta.", "Te escribo."), " Te escribo.");
        assert_eq!(joined("uno, dos,", "tres"), " tres");
        assert_eq!(joined("llegó al 50%", "y paró"), " y paró");
        assert_eq!(joined("(como dije)", "y ya"), " y ya");
        assert_eq!(joined("dijo \"vale\"", "y se fue"), " y se fue");
    }

    #[test]
    fn no_space_after_a_space_an_opening_or_a_symbol() {
        assert_eq!(joined("Hola Marta. ", "Te escribo."), "Te escribo.");
        assert_eq!(joined("Hola Marta.\n", "Te escribo."), "Te escribo.");
        assert_eq!(joined("me dijo (", "vale)"), "vale)");
        assert_eq!(joined("me dijo \"", "vale\""), "vale\"");
        assert_eq!(joined("me dijo «", "vale»"), "vale»");
        assert_eq!(joined("¿", "vienes?"), "vienes?");
        assert_eq!(joined("cd src/", "main"), "main");
        assert_eq!(joined("escribe a @", "marta"), "marta");
        assert_eq!(joined("git commit -", "m"), "m");
    }

    #[test]
    fn no_space_before_punctuation_or_a_line_break() {
        assert_eq!(joined("Hola Marta", ", ¿qué tal?"), ", ¿qué tal?");
        assert_eq!(joined("Hola Marta", ". Adiós."), ". Adiós.");
        assert_eq!(joined("Hola Marta.", "\nTe escribo."), "\nTe escribo.");
        assert_eq!(joined("(entre paréntesis", ")"), ")");
    }

    #[test]
    fn scripts_without_spaces_are_not_spaced() {
        assert_eq!(joined("今日は", "いい天気です"), "いい天気です");
        assert_eq!(joined("你好。", "我是"), "我是");
    }

    #[test]
    fn the_first_letter_is_lowered_mid_sentence() {
        assert_eq!(
            joined("Creo que lo mejor sería", "Esperar a mañana."),
            " esperar a mañana."
        );
        assert_eq!(joined("First, second,", "Third."), " third.");
        assert_eq!(joined("tengo 3", "Manzanas"), " manzanas");
        assert_eq!(joined("compra pan;", "Luego vuelve"), " luego vuelve");
        // Opening punctuation does not hide the word.
        assert_eq!(joined("y me dijo,", "¿Vienes?"), " ¿vienes?");
        // Accented capitals are letters too.
        assert_eq!(joined("y entonces", "Él vino"), " él vino");
    }

    #[test]
    fn a_capital_that_may_be_the_words_own_is_kept() {
        assert_eq!(
            joined("trabajo en la", "NASA desde ayer"),
            " NASA desde ayer"
        );
        assert_eq!(joined("lo subí a", "GitHub ayer"), " GitHub ayer");
        assert_eq!(joined("and then", "I left"), " I left");
        assert_eq!(joined("and then", "I'm leaving"), " I'm leaving");
        assert_eq!(joined("and then", "I’ll go"), " I’ll go");
        // The Spanish conjunction is not the English pronoun.
        assert_eq!(joined("fui al cine", "Y luego a cenar"), " y luego a cenar");
    }

    #[test]
    fn a_name_seen_capitalised_mid_sentence_is_kept() {
        // In the text before the cursor.
        assert_eq!(
            joined("Ayer hablé con Marta y hoy", "Marta me llamó"),
            " Marta me llamó"
        );
        // Later in the dictation itself.
        assert_eq!(
            joined("te lo digo,", "Marta viene y con Marta todo va bien"),
            " Marta viene y con Marta todo va bien"
        );
        // A word that opens another sentence proves nothing.
        assert_eq!(
            joined("Mañana no. Pero si quieres,", "Mañana sí"),
            " mañana sí"
        );
    }

    #[test]
    fn protected_texts_keep_their_case() {
        let casing = Casing {
            protected: vec![
                "Plumify".to_string(),
                "npm".to_string(),
                "Visual Studio".to_string(),
            ],
            ..Casing::default()
        };
        let join_with = |before: &str, text: &str| join(text, CursorBefore::Text(before), &casing);
        assert_eq!(
            join_with("trabajo en", "Plumify desde ayer"),
            " Plumify desde ayer"
        );
        assert_eq!(
            join_with("lo abrí con", "Visual Studio ayer"),
            " Visual Studio ayer"
        );
        assert_eq!(
            join_with("Ya está.", "npm install lo arregla"),
            " npm install lo arregla"
        );
        // Only as a whole word.
        assert_eq!(
            join_with("y luego", "Plumifyando un poco"),
            " plumifyando un poco"
        );
    }

    #[test]
    fn german_nouns_keep_their_capital() {
        let casing = Casing {
            capital_nouns: true,
            ..Casing::default()
        };
        assert_eq!(
            join("Haus ist groß", CursorBefore::Text("das"), &casing),
            " Haus ist groß"
        );
    }

    #[test]
    fn the_first_letter_is_capitalised_after_a_sentence() {
        assert_eq!(joined("Hola Marta.", "te escribo"), " Te escribo");
        assert_eq!(joined("¿Vienes?", "yo sí"), " Yo sí");
        assert_eq!(joined("Espera… ", "ya está"), "Ya está");
        assert_eq!(joined("Dijo \"vale.\"", "y se fue"), " Y se fue");
        assert_eq!(joined("Ya.", "¿vienes?"), " ¿Vienes?");
    }

    #[test]
    fn the_first_letter_is_capitalised_in_an_empty_field() {
        let casing = Casing::default();
        assert_eq!(
            join("hola a todos", CursorBefore::FieldStart, &casing),
            "Hola a todos"
        );
        assert_eq!(
            join("hola a todos", CursorBefore::Text("  "), &casing),
            "Hola a todos"
        );
        assert_eq!(
            join("¿qué tal?", CursorBefore::FieldStart, &casing),
            "¿Qué tal?"
        );
    }

    #[test]
    fn words_with_their_own_shape_are_not_capitalised() {
        let casing = Casing::default();
        let start = |text: &str| join(text, CursorBefore::FieldStart, &casing);
        assert_eq!(start("iPhone nuevo"), "iPhone nuevo");
        assert_eq!(start("ana@example.com"), "ana@example.com");
        assert_eq!(
            start("next.config.js está roto"),
            "next.config.js está roto"
        );
        assert_eq!(start("src/main.rs"), "src/main.rs");
        assert_eq!(start("https://example.com"), "https://example.com");
        assert_eq!(start("1. pan"), "1. pan");
        // A sentence that only ends in a full stop is a sentence.
        assert_eq!(start("vale."), "Vale.");
    }

    #[test]
    fn a_lowercase_tone_is_not_capitalised() {
        let casing = Casing {
            lowercase_tone: true,
            ..Casing::default()
        };
        assert_eq!(
            join("sounds good", CursorBefore::FieldStart, &casing),
            "sounds good"
        );
        assert_eq!(
            join("sounds good", CursorBefore::Text("ok."), &casing),
            " sounds good"
        );
    }

    #[test]
    fn the_cleanups_choice_stands_where_no_rule_is_sure() {
        // After a colon and on a new line either case can be right.
        assert_eq!(joined("Asunto:", "Reunión"), " Reunión");
        assert_eq!(joined("Asunto:", "reunión"), " reunión");
        assert_eq!(joined("Hola Marta,\n", "te escribo"), "te escribo");
        assert_eq!(joined("Hola Marta,\n", "Te escribo"), "Te escribo");
        assert_eq!(joined("(", "Aunque no"), "Aunque no");
    }

    #[test]
    fn an_unknown_field_changes_nothing() {
        let casing = Casing::default();
        assert_eq!(
            join("hola a todos", CursorBefore::Unknown, &casing),
            "hola a todos"
        );
        assert_eq!(join("", CursorBefore::FieldStart, &casing), "");
    }

    #[test]
    fn consecutive_dictations_are_one_space_apart() {
        // With the trailing-space setting the first paste ends in a space.
        assert_eq!(
            joined("Primera frase. ", "Segunda frase."),
            "Segunda frase."
        );
        // Without it, the second dictation brings the space.
        assert_eq!(
            joined("Primera frase.", "Segunda frase."),
            " Segunda frase."
        );
    }
}
