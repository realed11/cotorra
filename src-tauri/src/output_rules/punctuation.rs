//! Doubled punctuation, the mark a join leaves behind: a text shortcut that
//! ends in a full stop at the end of a sentence ("Un saludo, Ana.."), or a
//! model that wrote ",." where it changed its mind.
//!
//! Willow collapses every run with `([.!?,;:])[.!?,;:]+` → the first mark.
//! That rule also eats what is right ("etc.,", "¿Seguro?!", "..."), so this
//! one is narrower; see [`collapse_doubled`].

/// The marks that count.
const MARKS: &[char] = &['.', '!', '?', ',', ';', ':'];

/// What may follow a run for it to be the end of a word; a run followed by a
/// letter is part of something else (`std::vector`, `a?.b`, `foo..bar`).
const AFTER_RUN: &[char] = &[')', ']', '}', '"', '\'', '»', '”', '’'];

/// Words whose own full stop a following mark does not replace.
const ABBREVIATIONS: &[&str] = &[
    "etc", "sr", "sra", "srta", "dr", "dra", "ud", "uds", "mr", "mrs", "ms", "jr", "vs", "inc",
    "ltd", "prof", "pág", "núm", "tel", "aprox", "approx", "ej",
];

/// Whether the text before a run ends in an abbreviation: a listed one, or
/// any with a full stop inside it (`p.m`, `e.g`, `EE.UU`).
fn ends_in_abbreviation(before: &str) -> bool {
    let start = before
        .char_indices()
        .rev()
        .take_while(|&(_, c)| c.is_alphanumeric() || c == '.')
        .last()
        .map_or(before.len(), |(index, _)| index);
    let word = &before[start..];
    let dotted = word.contains('.') && word.chars().any(char::is_alphabetic);
    dotted || ABBREVIATIONS.contains(&word.to_lowercase().as_str())
}

/// One run of two or more marks, collapsed.
fn collapse_run(run: &str, after_abbreviation: bool) -> String {
    let mut out = String::new();
    let mut rest = run;
    // "etc.," and "p.m.?" are right as they are: the first stop belongs to
    // the word. A second stop does not ("p.m.." is one stop too many).
    if after_abbreviation && rest.starts_with('.') && !rest.starts_with("..") {
        out.push('.');
        rest = &rest[1..];
        if rest.chars().count() < 2 {
            out.push_str(rest);
            return out;
        }
    }

    // Three or more stops are an ellipsis, and stay one.
    let has_ellipsis = rest.contains("...");
    let strong = rest.contains(['?', '!']);
    let mut weak_kept = false;
    let mut chars = rest.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '.' {
            let mut stops = 1;
            while chars.next_if_eq(&'.').is_some() {
                stops += 1;
            }
            if stops >= 3 {
                if !out.ends_with("...") {
                    out.push_str("...");
                }
                continue;
            }
        }
        if strong {
            // A question or exclamation mark says more than the comma or
            // stop beside it, and closes a `¿` or `¡`. "?!" is a pair;
            // "??" is the same mark twice.
            if matches!(c, '?' | '!') && !out.ends_with(c) {
                out.push(c);
            }
        } else if !weak_kept && !(has_ellipsis && c == '.') {
            // Willow's rule: the first mark of the run.
            out.push(c);
            weak_kept = true;
        }
    }
    out
}

/// Collapses every run of two or more of `. ! ? , ; :` that ends a word (the
/// run is followed by a space, the end of the text, or a closing quote or
/// bracket) to one mark:
///
/// - the first mark of the run, as Willow does: `..` → `.`, `,,` → `,`,
///   `,.` → `,`;
/// - but a run with `?` or `!` keeps those and drops the rest, so `.?` → `?`
///   and a Spanish `¿…?` or `¡…!` is never left open. `?!` and `!?` are kept
///   as pairs; `??` → `?`, `!!` → `!`;
/// - three or more full stops are an ellipsis and stay `...`, also next to
///   another mark (`...?`, `...,`);
/// - the full stop of an abbreviation stays: `etc.,` and `p.m.?` are
///   untouched, `p.m..` → `p.m.`.
///
/// `¿` and `¡` are not marks here and are never removed.
pub fn collapse_doubled(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(MARKS) {
        let run_len = rest[start..]
            .find(|c: char| !MARKS.contains(&c))
            .unwrap_or(rest.len() - start);
        let (run, after) = rest[start..].split_at(run_len);
        out.push_str(&rest[..start]);
        let ends_a_word = after
            .chars()
            .next()
            .is_none_or(|c| c.is_whitespace() || AFTER_RUN.contains(&c));
        if run.len() >= 2 && ends_a_word {
            let collapsed = collapse_run(run, ends_in_abbreviation(&out));
            out.push_str(&collapsed);
        } else {
            out.push_str(run);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// The text of a list item on `line` ("1. Pan", "2) Leche", "- Café"), after
/// its marker.
fn list_item(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
    let rest = &trimmed[digits..];
    if digits > 0 {
        return rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") "));
    }
    ["- ", "• ", "* "]
        .iter()
        .find_map(|marker| trimmed.strip_prefix(marker))
}

/// The items of a numbered or bulleted list end without a full stop, as the
/// cleanup prompt's example writes them ("1. Pan"). The model was not
/// consistent: a list cleaned whole had one, the same list cleaned in a
/// piece had none, and some lists had it on some items only. An item of two
/// sentences keeps its stops, and so does one that ends in "etc." or "…".
pub fn list_items_without_period(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        let trailing = line.len() - line.trim_end().len();
        let body = &line[..line.len() - trailing];
        let strip = list_item(body).is_some_and(|item| {
            let item = item.trim_end();
            item.ends_with('.')
                && !item.ends_with("..")
                && !ends_in_abbreviation(&item[..item.len() - 1])
                && !item[..item.len() - 1].contains(['.', '?', '!'])
        });
        if strip {
            out.push_str(&body[..body.len() - 1]);
            out.push_str(&line[body.len()..]);
        } else {
            out.push_str(line);
        }
    }
    out
}

/// The model can close a Spanish question with a period when it moves
/// a correction from the next sentence into it. Only replace that last
/// stop if the opening mark still has no matching end in the sentence.
pub(super) fn close_question(mut text: String) -> String {
    if let Some((_, question)) = text.strip_suffix('.').and_then(|s| s.rsplit_once('¿')) {
        if !question.is_empty() && !question.contains(['.', '?', '!', '…', '\n']) {
            text.pop();
            text.push('?');
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_items_lose_their_final_stop() {
        assert_eq!(
            list_items_without_period(
                "Hay que hacer tres cosas:\n1. Terminar el formulario.\n2. Revisar los textos\n3. Preparar el entorno.\nGracias."
            ),
            "Hay que hacer tres cosas:\n1. Terminar el formulario\n2. Revisar los textos\n3. Preparar el entorno\nGracias."
        );
        assert_eq!(
            list_items_without_period("- Pan.\n- Leche."),
            "- Pan\n- Leche"
        );
    }

    #[test]
    fn list_items_of_two_sentences_or_abbreviations_keep_their_stops() {
        for text in [
            "1. Revisar el contrato. Luego firmarlo.",
            "1. Comprar pan, leche, etc.",
            "1. Esperar...",
            "1. ¿Quién viene?",
            "El año 2024. Fue bien.",
            "Nos vemos a las 3 p.m.",
        ] {
            assert_eq!(list_items_without_period(text), text, "{text}");
        }
    }

    #[test]
    fn a_doubled_mark_becomes_the_first_one() {
        assert_eq!(collapse_doubled("Un saludo, Ana.."), "Un saludo, Ana.");
        assert_eq!(collapse_doubled("Hola,, qué tal"), "Hola, qué tal");
        assert_eq!(collapse_doubled("Vale,. Seguimos"), "Vale, Seguimos");
        assert_eq!(collapse_doubled("Vale., seguimos"), "Vale. seguimos");
        assert_eq!(collapse_doubled("Lo siguiente:: pan"), "Lo siguiente: pan");
        assert_eq!(collapse_doubled("uno;; dos"), "uno; dos");
        assert_eq!(collapse_doubled("(ya está..)"), "(ya está.)");
    }

    #[test]
    fn single_marks_are_untouched() {
        let text = "Hola, ¿qué tal? Bien. Mira: uno; dos. ¡Vale!";
        assert_eq!(collapse_doubled(text), text);
        assert_eq!(collapse_doubled(""), "");
    }

    #[test]
    fn a_question_or_exclamation_mark_outlives_the_mark_beside_it() {
        assert_eq!(collapse_doubled("¿Vienes mañana.?"), "¿Vienes mañana?");
        assert_eq!(collapse_doubled("¿Vienes mañana?."), "¿Vienes mañana?");
        assert_eq!(collapse_doubled("¡Qué bien!, dijo"), "¡Qué bien! dijo");
        assert_eq!(collapse_doubled("¡Vale,! Seguimos"), "¡Vale! Seguimos");
    }

    #[test]
    fn spanish_openers_and_mixed_pairs_survive() {
        assert_eq!(collapse_doubled("¿En serio?!"), "¿En serio?!");
        assert_eq!(collapse_doubled("¡¿Qué?!"), "¡¿Qué?!");
        assert_eq!(collapse_doubled("¿¡Cómo!? No sé."), "¿¡Cómo!? No sé.");
        assert_eq!(collapse_doubled("Really?! Yes."), "Really?! Yes.");
        // The same mark twice is one mark.
        assert_eq!(collapse_doubled("¿Seguro??"), "¿Seguro?");
        assert_eq!(collapse_doubled("¡Vamos!!!"), "¡Vamos!");
    }

    #[test]
    fn an_ellipsis_stays_an_ellipsis() {
        assert_eq!(collapse_doubled("Pues... no sé."), "Pues... no sé.");
        assert_eq!(collapse_doubled("Pues.... no sé"), "Pues... no sé");
        assert_eq!(collapse_doubled("¿Y si...?"), "¿Y si...?");
        assert_eq!(collapse_doubled("Bueno..., no sé"), "Bueno..., no sé");
        assert_eq!(collapse_doubled("Espera… ya."), "Espera… ya.");
        assert_eq!(collapse_doubled("etc... y más"), "etc... y más");
    }

    #[test]
    fn an_abbreviation_keeps_its_full_stop() {
        assert_eq!(
            collapse_doubled("Pan, leche, etc., y café"),
            "Pan, leche, etc., y café"
        );
        assert_eq!(collapse_doubled("At 3 p.m., then"), "At 3 p.m., then");
        assert_eq!(collapse_doubled("¿A las 3 p.m.?"), "¿A las 3 p.m.?");
        assert_eq!(collapse_doubled("En EE.UU.: nada"), "En EE.UU.: nada");
        assert_eq!(
            collapse_doubled("Hablé con el Dr.; vale"),
            "Hablé con el Dr.; vale"
        );
        // But not two of them.
        assert_eq!(collapse_doubled("At 3 p.m.."), "At 3 p.m.");
        assert_eq!(collapse_doubled("Pan, etc.,, y café"), "Pan, etc., y café");
    }

    #[test]
    fn marks_inside_a_token_are_not_a_run() {
        for text in [
            "usa std::vector aquí",
            "abre https://example.com/a?b=1",
            "prueba user?.name o a..b",
            "son las 10:30.",
            "la versión 1.2.3 ya está",
        ] {
            assert_eq!(collapse_doubled(text), text);
        }
    }
}
#[test]
fn a_final_question_cannot_end_with_a_period() {
    assert_eq!(
        close_question("Hola. ¿Quedamos el miércoles.".into()),
        "Hola. ¿Quedamos el miércoles?"
    );
    for text in [
        "¿Quedamos? El miércoles.",
        "Lo reviso mañana.",
        "¿Qué tal...",
        "¿Uno?\nDos.",
    ] {
        assert_eq!(close_question(text.into()), text);
    }
}
