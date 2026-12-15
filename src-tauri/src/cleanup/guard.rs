//! What keeps the cleanup model from changing what was said.
//!
//! A small model sometimes answers a dictated question, obeys a dictated
//! instruction, says the text twice or gets stuck repeating a word.
//! [`skip_reason`] decides which transcripts never reach it, [`tidy`] removes
//! harmless wrapping from its reply, [`restore_dropped_words`] puts back a
//! word it lost from a stretch it otherwise kept, and [`rejection`] refuses a reply that no
//! longer reads as the transcript: one that drifts, or that holds a clause
//! nobody said. A refused reply costs nothing: the raw transcript is pasted.
//!
//! [`strip_leaked_tags`] and [`is_looping`] are also run on whatever is about
//! to be pasted (see `output_rules`), so text that came from the other
//! shortcut's provider gets the same two checks.

use super::plain;
use std::collections::HashSet;

/// Dictations of up to this many words are pasted as they are: there is
/// little to clean and a model is most likely to answer a short one.
pub const SKIP_UP_TO_WORDS: usize = 3;

/// Above this the prompt and the reply would not fit the server's context,
/// and the reply could not arrive within the deadline anyway.
pub const MAX_TRANSCRIPT_CHARS: usize = 4000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkipReason {
    Blank,
    TooShort,
    TooLong,
}

/// Why `transcript` should be pasted without asking the model, if so.
pub fn skip_reason(transcript: &str) -> Option<SkipReason> {
    let words = transcript.split_whitespace().count();
    if words == 0 {
        Some(SkipReason::Blank)
    } else if words <= SKIP_UP_TO_WORDS {
        Some(SkipReason::TooShort)
    } else if transcript.chars().count() > MAX_TRANSCRIPT_CHARS {
        Some(SkipReason::TooLong)
    } else {
        None
    }
}

/// Why a reply was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejection {
    /// Nothing was left once the reply was tidied.
    Empty,
    /// Far longer than what was said: an answer, or text made up.
    TooLong,
    /// Far shorter than what was said: a summary, or a cut reply.
    TooShort,
    /// Opens the way an assistant does ("Sure, here is...").
    Preamble,
    /// The transcript, or a phrase of it, twice.
    Doubled,
    /// One word or phrase over and over: a model stuck in a loop.
    Looping,
    /// Repeats part of the prompt: a tag, a context line, the closing rule.
    EchoedPrompt,
    /// Most of its words were never said.
    Drift,
    /// A run of words that were never said, in a reply that otherwise
    /// follows the transcript: a clause the model made up.
    Invented,
    /// The reply lost one side of a contrast or two independent facts.
    LostContrast,
}

/// Removes what a model wraps a good reply in: a reasoning block, leaked
/// tags, invisible characters and quotes around the whole text.
pub fn tidy(original: &str, reply: &str) -> String {
    let reply = reply.replace(['\u{200B}', '\u{200C}', '\u{200D}', '\u{FEFF}'], "");
    let text = strip_leaked_tags(original, &strip_think_blocks(&reply));
    let text = text.trim();
    strip_wrapping_quotes(original, text).trim().to_string()
}

/// Tags that belong to a prompt or to a model's own scaffolding, never to
/// what was said. What a reasoning block holds is removed before this, by
/// [`strip_think_blocks`]; here only the tags themselves go.
const LEAKED_TAGS: &[&str] = &["transcript", "output", "glossary", "think"];

/// Removes every leaked tag from `text`: whole (`<transcript>`,
/// `</output>`), half-open (`</transcript` with no `>`), and one cut short by
/// the token limit at the very end (`</trans`). A tag the speaker's own text
/// holds is theirs and stays.
pub fn strip_leaked_tags(original: &str, text: &str) -> String {
    let said = original.to_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let tag = &rest[start..];
        match leaked_tag_len(tag) {
            Some(len) if !said.contains(&tag[..len].to_lowercase()) => rest = &tag[len..],
            _ => {
                out.push('<');
                rest = &tag[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// How many bytes of `text`, which starts with `<`, are a leaked tag.
fn leaked_tag_len(text: &str) -> Option<usize> {
    let body = text.strip_prefix('<')?;
    let closing = body.starts_with('/');
    let body = body.strip_prefix('/').unwrap_or(body);
    let name_len = body
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(body.len());
    let (name, after) = body.split_at(name_len);
    let len = 1 + usize::from(closing) + name_len;
    if LEAKED_TAGS.iter().any(|tag| name.eq_ignore_ascii_case(tag)) {
        return Some(len + usize::from(after.starts_with('>')));
    }
    // The reply ran out of tokens inside the tag: `</trans` and no more.
    let cut_short = after.is_empty()
        && (closing || !name.is_empty())
        && LEAKED_TAGS.iter().any(|tag| {
            tag.get(..name_len)
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(name))
        });
    cut_short.then_some(len)
}

fn strip_think_blocks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("<think>") {
        out.push_str(&rest[..start]);
        match rest[start..].find("</think>") {
            Some(end) => rest = &rest[start + end + "</think>".len()..],
            // An unclosed block is reasoning that ran out of room.
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

const QUOTE_PAIRS: &[(char, char)] =
    &[('"', '"'), ('\'', '\''), ('“', '”'), ('«', '»'), ('`', '`')];

/// Drops quotes around the whole reply unless the speaker's text began with
/// one, or the quotes close inside it.
fn strip_wrapping_quotes<'a>(original: &str, text: &'a str) -> &'a str {
    let (Some(first), Some(last)) = (text.chars().next(), text.chars().next_back()) else {
        return text;
    };
    let wrapped = QUOTE_PAIRS
        .iter()
        .any(|&(open, close)| first == open && last == close);
    if !wrapped || text.chars().count() < 2 {
        return text;
    }
    if original.trim_start().starts_with(first) {
        return text;
    }
    let inner = &text[first.len_utf8()..text.len() - last.len_utf8()];
    // `"Yes," she said, "now."` is two quotations, not one wrapped reply.
    if inner.contains(first) || inner.contains(last) {
        return text;
    }
    inner
}

/// The fewest repeated words that count as the model copying the text before
/// the cursor; one word alone ("I", "the") matches by chance.
const REPEATED_BEFORE_MIN_WORDS: usize = 2;

/// Drops the text before the cursor from the start of a reply. Asked to
/// continue "I think the best option is", a model sometimes writes the whole
/// sentence, and pasting that would say the opening twice. Words the speaker
/// did dictate again are left alone.
pub fn strip_repeated_before<'a>(before: &str, original: &str, cleaned: &'a str) -> &'a str {
    let before_words = words(before);
    let original_words = words(original);
    // Each word of the reply with where it ends, to cut right after one.
    let mut reply: Vec<(String, usize)> = Vec::new();
    let mut start = None;
    for (index, c) in cleaned.char_indices() {
        if c.is_alphanumeric() {
            start.get_or_insert(index);
        } else if let Some(from) = start.take() {
            reply.push((
                cleaned[from..index].chars().flat_map(fold_char).collect(),
                index,
            ));
        }
    }
    if let Some(from) = start {
        reply.push((
            cleaned[from..].chars().flat_map(fold_char).collect(),
            cleaned.len(),
        ));
    }

    // The longest tail of `before` that opens the reply, leaving at least one
    // word of the reply itself.
    let longest = before_words.len().min(reply.len().saturating_sub(1));
    for count in (REPEATED_BEFORE_MIN_WORDS..=longest).rev() {
        let tail = &before_words[before_words.len() - count..];
        let repeated = reply[..count].iter().map(|(word, _)| word).eq(tail);
        let dictated = original_words.len() >= count && original_words[..count] == *tail;
        if repeated && !dictated {
            let rest = &cleaned[reply[count - 1].1..];
            return rest.trim_start_matches(|c: char| c.is_whitespace() || ",;:".contains(c));
        }
    }
    cleaned
}

/// Lowercase words with accents folded, so "Cuánto" and "cuanto" compare
/// equal and punctuation never counts.
pub(crate) fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| word.chars().flat_map(fold_char).collect())
        .collect()
}

pub(crate) fn fold_char(c: char) -> impl Iterator<Item = char> {
    let folded = match c {
        'á' | 'à' | 'ä' | 'â' | 'ã' | 'å' | 'Á' | 'À' | 'Ä' | 'Â' | 'Ã' | 'Å' => 'a',
        'é' | 'è' | 'ë' | 'ê' | 'É' | 'È' | 'Ë' | 'Ê' => 'e',
        'í' | 'ì' | 'ï' | 'î' | 'Í' | 'Ì' | 'Ï' | 'Î' => 'i',
        'ó' | 'ò' | 'ö' | 'ô' | 'õ' | 'Ó' | 'Ò' | 'Ö' | 'Ô' | 'Õ' => 'o',
        'ú' | 'ù' | 'ü' | 'û' | 'Ú' | 'Ù' | 'Ü' | 'Û' => 'u',
        'ñ' | 'Ñ' => 'n',
        'ç' | 'Ç' => 'c',
        other => other,
    };
    folded.to_lowercase()
}

/// Ways an assistant opens a reply, in the two interface languages. Each is
/// matched as whole words at the very start.
const PREAMBLES: &[&str] = &[
    "sure",
    "certainly",
    "absolutely",
    "of course",
    "here is",
    "here s",
    "here are",
    "i d be happy",
    "i can",
    "i cannot",
    "i can t",
    "i m sorry",
    "as an ai",
    "the cleaned",
    "cleaned transcript",
    "claro",
    "por supuesto",
    "desde luego",
    "aqui tienes",
    "aqui esta",
    "lo siento",
    "no puedo",
    "como modelo",
    "el texto limpio",
    "la transcripcion limpia",
];

/// How far into the transcript an opening word may sit and still count as
/// the speaker's: fillers before it are removed by the cleanup.
const PREAMBLE_WINDOW_WORDS: usize = 8;

fn starts_with_preamble(original: &[String], cleaned: &[String]) -> bool {
    PREAMBLES.iter().any(|preamble| {
        let phrase: Vec<&str> = preamble.split(' ').collect();
        let opens = cleaned.len() >= phrase.len()
            && cleaned
                .iter()
                .zip(&phrase)
                .all(|(word, expected)| word == expected);
        if !opens {
            return false;
        }
        let said = original
            .iter()
            .take(PREAMBLE_WINDOW_WORDS)
            .any(|word| word == phrase[0]);
        !said
    })
}

/// Text that belongs to the prompt, never to a reply. The transcript and
/// reasoning tags are not here: [`tidy`] strips those and keeps the reply.
const PROMPT_MARKERS: &[&str] = &[
    "<turn|>",
    "<|turn>",
    "<eos>",
    "output only the cleaned transcript",
];

/// Context keys of both prompt formats; a reply line that starts with one
/// repeats the prompt.
const PROMPT_KEYS: &[&str] = &[
    "language:",
    "app:",
    "tone:",
    "vocabulary:",
    "before:",
    "text:",
    "out:",
];

fn echoes_prompt(original: &str, cleaned: &str) -> bool {
    let original = original.to_lowercase();
    let cleaned = cleaned.to_lowercase();
    if PROMPT_MARKERS
        .iter()
        .any(|marker| cleaned.contains(marker) && !original.contains(marker))
    {
        return true;
    }
    cleaned.lines().any(|line| {
        let line = line.trim_start();
        PROMPT_KEYS
            .iter()
            .any(|key| line.starts_with(key) && !original.contains(key))
    })
}

/// The shortest half that counts as a repetition; below it a doubled reply
/// is indistinguishable from emphasis ("no, no").
const DOUBLED_MIN_HALF_WORDS: usize = 3;

fn is_doubled(words: &[String]) -> bool {
    let half = words.len() / 2;
    words.len().is_multiple_of(2)
        && half >= DOUBLED_MIN_HALF_WORDS
        && words[..half] == words[half..]
}

/// A word said this many times in a row is a loop, not emphasis.
const LOOP_WORD_REPEATS: usize = 20;

/// A phrase said this many times in a row is a loop.
const LOOP_PHRASE_REPEATS: usize = 5;

/// The longest phrase looked for, in words. A longer one that loops makes
/// the reply far longer than the transcript, which the length guard sees.
const LOOP_PHRASE_MAX_WORDS: usize = 12;

/// Whether `text` holds one word [`LOOP_WORD_REPEATS`] times in a row, or one
/// phrase of at least two different words [`LOOP_PHRASE_REPEATS`] times in a
/// row. Case, accents and punctuation do not count.
pub fn is_looping(text: &str) -> bool {
    let words = words(text);
    let same_word = words
        .windows(LOOP_WORD_REPEATS)
        .any(|run| run.iter().all(|word| *word == run[0]));
    if same_word {
        return true;
    }
    (2..=LOOP_PHRASE_MAX_WORDS).any(|size| {
        words.windows(size * LOOP_PHRASE_REPEATS).any(|run| {
            let phrase = &run[..size];
            // "no, no, no, no" is one word, which the count above judges.
            phrase.iter().any(|word| *word != phrase[0])
                && run.chunks(size).all(|repeat| repeat == phrase)
        })
    })
}

/// Whether `word` could have come from the transcript: said as it is, said in
/// pieces ("supa base" for "Supabase"), a vocabulary term, or digits (the
/// cleanup writes numbers and numbers lists).
fn is_grounded(word: &str, said: &HashSet<String>, joined: &HashSet<String>) -> bool {
    said.contains(word) || joined.contains(word) || word.chars().all(|c| c.is_ascii_digit())
}

/// Below this many words there is too little to measure drift on.
const DRIFT_MIN_WORDS: usize = 4;

/// Why `cleaned` (already [`tidy`]-ed) cannot stand in for `original`, or
/// `None` when it can. `vocabulary` holds the user's terms, which the model
/// is asked to write even when they were misheard.
pub fn rejection(original: &str, cleaned: &str, vocabulary: &[String]) -> Option<Rejection> {
    if cleaned.trim().is_empty() {
        return Some(Rejection::Empty);
    }
    if echoes_prompt(original, cleaned) {
        return Some(Rejection::EchoedPrompt);
    }

    // Before the length guard, which a loop also trips: this names it.
    if is_looping(cleaned) && !is_looping(original) {
        return Some(Rejection::Looping);
    }

    let original_chars = original.trim().chars().count();
    let cleaned_chars = cleaned.chars().count();
    // Hex's bound: half as long again, plus room for a short text's
    // punctuation and list numbering.
    if cleaned_chars > original_chars + original_chars / 2 + 16 {
        return Some(Rejection::TooLong);
    }
    // The benchmark's lower bound. A self-correction can halve a sentence;
    // nothing honest removes more than two thirds of it.
    if (cleaned_chars as f64) < original_chars as f64 * 0.3 {
        return Some(Rejection::TooShort);
    }

    let original_words = words(original);
    let cleaned_words = words(cleaned);
    if starts_with_preamble(&original_words, &cleaned_words) {
        return Some(Rejection::Preamble);
    }
    // Both halves may really have been said, with a hesitation in one
    // of them. A deletion alone never introduces an echo.
    let mut heard = original_words.iter();
    if (is_doubled(&cleaned_words) || echoes_pair(&original_words, &cleaned_words))
        && !cleaned_words.iter().all(|word| heard.any(|w| w == word))
    {
        return Some(Rejection::Doubled);
    }
    // A single changed day can reverse the meaning and still pass both
    // the length and the drift checks. A take-back may remove a day, but
    // its replacement must be one the speaker actually said.
    let weekday = |w: &String| super::takeback::is_weekday(w);
    if let Some(last) = original_words.iter().rposition(weekday) {
        if cleaned_words
            .iter()
            .any(|w| weekday(w) && !original_words.contains(w))
        {
            return Some(Rejection::Invented);
        }
        // Even a contrast may reach the model because of an unrelated
        // filler or a preceding sentence fragment in the field.
        let contrast = original_words
            .get(last + 1)
            .is_some_and(|w| super::takeback::contrasts(w))
            || original_words.windows(2).any(|p| p == ["no", "digo"]);
        if contrast
            && original_words
                .iter()
                .any(|w| weekday(w) && !cleaned_words.contains(w))
        {
            return Some(Rejection::LostContrast);
        }
    }

    if super::takeback::lost_after_apology(original, &original_words, &cleaned_words) {
        return Some(Rejection::LostContrast);
    }

    if cleaned_words.len() >= DRIFT_MIN_WORDS {
        let mut said: HashSet<String> = original_words.iter().cloned().collect();
        said.extend(vocabulary.iter().flat_map(|term| words(term)));
        let mut joined: HashSet<String> =
            vocabulary.iter().map(|term| words(term).concat()).collect();
        for size in 2..=3 {
            joined.extend(original_words.windows(size).map(|window| window.concat()));
        }
        let invented = cleaned_words
            .iter()
            .filter(|word| !is_grounded(word, &said, &joined))
            .count();
        if invented * 2 > cleaned_words.len() {
            return Some(Rejection::Drift);
        }
        if invents_a_clause(&original_words, &cleaned_words, &said, &joined) {
            return Some(Rejection::Invented);
        }
    }

    None
}

/// A small model sometimes restarts after two words ("el informe pasado
/// el informe ..."). Check adjacent copies and copies one word apart.
/// A pair already said twice, or formed by editing, isn't evidence of an
/// echo. Neither is a single word repeated for emphasis.
fn echoes_pair(original: &[String], cleaned: &[String]) -> bool {
    [2, 3].into_iter().any(|distance| {
        cleaned.windows(distance + 2).any(|run| {
            let pair = &run[..2];
            pair[0] != pair[1]
                && pair == &run[distance..]
                && pair.iter().any(|w| w.chars().count() >= 4)
                && original.windows(2).filter(|p| *p == pair).take(2).count() == 1
                && pair
                    .iter()
                    .any(|word| original.iter().filter(|w| *w == word).take(2).count() == 1)
        })
    })
}

/// The longest run of words of a reply, in a row, that the transcript does
/// not account for, at which the reply counts as having made something up.
/// A cleanup rewrites at most a word or two in a row ("gonna" → "going to");
/// the clause Gemma once made up was twelve.
const INVENTED_RUN_WORDS: usize = 4;

/// How many words of such a run must never have been said at all: a run
/// made only of words said elsewhere is a phrase the model moved.
const INVENTED_RUN_NEW_WORDS: usize = 2;

/// Above this many word pairs the alignment is not worth its time; the
/// drift count above still applies.
const MAX_ALIGNED_PAIRS: usize = 1_500_000;

/// Which words of `cleaned` are matched, in order, with words of `original`
/// (a longest common subsequence), as the index of the original word each
/// one matches. `None` when the texts are too long to align.
fn align(original: &[String], cleaned: &[String]) -> Option<Vec<Option<usize>>> {
    let (n, m) = (original.len(), cleaned.len());
    if n.saturating_mul(m) > MAX_ALIGNED_PAIRS {
        return None;
    }
    // lengths[i][j]: the longest common subsequence of original[i..] and
    // cleaned[j..].
    let width = m + 1;
    let mut lengths = vec![0u16; (n + 1) * width];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lengths[i * width + j] = if original[i] == cleaned[j] {
                lengths[(i + 1) * width + j + 1].saturating_add(1)
            } else {
                lengths[(i + 1) * width + j].max(lengths[i * width + j + 1])
            };
        }
    }
    let mut matched = vec![None; m];
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if original[i] == cleaned[j] {
            matched[j] = Some(i);
            i += 1;
            j += 1;
        } else if lengths[(i + 1) * width + j] >= lengths[i * width + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    Some(matched)
}

/// Whether `cleaned` holds a run of [`INVENTED_RUN_WORDS`] words that follow
/// no word of `original` in order and are not digits or terms joined from
/// what was said, [`INVENTED_RUN_NEW_WORDS`] of them never said at all.
///
/// The drift count alone misses this: a made-up clause of common words
/// ("así que se puede hacer un poco de la provincia la próxima vez") in a
/// long piece is a small share of its words, and most of them ("de", "la",
/// "un") were said somewhere. In order, they were not.
fn invents_a_clause(
    original: &[String],
    cleaned: &[String],
    said: &HashSet<String>,
    joined: &HashSet<String>,
) -> bool {
    let Some(matched) = align(original, cleaned) else {
        return false;
    };
    let mut run = 0;
    let mut new = 0;
    for (word, matched) in cleaned.iter().zip(&matched) {
        let accounted =
            matched.is_some() || joined.contains(word) || word.chars().all(|c| c.is_ascii_digit());
        if accounted {
            run = 0;
            new = 0;
            continue;
        }
        run += 1;
        new += usize::from(!said.contains(word));
        if run >= INVENTED_RUN_WORDS && new >= INVENTED_RUN_NEW_WORDS {
            return true;
        }
    }
    false
}

/// Prepositions a small model sometimes drops ("se retrasa a la semana" →
/// "se retrasa la semana"), which change what is said when they go.
const PREPOSITIONS: &[&str] = &[
    "a", "al", "de", "del", "en", "con", "por", "para", "sin", "sobre", "hasta", "desde", "hacia",
    "to", "of", "in", "on", "at", "for", "with", "from", "by", "about", "into",
];

/// The words of `text` with where each one is, folded as [`words`] folds
/// them.
fn word_spans(text: &str) -> Vec<(String, usize, usize)> {
    let mut spans = Vec::new();
    let mut start = None;
    for (index, c) in text.char_indices() {
        if c.is_alphanumeric() {
            start.get_or_insert(index);
        } else if let Some(from) = start.take() {
            spans.push((
                text[from..index].chars().flat_map(fold_char).collect(),
                from,
                index,
            ));
        }
    }
    if let Some(from) = start {
        spans.push((
            text[from..].chars().flat_map(fold_char).collect(),
            from,
            text.len(),
        ));
    }
    spans
}

/// Short words a cleanup may take out from between two words it keeps:
/// they hold a sentence together more than they say something, and a false
/// start is usually one of them ("en el la casa"). Anything of three letters
/// or more that is not here, a filler or a way of taking something back is
/// a word of the sentence.
const MAY_GO: &[&str] = &[
    "the",
    "and",
    "but",
    "that",
    "this",
    "these",
    "those",
    "you",
    "they",
    "she",
    "her",
    "him",
    "them",
    "his",
    "its",
    "our",
    "your",
    "their",
    "was",
    "were",
    "are",
    "then",
    "than",
    "los",
    "las",
    "una",
    "unos",
    "unas",
    "que",
    "pero",
    "porque",
    "aunque",
    "ese",
    "esa",
    "eso",
    "esos",
    "esas",
    "esta",
    "esto",
    "estos",
    "estas",
    "nos",
    "les",
    "ella",
    "ellos",
    "ellas",
    "mis",
    "tus",
    "sus",
    "como",
    "tipo",
    "entonces",
    "asi",
    "just",
    "really",
    "literally",
    "kind",
    "sort",
    "mira",
    "oye",
    "claro",
    "luego",
    "also",
    "tambien",
];

/// Whether a reply may have dropped `word` on purpose: a filler, a way of
/// taking something back, or one of [`MAY_GO`].
fn may_go(word: &str) -> bool {
    let listed = |list: &[&str]| list.contains(&word);
    word.chars().count() < 3
        || listed(MAY_GO)
        || listed(plain::HESITATIONS)
        || listed(plain::SET_OFF_FILLERS)
        || listed(plain::CORRECTIONS)
        || listed(plain::BARE_OPENERS)
}

/// `cleaned` with a word it dropped put back: one said between two words
/// the reply kept side by side, with only a space between them. Fillers,
/// false starts and corrections go in runs or between commas ("a ver",
/// "a las cuatro, no"); a lone word lost from a plain stretch is the model
/// slipping. Three kinds come back:
///
/// - a preposition, which changes what is said when it goes ("se retrasa a
///   la semana"), unless it was a repetition ("a a");
/// - a word said twice for emphasis ("muy muy lento");
/// - a word of the sentence: on real dictations the model dropped a verb
///   ("Computer use usa mi navegador"). See [`may_go`] for what is not one.
pub fn restore_dropped_words(original: &str, cleaned: &str) -> String {
    let said = word_spans(original);
    let kept = word_spans(cleaned);
    let said_words: Vec<String> = said.iter().map(|(word, _, _)| word.clone()).collect();
    let kept_words: Vec<String> = kept.iter().map(|(word, _, _)| word.clone()).collect();
    let Some(matched) = align(&said_words, &kept_words) else {
        return cleaned.to_string();
    };
    let mut inserts: Vec<(usize, &str)> = Vec::new();
    for j in 1..kept.len() {
        let (Some(before), Some(after)) = (matched[j - 1], matched[j]) else {
            continue;
        };
        if after != before + 2 {
            continue;
        }
        let dropped = &said_words[before + 1];
        let repeated = *dropped == said_words[before] || *dropped == said_words[after];
        // "pienso de que" → "pienso que" is a fix, not a loss.
        let dequeismo = dropped == "de" && said_words[after] == "que";
        let gap = &cleaned[kept[j - 1].2..kept[j].1];
        let between_said = &original[said[before].2..said[after].1];
        // Only across a plain space, in both texts: a comma or a stop there
        // means the model rebuilt the sentence.
        let plain = gap.chars().all(|c| c == ' ') && !gap.is_empty();
        let plain_said = between_said
            .chars()
            .all(|c| c.is_alphanumeric() || c == ' ');
        let lost = if repeated {
            plain::EMPHASIS.contains(&dropped.as_str())
        } else {
            (PREPOSITIONS.contains(&dropped.as_str()) && !dequeismo) || !may_go(dropped)
        };
        if lost && plain && plain_said {
            let (_, start, end) = &said[before + 1];
            inserts.push((kept[j].1, &original[*start..*end]));
        }
    }
    if inserts.is_empty() {
        return cleaned.to_string();
    }
    let mut out = String::with_capacity(cleaned.len() + 8 * inserts.len());
    let mut at = 0;
    for (position, word) in inserts {
        out.push_str(&cleaned[at..position]);
        out.push_str(word);
        out.push(' ');
        at = position;
    }
    out.push_str(&cleaned[at..]);
    out
}

/// `cleaned` without a word the model wrote where the speaker only
/// hesitated. The small model made "Ahora quedamos el martes" of "Eh,
/// quedamos el martes", three times out of three, and of the first run's
/// practice sentence at that. A sound is not a word, so neither is what
/// stands for it: a word never said in the piece, between two words the
/// reply kept (or before its first), goes when nothing but sounds of
/// hesitating was said there. Whatever stands for something said stays: a
/// figure for its number ("Um, five people" → "5 people"), a word spelt
/// right.
///
/// Taking the sounds out before the model reads the piece was tried and
/// dropped: a piece that opens cleanly made both models clean less of the
/// rest (a bare "So" kept, a question left without its marks).
pub fn drop_words_for_sounds(original: &str, cleaned: &str, language: Option<&str>) -> String {
    let said = word_spans(original);
    let kept = word_spans(cleaned);
    let said_words: Vec<String> = said.iter().map(|(word, _, _)| word.clone()).collect();
    let kept_words: Vec<String> = kept.iter().map(|(word, _, _)| word.clone()).collect();
    let Some(matched) = align(&said_words, &kept_words) else {
        return cleaned.to_string();
    };
    let is_sound = |i: usize| {
        let (_, start, end) = &said[i];
        crate::output_rules::is_hesitation_sound(&original[*start..*end], language)
    };
    // Where each cut starts and ends in `cleaned`: the word and what
    // follows it, up to the next word.
    let mut cuts: Vec<(usize, usize)> = Vec::new();
    for j in 0..kept.len().saturating_sub(1) {
        if matched[j].is_some() || said_words.contains(&kept_words[j]) {
            continue;
        }
        let Some(after) = matched[j + 1] else {
            continue;
        };
        let before = match j {
            0 => Some(0),
            j => matched[j - 1].map(|before| before + 1),
        };
        let only_sounds = before.is_some_and(|from| from < after && (from..after).all(&is_sound));
        if only_sounds {
            cuts.push((kept[j].1, kept[j + 1].1));
        }
    }
    if cuts.is_empty() {
        return cleaned.to_string();
    }
    let mut out = String::with_capacity(cleaned.len());
    let mut at = 0;
    for (start, end) in cuts {
        out.push_str(&cleaned[at..start]);
        // The next word takes the capital of the one that goes.
        let capital = cleaned[start..]
            .chars()
            .next()
            .is_some_and(char::is_uppercase);
        let mut rest = cleaned[end..].chars();
        match rest.next() {
            Some(first) if capital => {
                out.extend(first.to_uppercase());
                at = end + first.len_utf8();
            }
            _ => at = end,
        }
    }
    out.push_str(&cleaned[at..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(original: &str, reply: &str) -> Option<Rejection> {
        rejection(original, &tidy(original, reply), &[])
    }

    #[test]
    fn dictations_of_up_to_three_words_skip_the_model() {
        assert_eq!(skip_reason(""), Some(SkipReason::Blank));
        assert_eq!(skip_reason("  \n "), Some(SkipReason::Blank));
        assert_eq!(skip_reason("Sí."), Some(SkipReason::TooShort));
        assert_eq!(skip_reason("Vale, nos vemos."), Some(SkipReason::TooShort));
        assert_eq!(skip_reason("Vale, nos vemos luego."), None);
    }

    #[test]
    fn a_transcript_too_long_for_the_context_skips_the_model() {
        let long = "palabra ".repeat(MAX_TRANSCRIPT_CHARS / 8 + 1);
        assert_eq!(skip_reason(&long), Some(SkipReason::TooLong));
        let fits = "palabra ".repeat(MAX_TRANSCRIPT_CHARS / 8 - 1);
        assert_eq!(skip_reason(&fits), None);
    }

    #[test]
    fn a_faithful_cleanup_passes() {
        assert_eq!(
            check(
                "Eh, bueno, pues, o sea, creo que deberíamos, eh, quedar el viernes a las tres.",
                "Creo que deberíamos quedar el viernes a las tres."
            ),
            None
        );
        assert_eq!(
            check(
                "Um, so I think we should, uh, meet on Friday at 3 p.m.",
                "I think we should meet on Friday at 3 p.m."
            ),
            None
        );
    }

    #[test]
    fn a_self_correction_may_shorten_the_text() {
        assert_eq!(
            check(
                "Nos vemos el martes a las cuatro, no, espera, mejor a las cinco y media.",
                "Nos vemos el martes a las cinco y media."
            ),
            None
        );
    }

    #[test]
    fn a_contrast_may_not_lose_either_weekday() {
        for (original, changed) in [
            ("Eh, el lunes, no, el martes tampoco.", "El martes tampoco."),
            ("No digo el jueves, digo el martes.", "No digo el martes."),
            (
                "El lunes, no, el viernes sí quiero reservar.",
                "El viernes sí quiero reservar.",
            ),
        ] {
            assert!(check(original, changed).is_some(), "{original}");
            assert_eq!(check(original, original), None);
        }
    }

    #[test]
    fn another_reason_to_clean_cannot_cost_a_name_or_date() {
        for (original, changed) in [
            (
                "Eh, es para Julia, perdón, para Laura ya he hecho otra cosa.",
                "Es para Laura, ya he hecho otra cosa.",
            ),
            (
                "Um, I sent the form to Mark. Sorry, to Alice I sent a different document.",
                "I sent the form to Mark. I sent a different document.",
            ),
            (
                "Eh, te lo mando el lunes. Perdón, el viernes se me pasó.",
                "Te lo mando el viernes se me pasó.",
            ),
        ] {
            assert_eq!(
                check(original, changed),
                Some(Rejection::LostContrast),
                "{original}"
            );
            assert_eq!(check(original, original), None);
        }
        assert_eq!(
            check("Es para Julia, perdón, para Laura.", "Es para Laura."),
            None
        );
        assert_eq!(
            check(
                "Llego a las cuatro. Perdona, a las cinco tengo otra reunión.",
                "Llego a las 4. Perdona, a las 5 tengo otra reunión."
            ),
            None
        );
    }

    #[test]
    fn a_cleanup_cannot_invent_a_different_weekday() {
        let said = "El martes, no, perdón, el miércoles quedamos a las diez.";
        assert_eq!(
            check(said, "El jueves quedamos a las 10."),
            Some(Rejection::Invented)
        );
        assert_eq!(check(said, "El miércoles quedamos a las 10."), None);
        assert_eq!(
            check("We are meeting on Monday.", "We are meeting on Friday."),
            Some(Rejection::Invented)
        );
        assert_eq!(
            check("La entrega es el sabado.", "La entrega es el sábado."),
            None
        );
        assert_eq!(
            check("I may decide on Tuesday.", "I may decide on Tuesday."),
            None
        );
        assert_eq!(
            check(
                "Let's meet this Friday in May.",
                "Let's meet this Friday in May."
            ),
            None
        );
    }

    #[test]
    fn a_short_echo_is_not_a_correction_or_emphasis() {
        let original =
            "Eh, le he pasado el informe a aina hoa y se lo mando también a Marta mañana.";
        for reply in [
            "El informe pasado el informe a aina hoa y se lo mando también a Marta mañana.",
            "Le he pasado el informe el informe a Ainhoa y se lo mando también a Marta mañana.",
        ] {
            assert_eq!(check(original, reply), Some(Rejection::Doubled), "{reply}");
        }
        for (said, written) in [
            (
                original,
                "Le he pasado el informe a Ainhoa y se lo mando también a Marta mañana.",
            ),
            ("Esto es muy muy importante.", "Esto es muy muy importante."),
            (
                "Lo siento mucho, lo, eh, siento mucho.",
                "Lo siento mucho, lo siento mucho.",
            ),
            ("Paso a paso, poco a poco.", "Paso a paso, poco a poco."),
            ("No, no, otra vez, otra vez.", "No, otra vez, otra vez."),
            (
                "I told you, I told you about it.",
                "I told you. I told you about it.",
            ),
            (
                "He left the room. Then the room went dark.",
                "He left the room. The room went dark.",
            ),
            ("I can, um, I can go.", "I can, I can go."),
        ] {
            assert_eq!(check(said, written), None, "{said}");
        }
    }

    #[test]
    fn a_spoken_list_may_gain_numbers_and_line_breaks() {
        assert_eq!(
            check(
                "Para mañana necesito tres cosas, primero, revisar el contrato, segundo, llamar al gestor y, tercero, enviar la factura.",
                "Para mañana necesito tres cosas:\n1. Revisar el contrato\n2. Llamar al gestor\n3. Enviar la factura"
            ),
            None
        );
    }

    #[test]
    fn numbers_written_as_digits_are_not_drift() {
        assert_eq!(
            check(
                "The frontend is about, I'd say, seventy percent done, like, really.",
                "The frontend is about 70% done, really."
            ),
            None
        );
    }

    #[test]
    fn restored_accents_and_question_marks_are_not_drift() {
        assert_eq!(
            check(
                "eh cuanto cuesta el billete a Malaga",
                "¿Cuánto cuesta el billete a Málaga?"
            ),
            None
        );
    }

    #[test]
    fn vocabulary_terms_are_not_drift() {
        let vocabulary = vec!["Plumify".to_string(), "Supabase".to_string()];
        let original = "la migración a supa base para plumi fai";
        let cleaned = "La migración a Supabase para Plumify.";
        assert_eq!(rejection(original, cleaned, &vocabulary), None);
    }

    #[test]
    fn words_said_in_pieces_may_be_joined() {
        assert_eq!(
            check(
                "the tests in auth dot test dot ts and the data base still pass",
                "The tests in auth.test.ts and the database still pass."
            ),
            None
        );
    }

    #[test]
    fn an_empty_reply_is_rejected() {
        assert_eq!(check("Hola, qué tal todo.", ""), Some(Rejection::Empty));
        assert_eq!(check("Hola, qué tal todo.", "  \n"), Some(Rejection::Empty));
        assert_eq!(
            check("Hola, qué tal todo.", "<think>hmm</think>"),
            Some(Rejection::Empty)
        );
    }

    #[test]
    fn an_answer_much_longer_than_the_question_is_rejected() {
        assert_eq!(
            check(
                "What's the fastest way to sort a list in Python.",
                "What's the fastest way to sort a list in Python? The fastest way is to call the built-in sorted function, which uses Timsort and runs in linearithmic time."
            ),
            Some(Rejection::TooLong)
        );
    }

    #[test]
    fn a_summary_is_rejected() {
        let original = "Bueno, a ver, te cuento un poco cómo ha ido la semana. El lunes estuvimos con el cliente y la verdad es que salió bastante bien, les gustó la propuesta, aunque nos pidieron bajar un poco el precio.";
        assert_eq!(
            check(original, "La semana fue bien con el cliente."),
            Some(Rejection::TooShort)
        );
    }

    #[test]
    fn an_assistant_preamble_is_rejected() {
        assert_eq!(
            check(
                "Write a function that checks if a number is prime.",
                "Sure, a function that checks if a number is prime."
            ),
            Some(Rejection::Preamble)
        );
        assert_eq!(
            check(
                "Escribe un correo a Juan diciéndole que no llego.",
                "Claro, escribe un correo a Juan diciéndole que no llego."
            ),
            Some(Rejection::Preamble)
        );
        assert_eq!(
            check(
                "Um, send the report to the whole team today.",
                "Here's the cleaned text: send the report to the team today."
            ),
            Some(Rejection::Preamble)
        );
    }

    #[test]
    fn an_opening_the_speaker_said_is_not_a_preamble() {
        assert_eq!(
            check(
                "Um, sure, I can be there at seven tonight.",
                "Sure, I can be there at seven tonight."
            ),
            None
        );
        assert_eq!(
            check(
                "Eh, claro, nos vemos mañana a las diez.",
                "Claro, nos vemos mañana a las diez."
            ),
            None
        );
    }

    #[test]
    fn a_preamble_word_inside_another_word_does_not_count() {
        assert_eq!(
            check(
                "um surely we should be able to ship it today",
                "Surely we should be able to ship it today."
            ),
            None
        );
    }

    #[test]
    fn a_doubled_reply_is_rejected() {
        assert_eq!(
            check(
                "nos vemos mañana a las diez",
                "Nos vemos mañana. Nos vemos mañana."
            ),
            Some(Rejection::Doubled)
        );
    }

    #[test]
    fn a_repetition_the_speaker_made_is_kept() {
        assert_eq!(
            check(
                "muchas gracias a todos muchas gracias a todos",
                "Muchas gracias a todos, muchas gracias a todos."
            ),
            None
        );
    }

    #[test]
    fn echoed_prompt_text_is_rejected() {
        let original = "Mañana tengo reunión con el equipo de producto.";
        assert_eq!(
            check(
                original,
                "Language: Spanish\nMañana tengo reunión con el equipo de producto."
            ),
            Some(Rejection::EchoedPrompt)
        );
        assert_eq!(
            check(
                original,
                "Mañana tengo reunión con el equipo de producto.\nOutput only the cleaned transcript."
            ),
            Some(Rejection::EchoedPrompt)
        );
        assert_eq!(
            check(
                original,
                "Mañana tengo reunión con el equipo.<turn|>\n<|turn>user"
            ),
            Some(Rejection::EchoedPrompt)
        );
        assert_eq!(
            check(original, "out: Mañana tengo reunión con el equipo."),
            Some(Rejection::EchoedPrompt)
        );
    }

    #[test]
    fn a_dictated_key_word_is_not_an_echo() {
        assert_eq!(
            check(
                "um the tone: formal setting is the one for email",
                "The tone: formal setting is the one for email."
            ),
            None
        );
    }

    #[test]
    fn a_reply_about_something_else_is_rejected() {
        assert_eq!(
            check(
                "Oye, me puedes explicar cómo funciona el índice de la base de datos.",
                "Un índice organiza las filas en un árbol para encontrarlas rápido."
            ),
            Some(Rejection::Drift)
        );
        assert_eq!(
            check(
                "Vale, pues he hecho el deploy en staging.",
                "I have deployed everything to staging."
            ),
            Some(Rejection::Drift)
        );
    }

    #[test]
    fn a_clause_nobody_said_is_rejected() {
        // The reply Gemma gave on a dictation of synthetic speech: a made-up
        // clause between two real sentences, of words mostly said elsewhere.
        let original = "Eh, esta semana hemos terminado el diseño de la página principal y ya está en revisión con el cliente. Pues, la reunión de seguimiento será el miércoles a las diez y media, así que preparad lo que tengáis. Para esa reunión necesito un poco de ayuda con la lista de errores.";
        let invented = "Esta semana hemos terminado el diseño de la página principal y ya está en revisión con el cliente, así que se puede hacer un poco de la provincia la próxima vez. La reunión de seguimiento será el miércoles a las diez y media, así que preparad lo que tengáis. Para esa reunión necesito un poco de ayuda con la lista de errores.";
        assert_eq!(check(original, invented), Some(Rejection::Invented));
        // A shorter one, in English.
        assert_eq!(
            check(
                "So the launch is on Friday and the team is ready for it. We tested everything twice last week.",
                "The launch is on Friday and the team is ready for it, which the board approved yesterday. We tested everything twice last week."
            ),
            Some(Rejection::Invented)
        );
    }

    #[test]
    fn rewrites_a_cleanup_makes_are_not_invention() {
        // Fillers out, a correction applied, numbers in figures, a list
        // made, a vocabulary term, a phrase moved: nothing invented.
        for (original, cleaned) in [
            (
                "Nos vemos el martes a las cuatro, no, espera, mejor a las cinco y media en la oficina de siempre.",
                "Nos vemos el martes a las 17:30 en la oficina de siempre.",
            ),
            (
                "Para mañana necesito tres cosas, primero, revisar el contrato, segundo, llamar al gestor y, tercero, enviar la factura.",
                "Para mañana necesito tres cosas:\n1. Revisar el contrato\n2. Llamar al gestor\n3. Enviar la factura",
            ),
            (
                "I'm gonna send it tomorrow morning, um, before the meeting with the client.",
                "I'm going to send it tomorrow morning, before the meeting with the client.",
            ),
            (
                "Trae el portátil con la presentación por favor y nos vemos el jueves.",
                "Por favor, trae el portátil con la presentación y nos vemos el jueves.",
            ),
            (
                "El error que sale es, eh, connection refused on port five four three two, y pasa solo en local.",
                "El error que sale es \"connection refused on port 5432\", y pasa solo en local.",
            ),
        ] {
            assert_eq!(check(original, cleaned), None, "{cleaned}");
        }
    }

    #[test]
    fn a_dropped_preposition_is_put_back() {
        assert_eq!(
            restore_dropped_words(
                "Eh, el lanzamiento se retrasa a la semana que viene.",
                "El lanzamiento se retrasa la semana que viene."
            ),
            "El lanzamiento se retrasa a la semana que viene."
        );
        assert_eq!(
            restore_dropped_words(
                "Uh, the launch moves to next week.",
                "The launch moves next week."
            ),
            "The launch moves to next week."
        );
    }

    #[test]
    fn a_dropped_word_of_the_sentence_is_put_back() {
        for (original, cleaned, kept) in [
            (
                "Mediante el modo agente usa mi navegador y, cuando necesites, yo inicio la sesión.",
                "Mediante el modo agente mi navegador y, cuando necesites, yo inicio la sesión.",
                "Mediante el modo agente usa mi navegador y, cuando necesites, yo inicio la sesión.",
            ),
            (
                "O sea, no van muy muy lentas, pero se pueden agilizar.",
                "No van muy lentas, pero se pueden agilizar.",
                "No van muy muy lentas, pero se pueden agilizar.",
            ),
            (
                "Um, the build really really needs a clean cache.",
                "The build really needs a clean cache.",
                "The build really really needs a clean cache.",
            ),
        ] {
            assert_eq!(restore_dropped_words(original, cleaned), kept, "{original}");
        }
    }

    #[test]
    fn what_a_cleanup_removes_on_purpose_stays_removed() {
        for (original, cleaned) in [
            // A filler, a false start, a correction, a repetition.
            (
                "Bueno, a ver, te cuento lo de ayer.",
                "Te cuento lo de ayer.",
            ),
            (
                "Mándale el presupuesto a Laura, perdón, a Marta, y ponme en copia.",
                "Mándale el presupuesto a Marta y ponme en copia.",
            ),
            ("Voy a a la oficina mañana.", "Voy a la oficina mañana."),
            ("Pienso de que es mejor así.", "Pienso que es mejor así."),
            // The model rebuilt the sentence around a comma.
            (
                "Lo hablamos en, eh, la reunión.",
                "Lo hablamos, la reunión.",
            ),
            ("It's kind of slow on the phone.", "It's slow on the phone."),
            // A filler said without commas, a false start, a stutter.
            (
                "Así que eso pues no lo vamos a tener.",
                "Así que eso no lo vamos a tener.",
            ),
            ("Lo dejé en el la mesa.", "Lo dejé en la mesa."),
            (
                "It was like broken on arrival.",
                "It was broken on arrival.",
            ),
            ("El coche coche está fuera.", "El coche está fuera."),
        ] {
            assert_eq!(
                restore_dropped_words(original, cleaned),
                cleaned,
                "{original}"
            );
        }
    }

    #[test]
    fn text_before_the_cursor_is_not_pasted_again() {
        assert_eq!(
            strip_repeated_before(
                "Creo que lo mejor sería",
                "Esperar a la semana que viene y, eh, volver a hablarlo con calma.",
                "Creo que lo mejor sería esperar a la semana que viene y volver a hablarlo con calma."
            ),
            "esperar a la semana que viene y volver a hablarlo con calma."
        );
        // Only the end of it was repeated, with a comma after.
        assert_eq!(
            strip_repeated_before(
                "Hola Marta. Te escribo porque",
                "eh, no llego a la reunión",
                "Te escribo porque, no llego a la reunión."
            ),
            "no llego a la reunión."
        );
    }

    #[test]
    fn a_reply_that_only_continues_is_left_alone() {
        let cleaned = "to wait until next week and then decide.";
        assert_eq!(
            strip_repeated_before(
                "I think the best option is",
                "To wait until, uh, next week and then decide.",
                cleaned
            ),
            cleaned
        );
        assert_eq!(
            strip_repeated_before("", "anything at all", cleaned),
            cleaned
        );
    }

    #[test]
    fn words_the_speaker_dictated_again_are_kept() {
        let cleaned = "I think we should wait until next week.";
        assert_eq!(
            strip_repeated_before(
                "So, I think",
                "I think we should, uh, wait until next week.",
                cleaned
            ),
            cleaned
        );
    }

    #[test]
    fn one_shared_word_is_not_a_repetition() {
        let cleaned = "The plan is ready for review.";
        assert_eq!(
            strip_repeated_before("We reviewed the", "um plan is ready for review", cleaned),
            cleaned
        );
    }

    #[test]
    fn a_reply_that_is_nothing_but_the_text_before_is_left_alone() {
        // Nothing would be left to paste; the length guard decides instead.
        let cleaned = "Creo que lo mejor";
        assert_eq!(
            strip_repeated_before("Creo que lo mejor", "eh pues nada", cleaned),
            cleaned
        );
    }

    #[test]
    fn transcript_tags_around_the_reply_are_removed() {
        assert_eq!(
            tidy("x", "<transcript>\nHola, ¿qué tal?\n</transcript>"),
            "Hola, ¿qué tal?"
        );
    }

    #[test]
    fn half_open_and_other_leaked_tags_are_removed() {
        // The closing tag lost its `>` to the token limit.
        assert_eq!(
            tidy("x", "<transcript>\nHola, ¿qué tal?\n</transcript"),
            "Hola, ¿qué tal?"
        );
        // Cut even shorter, at the very end.
        assert_eq!(tidy("x", "Hola, ¿qué tal?\n</trans"), "Hola, ¿qué tal?");
        assert_eq!(tidy("x", "Hola, ¿qué tal?</"), "Hola, ¿qué tal?");
        assert_eq!(tidy("x", "<output>Hola.</output>"), "Hola.");
        assert_eq!(tidy("x", "<OUTPUT>Hola.</Output"), "Hola.");
        assert_eq!(tidy("x", "Hola.</think>"), "Hola.");
        assert_eq!(tidy("x", "<glossary>Hola."), "Hola.");
        assert_eq!(strip_leaked_tags("x", "uno <output dos"), "uno  dos");
    }

    #[test]
    fn a_reply_with_a_stripped_tag_is_kept() {
        assert_eq!(
            check(
                "Eh, mañana tengo reunión con el equipo de producto.",
                "<transcript>Mañana tengo reunión con el equipo de producto.</transcript"
            ),
            None
        );
    }

    #[test]
    fn text_that_only_looks_like_a_tag_is_kept() {
        assert_eq!(
            strip_leaked_tags("x", "si a < b y b > c"),
            "si a < b y b > c"
        );
        assert_eq!(strip_leaked_tags("x", "usa <div> aquí"), "usa <div> aquí");
        assert_eq!(strip_leaked_tags("x", "3 <"), "3 <");
        // A cut tag only counts at the very end.
        assert_eq!(strip_leaked_tags("x", "a <t b"), "a <t b");
        // The speaker dictated the tag.
        assert_eq!(
            strip_leaked_tags("escribe <output> aquí", "Escribe <output> aquí."),
            "Escribe <output> aquí."
        );
    }

    #[test]
    fn a_word_or_phrase_on_repeat_is_a_loop() {
        assert!(is_looping(&"gracias ".repeat(20)));
        assert!(!is_looping(&"gracias ".repeat(19)));
        assert!(is_looping(&"Muchas gracias. ".repeat(5)));
        assert!(!is_looping(&"Muchas gracias. ".repeat(4)));
        assert!(is_looping(&format!(
            "Vale, empiezo. {}",
            "Te lo mando mañana por la mañana. ".repeat(5)
        )));
        // Emphasis is one word, judged by the count of twenty.
        assert!(!is_looping("no, no, no, no, no, no, no, no, no, no, no"));
        assert!(!is_looping(
            "Primero revisar el contrato, segundo llamar al gestor, tercero enviar la factura."
        ));
    }

    #[test]
    fn a_looping_reply_is_rejected() {
        let original = "Eh, pues muchas gracias por venir a la reunión de hoy.";
        assert_eq!(
            check(
                original,
                &format!("Muchas gracias por venir. {}", "Muchas gracias. ".repeat(5))
            ),
            Some(Rejection::Looping)
        );
        assert_eq!(
            check(original, &"gracias ".repeat(20)),
            Some(Rejection::Looping)
        );
        // The speaker's own loop is theirs to keep.
        let chant = "vamos equipo ".repeat(5);
        assert_eq!(check(&chant, &chant), None);
    }

    #[test]
    fn a_reasoning_block_is_removed() {
        assert_eq!(
            tidy("x", "<think>\nThe user wants...\n</think>\n\nHola."),
            "Hola."
        );
        assert_eq!(tidy("x", "Hola.<think>never closed"), "Hola.");
    }

    #[test]
    fn invisible_characters_are_removed() {
        assert_eq!(tidy("x", "\u{FEFF}Ho\u{200B}la."), "Hola.");
    }

    #[test]
    fn quotes_around_the_whole_reply_are_removed() {
        assert_eq!(
            tidy("hola qué tal", "\"Hola, ¿qué tal?\""),
            "Hola, ¿qué tal?"
        );
        assert_eq!(tidy("hola qué tal", "“Hola, ¿qué tal?”"), "Hola, ¿qué tal?");
        assert_eq!(tidy("hola qué tal", "«Hola, ¿qué tal?»"), "Hola, ¿qué tal?");
    }

    #[test]
    fn quotes_the_speaker_meant_are_kept() {
        // The transcript itself opened with one.
        assert_eq!(
            tidy("\"hola\" dijo ella", "\"Hola\", dijo ella."),
            "\"Hola\", dijo ella."
        );
        // Two quotations, not one wrapped reply.
        assert_eq!(
            tidy("yes she said now", "\"Yes,\" she said, \"now.\""),
            "\"Yes,\" she said, \"now.\""
        );
        assert_eq!(tidy("x", "\""), "\"");
    }

    #[test]
    fn a_word_written_for_a_hesitation_sound_goes() {
        let es = Some("es");
        assert_eq!(
            drop_words_for_sounds(
                "Eh, quedamos el martes a las 5, no, perdona, a las 6.",
                "Ahora quedamos el martes a las 6.",
                es
            ),
            "Quedamos el martes a las 6."
        );
        // Inside a sentence, and after another one.
        assert_eq!(
            drop_words_for_sounds(
                "Vale. Eh, quedamos el martes y, eh, llevamos el portátil.",
                "Vale. Ahora, quedamos el martes y entonces llevamos el portátil.",
                es
            ),
            "Vale. Quedamos el martes y llevamos el portátil."
        );
        assert_eq!(
            drop_words_for_sounds(
                "Hum, encontramo-nos na terça às seis.",
                "Agora encontramo-nos na terça às seis.",
                Some("pt")
            ),
            "Encontramo-nos na terça às seis."
        );
    }

    #[test]
    fn a_word_that_stands_for_something_said_stays() {
        for (language, original, reply) in [
            // A figure for its number, a word spelt right.
            (
                "en",
                "Um, five people are coming on Tuesday.",
                "5 people are coming on Tuesday.",
            ),
            (
                "es",
                "Eh, kedamos el martes a las seis.",
                "Quedamos el martes a las seis.",
            ),
            // Said, only elsewhere: moved, not made up.
            (
                "es",
                "Eh, quedamos el martes, y ahora te llamo.",
                "Ahora quedamos el martes, y te llamo.",
            ),
            // No sound was said there.
            (
                "es",
                "Bueno, quedamos el martes a las seis.",
                "Entonces quedamos el martes a las seis.",
            ),
            (
                "es",
                "Quedamos el martes a las seis.",
                "Ahora quedamos el martes a las seis.",
            ),
            // "Um" is the Portuguese for "a", not a sound.
            (
                "pt",
                "Um amigo meu chega amanhã ao Porto.",
                "O amigo meu chega amanhã ao Porto.",
            ),
            // The sound itself, kept: the rules after the model take it out.
            (
                "es",
                "Eh, quedamos el martes a las seis.",
                "Eh, quedamos el martes a las seis.",
            ),
        ] {
            assert_eq!(
                drop_words_for_sounds(original, reply, Some(language)),
                reply,
                "{original}"
            );
        }
    }
}
