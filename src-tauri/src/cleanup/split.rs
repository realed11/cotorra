//! Where a dictation is cut so its pieces can be cleaned at the same time.
//!
//! The model writes about 50 tokens a second on one request, which is all of
//! the time a long dictation takes: 150 words need 3.5 s, 400 words 9 s. The
//! server runs [`super::server::SLOTS`] requests at once at nearly the same
//! speed each, so a dictation cut in that many pieces is cleaned in about
//! the time of its longest piece.
//!
//! Two kinds of cut:
//!
//! - **Line breaks** are always cut. A speech model writes none, so a break
//!   is one the speaker asked for with a voice command; shown two lines, the
//!   model joins them. The breaks are put back as they were.
//! - **Sentence ends**, only in a line longer than [`SPLIT_ABOVE_WORDS`],
//!   into pieces of similar length. A sentence that opens with a correction
//!   ("No, perdón, el martes.") or an item of a spoken list ("Segundo, ...")
//!   stays with the one before it, so the model still sees what it corrects
//!   or continues.
//!
//! The pieces depend only on the text, so a partial transcript cuts the same
//! way as far as it goes.

use super::guard::{fold_char, words};
use super::server::SLOTS;

/// A line of up to this many words is cleaned with one request: it is done
/// in about a second and a half, and a short text cleaned whole keeps every
/// bit of context.
pub const SPLIT_ABOVE_WORDS: usize = 60;

/// The fewest words a piece is cut down to, so short lines are not cut into
/// fragments that tell the model too little.
const MIN_PIECE_WORDS: usize = 40;

/// The most words a piece is meant to hold. A line longer than
/// `SLOTS * MAX_PIECE_WORDS` gets more pieces than the server has slots, and
/// the extra ones wait for a free slot.
const MAX_PIECE_WORDS: usize = 150;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece<'a> {
    /// Text cleaned with one request.
    Text(&'a str),
    /// What separates two pieces, kept as it was said: one or more line
    /// breaks, or the space between two sentences.
    Gap(&'a str),
}

/// `text` cut into pieces; joined back together they are `text` again.
pub fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut found = Vec::new();
    for line in lines(text) {
        match line {
            Piece::Text(line) => split_line(line, &mut found),
            gap => found.push(gap),
        }
    }
    found
}

/// Cut at line breaks only.
fn lines(text: &str) -> Vec<Piece<'_>> {
    let mut found = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let is_break = rest.starts_with('\n');
        let end = rest
            .find(|c: char| (c == '\n') != is_break)
            .unwrap_or(rest.len());
        let (piece, after) = rest.split_at(end);
        found.push(if is_break {
            Piece::Gap(piece)
        } else {
            Piece::Text(piece)
        });
        rest = after;
    }
    found
}

/// One line, cut at sentence ends into pieces of similar length when it is
/// long enough.
fn split_line<'a>(line: &'a str, out: &mut Vec<Piece<'a>>) {
    let total = line.split_whitespace().count();
    if total <= SPLIT_ABOVE_WORDS {
        out.push(Piece::Text(line));
        return;
    }
    let wanted = total
        .div_ceil(MAX_PIECE_WORDS)
        .max(total.div_ceil(MIN_PIECE_WORDS).min(SLOTS));

    // Each place the line may be cut: where the space after a sentence
    // starts and ends, and how many words come before it.
    let mut cuts: Vec<(usize, usize, usize)> = Vec::new();
    for (start, end) in sentence_gaps(line) {
        if !glued_to_previous(&line[end..]) {
            cuts.push((start, end, line[..start].split_whitespace().count()));
        }
    }

    let mut from = 0;
    let mut made = 0;
    for &(start, end, words_before) in &cuts {
        if made + 1 >= wanted {
            break;
        }
        // Cut once this piece reaches its share of the line.
        if words_before * wanted >= total * (made + 1) {
            out.push(Piece::Text(&line[from..start]));
            out.push(Piece::Gap(&line[start..end]));
            from = end;
            made += 1;
        }
    }
    out.push(Piece::Text(&line[from..]));
}

/// Words that end in a period without ending a sentence.
const ABBREVIATIONS: &[&str] = &[
    "sr", "sra", "srta", "dr", "dra", "ud", "uds", "etc", "pag", "vs", "mr", "mrs", "ms", "st",
];

/// The spaces between sentences in `line`, as byte ranges: after `.`, `?`,
/// `!` or `…` (closing quotes and brackets included) and before a capital,
/// a digit or an opening `¿`, `¡` or quote.
fn sentence_gaps(line: &str) -> Vec<(usize, usize)> {
    let mut gaps = Vec::new();
    let mut search = 0;
    while let Some(offset) = line[search..].find(char::is_whitespace) {
        let start = search + offset;
        let end = line[start..]
            .find(|c: char| !c.is_whitespace())
            .map_or(line.len(), |len| start + len);
        search = end;
        if end == line.len() {
            break;
        }
        let before = line[..start].trim_end_matches(['"', '\'', '”', '»', ')']);
        let ends_sentence = before.ends_with(['.', '?', '!', '…']);
        let next = line[end..].chars().next();
        let starts_sentence =
            next.is_some_and(|c| c.is_uppercase() || c.is_ascii_digit() || "¿¡\"“«".contains(c));
        if ends_sentence && starts_sentence && !ends_in_abbreviation(before) {
            gaps.push((start, end));
        }
    }
    gaps
}

/// Whether `text`, which ends in a period, ends in an abbreviation ("Sr.")
/// or a dotted one ("p.m.", "EE.UU.").
fn ends_in_abbreviation(text: &str) -> bool {
    if !text.ends_with('.') {
        return false;
    }
    let word = text
        .trim_end_matches('.')
        .rsplit(|c: char| c.is_whitespace())
        .next()
        .unwrap_or("");
    if word.contains('.') {
        return true;
    }
    let folded: String = word.chars().flat_map(fold_char).collect();
    ABBREVIATIONS.contains(&folded.as_str())
}

/// How a sentence opens when it corrects the one before it, or carries on a
/// spoken list. Folded words, matched at the start.
const GLUE_OPENINGS: &[&str] = &[
    // Corrections.
    "no",
    "perdon",
    "mejor dicho",
    "quiero decir",
    "digo",
    "espera",
    "rectifico",
    "o sea no",
    "i mean",
    "sorry",
    "scratch that",
    "wait",
    "actually",
    "rather",
    // Spoken lists.
    "primero",
    "segundo",
    "tercero",
    "cuarto",
    "quinto",
    "sexto",
    "y segundo",
    "y tercero",
    "y cuarto",
    "y quinto",
    "y por ultimo",
    "por ultimo",
    "first",
    "second",
    "third",
    "fourth",
    "fifth",
    "and second",
    "and third",
    "and fourth",
    "and finally",
    "finally",
    "lastly",
];

fn glued_to_previous(sentence: &str) -> bool {
    let opening: Vec<String> = words(sentence).into_iter().take(3).collect();
    GLUE_OPENINGS.iter().any(|phrase| {
        let phrase: Vec<&str> = phrase.split(' ').collect();
        opening.len() >= phrase.len() && opening.iter().zip(&phrase).all(|(a, b)| a == b)
    })
}

/// Whether the last line of `text` is an item of a numbered or bulleted
/// list, so what follows a sentence gap after it belongs on a new line.
pub fn ends_in_list_item(text: &str) -> bool {
    let last = text.lines().next_back().unwrap_or("").trim_start();
    let digits = last.chars().take_while(char::is_ascii_digit).count();
    let rest = &last[digits..];
    (digits > 0 && (rest.starts_with(". ") || rest.starts_with(") ")))
        || last.starts_with("- ")
        || last.starts_with("• ")
        || last.starts_with("* ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn joined(pieces: &[Piece]) -> String {
        pieces
            .iter()
            .map(|piece| match piece {
                Piece::Text(text) | Piece::Gap(text) => *text,
            })
            .collect()
    }

    fn texts<'a>(pieces: &[Piece<'a>]) -> Vec<&'a str> {
        pieces
            .iter()
            .filter_map(|piece| match piece {
                Piece::Text(text) => Some(*text),
                Piece::Gap(_) => None,
            })
            .collect()
    }

    /// A sentence of `n` words.
    fn sentence(n: usize) -> String {
        let mut words = vec!["palabra"; n];
        words[0] = "Esta";
        format!("{}.", words.join(" "))
    }

    #[test]
    fn a_dictation_is_cut_at_its_line_breaks() {
        assert_eq!(
            pieces("Hola Marta.\nTe escribo.\n\nUn saludo."),
            [
                Piece::Text("Hola Marta."),
                Piece::Gap("\n"),
                Piece::Text("Te escribo."),
                Piece::Gap("\n\n"),
                Piece::Text("Un saludo."),
            ]
        );
        assert_eq!(
            pieces("\nHola.\n"),
            [Piece::Gap("\n"), Piece::Text("Hola."), Piece::Gap("\n")]
        );
        assert_eq!(pieces("Hola."), [Piece::Text("Hola.")]);
        assert!(pieces("").is_empty());
    }

    #[test]
    fn a_short_line_is_one_piece() {
        let line = [sentence(20), sentence(20), sentence(20)].join(" ");
        assert_eq!(pieces(&line), [Piece::Text(&line)]);
    }

    #[test]
    fn a_long_line_is_cut_into_even_pieces_at_sentence_ends() {
        // 160 words: four pieces of 40.
        let line = vec![sentence(20); 8].join(" ");
        let found = pieces(&line);
        assert_eq!(joined(&found), line);
        let sizes: Vec<usize> = texts(&found)
            .iter()
            .map(|text| text.split_whitespace().count())
            .collect();
        assert_eq!(sizes, [40, 40, 40, 40]);
        assert!(found.contains(&Piece::Gap(" ")));
    }

    #[test]
    fn a_very_long_line_gets_more_pieces_than_slots() {
        // 900 words: six pieces of 150, two of them wait for a slot.
        let line = vec![sentence(30); 30].join(" ");
        let found = pieces(&line);
        assert_eq!(joined(&found), line);
        assert_eq!(texts(&found).len(), 6);
    }

    #[test]
    fn a_line_without_sentence_ends_stays_whole() {
        let line = vec!["palabra"; 200].join(" ");
        assert_eq!(pieces(&line), [Piece::Text(&line)]);
    }

    #[test]
    fn a_correction_stays_with_what_it_corrects() {
        let line = format!(
            "{} Nos vemos el lunes. No, perdón, el martes a las diez. {}",
            sentence(36),
            sentence(36)
        );
        let found = texts(&pieces(&line));
        assert!(
            found
                .iter()
                .any(|piece| piece.contains("Nos vemos el lunes. No, perdón, el martes")),
            "{found:#?}"
        );
    }

    #[test]
    fn a_spoken_list_stays_in_one_piece() {
        let line = format!(
            "{} Hay que hacer tres cosas. Primero, revisar el contrato. Segundo, llamar al gestor. Y tercero, enviar la factura. {}",
            sentence(34),
            sentence(34)
        );
        let found = texts(&pieces(&line));
        assert!(
            found.iter().any(|piece| piece.contains(
                "Hay que hacer tres cosas. Primero, revisar el contrato. Segundo, llamar al gestor. Y tercero, enviar la factura."
            )),
            "{found:#?}"
        );
    }

    #[test]
    fn sentence_ends_need_a_capital_after_them() {
        assert_eq!(
            sentence_gaps("Hola. Qué tal. ¿Vienes? 3 personas. y nada"),
            [(5, 6), (15, 16), (25, 26)]
        );
    }

    #[test]
    fn abbreviations_do_not_end_a_sentence() {
        assert!(sentence_gaps("Hablé con el Sr. García ayer.").is_empty());
        assert!(sentence_gaps("Quedamos a las 3 p.m. Mañana no.").is_empty());
        assert!(sentence_gaps("Ver la pág. 3 del informe.").is_empty());
        assert_eq!(sentence_gaps("Mañana voy. Luego vuelvo."), [(12, 13)]);
    }

    #[test]
    fn list_items_are_recognised_at_the_end_of_a_text() {
        assert!(ends_in_list_item("Hay que comprar:\n1. Pan\n2. Leche"));
        assert!(ends_in_list_item("Notas:\n- una\n- dos"));
        assert!(!ends_in_list_item("Hay que comprar pan."));
        assert!(!ends_in_list_item("Lista:\n1. Pan\nY nada más."));
        assert!(!ends_in_list_item("En 2024. Fue bien."));
    }
}
