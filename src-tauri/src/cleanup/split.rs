//! Where a dictation is cut so its pieces can be cleaned at the same time,
//! and while it is still being spoken.
//!
//! The model writes about 50 tokens a second on one request, which is all of
//! the time a long dictation takes: 150 words need 3.5 s, 400 words 9 s. The
//! server runs [`super::server::SLOTS`] requests at once at nearly the same
//! speed each, so pieces are cleaned in about the time of the longest. And
//! since the speech model transcribes a recording as the speaker pauses, the
//! pieces that are complete can be cleaned before the key is released (see
//! [`super::ahead`]): then only the last piece is left, however long the
//! dictation.
//!
//! Two kinds of cut:
//!
//! - **Line breaks** are always cut. A speech model writes none, so a break
//!   is one the speaker asked for with a voice command; shown two lines, the
//!   model joins them. The breaks are put back as they were.
//! - **Sentence ends.** A sentence that opens with a correction ("No,
//!   perdón, el martes.") or an item of a spoken list ("Segundo, ...") stays
//!   with the one before it, so the model still sees what it corrects or
//!   continues. Two ways to choose among them:
//!   - [`pieces`], while the dictation is spoken: the first sentence end
//!     after each [`PIECE_WORDS`] words. Each cut depends only on the text
//!     before it and the first words after it, so a partial transcript is
//!     cut the same way as far as it goes: every piece but its last is a
//!     piece of the whole dictation too, and can be cleaned before the end.
//!   - [`balanced`], for what is cleaned after the release: only a line
//!     longer than [`SPLIT_ABOVE_WORDS`], into pieces of similar length, at
//!     most one per slot unless they would hold over [`MAX_PIECE_WORDS`].
//!     Fewer, longer pieces keep more context and fit the server's slots.

use super::guard::{fold_char, words};
use super::server::SLOTS;

/// While the dictation is spoken, a piece is cut at the first sentence end
/// once it holds this many words: a few sentences, which the model cleans in
/// about half a second and which still tell it enough.
pub const PIECE_WORDS: usize = 25;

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

/// `text` cut into pieces as it grows; joined back together they are
/// `text` again.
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

/// `text` cut into few pieces of similar length; joined back together they
/// are `text` again.
pub fn balanced(text: &str) -> Vec<Piece<'_>> {
    let mut found = Vec::new();
    for line in lines(text) {
        match line {
            Piece::Text(line) => balance_line(line, &mut found),
            gap => found.push(gap),
        }
    }
    found
}

/// Cut at line breaks only. The hyphen a "bullet" command opened a line
/// with is part of the gap before it: it is layout the speaker asked for,
/// and the model, shown it, may drop it or go on with a list of its own.
fn lines(text: &str) -> Vec<Piece<'_>> {
    let mut found = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let breaks = rest.len() - rest.trim_start_matches('\n').len();
        let opens_line = breaks > 0 || found.is_empty();
        let bullet = if opens_line && rest[breaks..].starts_with(BULLET) {
            BULLET.len()
        } else {
            0
        };
        let end = match breaks + bullet {
            0 => rest.find('\n').unwrap_or(rest.len()),
            gap => gap,
        };
        let (piece, after) = rest.split_at(end);
        found.push(if breaks + bullet > 0 {
            Piece::Gap(piece)
        } else {
            Piece::Text(piece)
        });
        rest = after;
    }
    found
}

/// What opens an item of the hyphen list a voice command makes.
const BULLET: &str = "- ";

/// One line, cut at the first sentence end after each [`PIECE_WORDS`]
/// words.
fn split_line<'a>(line: &'a str, out: &mut Vec<Piece<'a>>) {
    let mut from = 0;
    for (start, end) in sentence_gaps(line) {
        if line[from..start].split_whitespace().count() >= PIECE_WORDS
            && !glued_to_previous(&line[end..])
        {
            out.push(Piece::Text(&line[from..start]));
            out.push(Piece::Gap(&line[start..end]));
            from = end;
        }
    }
    out.push(Piece::Text(&line[from..]));
}

/// One line, cut at sentence ends into pieces of similar length when it is
/// long enough.
fn balance_line<'a>(line: &'a str, out: &mut Vec<Piece<'a>>) {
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

/// `piece` cut in two after its first `head` bytes, when they end a
/// sentence and what follows may start a piece of its own: a pause the
/// speaker made there, after which the first part was cleaned ahead.
pub fn cut_after<'a>(piece: &'a str, head: usize) -> Option<[Piece<'a>; 3]> {
    let (start, end) = sentence_gaps(piece)
        .into_iter()
        .find(|&(start, _)| start == head)?;
    (!glued_to_previous(&piece[end..])).then(|| {
        [
            Piece::Text(&piece[..start]),
            Piece::Gap(&piece[start..end]),
            Piece::Text(&piece[end..]),
        ]
    })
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
    // Other openings that keep the preceding sentence, besides CORRECTIONS.
    "no",
    "o sea no",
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
    super::plain::CORRECTIONS
        .iter()
        .chain(GLUE_OPENINGS)
        .any(|phrase| {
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

    #[test]
    fn no_correction_is_cut_away_from_a_sentence_already_cleaned() {
        for marker in super::super::plain::CORRECTIONS {
            let before = "Enviamos la propuesta el martes.";
            let correction = crate::output_rules::join::Casing::default().capitalise_start(marker);
            let whole = format!("{before} {correction}, el miércoles.");
            assert!(cut_after(&whole, before.len()).is_none(), "{whole}");
        }
    }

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

    fn sizes(pieces: &[Piece]) -> Vec<usize> {
        texts(pieces)
            .iter()
            .map(|text| text.split_whitespace().count())
            .collect()
    }

    #[test]
    fn a_sentence_or_two_is_one_piece() {
        let line = [sentence(12), sentence(12)].join(" ");
        assert_eq!(pieces(&line), [Piece::Text(&line)]);
    }

    #[test]
    fn a_line_is_cut_at_the_first_sentence_end_after_enough_words() {
        // Sentences of 10 words: a piece takes three of them.
        let line = vec![sentence(10); 8].join(" ");
        let found = pieces(&line);
        assert_eq!(joined(&found), line);
        assert_eq!(sizes(&found), [30, 30, 20]);
        assert!(found.contains(&Piece::Gap(" ")));
        // A long sentence is a piece of its own.
        let line = [sentence(40), sentence(5), sentence(30)].join(" ");
        assert_eq!(sizes(&pieces(&line)), [40, 35]);
    }

    #[test]
    fn after_the_release_a_short_line_is_one_piece() {
        let line = [sentence(20), sentence(20), sentence(20)].join(" ");
        assert_eq!(balanced(&line), [Piece::Text(&line)]);
    }

    #[test]
    fn after_the_release_a_long_line_is_cut_into_even_pieces() {
        // 160 words: four pieces of 40.
        let line = vec![sentence(20); 8].join(" ");
        let found = balanced(&line);
        assert_eq!(joined(&found), line);
        assert_eq!(sizes(&found), [40, 40, 40, 40]);
        // 900 words: six pieces of 150, two of them wait for a slot.
        let line = vec![sentence(30); 30].join(" ");
        assert_eq!(texts(&balanced(&line)).len(), 6);
        // Line breaks are cut all the same.
        assert_eq!(
            balanced("Hola.\nAdiós."),
            [
                Piece::Text("Hola."),
                Piece::Gap("\n"),
                Piece::Text("Adiós.")
            ]
        );
    }

    #[test]
    fn a_partial_transcript_is_cut_as_the_whole_one_as_far_as_it_goes() {
        let line = format!(
            "{} {} Nos vemos el lunes. No, perdón, el martes. {} {} Primero, esto. Segundo, lo otro. {}",
            sentence(14),
            sentence(9),
            sentence(20),
            sentence(3),
            sentence(26)
        );
        let whole = pieces(&line);
        // Every prefix that ends a sentence, as a transcript growing chunk
        // by chunk would be.
        for (start, _) in sentence_gaps(&line) {
            let partial = pieces(&line[..start]);
            let settled = &partial[..partial.len() - 1];
            assert_eq!(settled, &whole[..settled.len()], "cut at {start}");
        }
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
        for found in [texts(&pieces(&line)), texts(&balanced(&line))] {
            assert!(
                found
                    .iter()
                    .any(|piece| piece.contains("Nos vemos el lunes. No, perdón, el martes")),
                "{found:#?}"
            );
        }
    }

    #[test]
    fn a_spoken_list_stays_in_one_piece() {
        let line = format!(
            "{} Hay que hacer tres cosas. Primero, revisar el contrato. Segundo, llamar al gestor. Y tercero, enviar la factura. {}",
            sentence(34),
            sentence(34)
        );
        for found in [texts(&pieces(&line)), texts(&balanced(&line))] {
            assert!(
                found.iter().any(|piece| piece.contains(
                    "Hay que hacer tres cosas. Primero, revisar el contrato. Segundo, llamar al gestor. Y tercero, enviar la factura."
                )),
                "{found:#?}"
            );
        }
    }

    #[test]
    fn a_piece_is_cut_where_its_head_ends_a_sentence() {
        let piece = "Nos vemos el lunes. Trae la cena.";
        assert_eq!(
            cut_after(piece, 19),
            Some([
                Piece::Text("Nos vemos el lunes."),
                Piece::Gap(" "),
                Piece::Text("Trae la cena."),
            ])
        );
        // Not a sentence end, or a correction of what came before.
        assert_eq!(cut_after(piece, 9), None);
        assert_eq!(
            cut_after("Nos vemos el lunes. No, perdón, el martes.", 19),
            None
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
