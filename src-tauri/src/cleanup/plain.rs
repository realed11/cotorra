//! Dictations the model would hand back as they came.
//!
//! A speech model that punctuates leaves little to clean in a sentence said
//! without stumbling. On 43 real dictations (Parakeet, Spanish), Gemma 4 E2B
//! returned 22 word for word, and what it did to the others was either one of
//! the things listed below or a mistake of its own: a verb dropped ("Computer
//! use usa mi navegador" lost "usa"), "5 dólares" turned into "cinco", a
//! repeated "muy muy" flattened. It took 0.2 to 0.6 s every time, most of the
//! wait after the key came up.
//!
//! So a piece is cleaned by the rules alone ([`crate::output_rules::cleaned`]:
//! figures, the fillers that open a sentence, spoken lists) when nothing in it
//! calls for the model:
//!
//! - a hesitation sound or a filler set off by commas ("es que, bueno, no sé");
//!   not "pues" on its own, which the model keeps ("Vale, pues apúntalo");
//! - a correction the matching clauses or dates didn't already settle;
//! - a word said twice in a row ("el el coche"), other than for emphasis;
//! - a spoken list ("Primero, ..."; not "la segunda copia"), a run of number
//!   words or a symbol said by name ("arroba");
//! - a sentence that opens with a discourse word and no comma ("So I talked
//!   to them"), which the rules leave alone;
//! - punctuation the speech model left unfinished: no final stop, a question
//!   without its mark, a lower-case letter after a stop, a stop after a word
//!   no sentence ends on ("porque las."), an ellipsis, a long stretch
//!   without a comma;
//! - a question word that may be missing its accent: one after a verb that
//!   asks ("investiga como lo hacen");
//! - a term of the dictionary or a name on screen that
//!   the piece may hold under another spelling, or a sentence before the
//!   cursor that the text carries on.
//!
//! Every sign errs towards asking the model: a false one costs the wait the
//! model always cost, a missed one pastes what was said. Only Spanish and
//! English have the word lists; any other language always goes to the model.

use super::guard::fold_char;
use super::prompt::PromptInput;

/// Sounds and words that are never part of the sentence. Those that open a
/// sentence are gone by the time this looks (`fillers::strip_openers`).
pub(super) const HESITATIONS: &[&str] = &[
    "eh", "em", "ehm", "mm", "mmm", "um", "uh", "uhm", "er", "erm", "hmm",
];

/// Fillers only when commas set them off: "es que, bueno, no sé". On their
/// own they are words ("el vino estaba bueno"), and the model keeps them
/// ("Vale, pues apúntalo").
pub(super) const SET_OFF_FILLERS: &[&str] = &[
    "bueno",
    "pues",
    "o sea",
    "a ver",
    "en plan",
    "digamos",
    "sabes",
    "es decir",
    "vale",
    "nada",
    "este",
    "no",
    "like",
    "you know",
    "basically",
    "well",
    "so",
    "right",
    "okay",
];

/// How a speaker takes back what they just said.
pub(super) const CORRECTIONS: &[&str] = &[
    "perdon",
    "perdona",
    "disculpa",
    "corrijo",
    "miento",
    "mejor dicho",
    "quiero decir",
    "queria decir",
    "rectifico",
    "digo",
    "espera",
    "scratch that",
    "no wait",
    "or rather",
    "i mean",
    "sorry",
    "actually",
    "wait",
];

/// How the items of a spoken list open, where a sentence or a clause
/// starts: "Primero, ...", "y por último ...". Elsewhere they are plain
/// words ("la segunda copia").
const LIST_OPENERS: &[&str] = &[
    "primero",
    "primera",
    "segundo",
    "segunda",
    "tercero",
    "tercera",
    "cuarto",
    "quinto",
    "por ultimo",
    "en primer lugar",
    "punto uno",
    "first",
    "firstly",
    "second",
    "secondly",
    "third",
    "thirdly",
    "lastly",
    "number one",
    "step one",
];

/// Symbols said by name, which the model writes as the symbol.
const SPOKEN_SYMBOLS: &[&str] = &[
    "arroba",
    "guion bajo",
    "punto com",
    "punto es",
    "punto org",
    "punto net",
    "dot",
    "slash",
    "underscore",
    "hashtag",
    "at sign",
];

/// Discourse words that open a sentence as a filler even without a comma.
/// With one they are already gone (`fillers::strip_openers`); without, only
/// the model can tell "So I talked to them" from "So far so good".
pub(super) const BARE_OPENERS: &[&str] = &["so", "well", "bueno", "basically", "like"];

/// Words said twice on purpose: "va muy muy lento".
pub(super) const EMPHASIS: &[&str] = &[
    "muy",
    "bastante",
    "mucho",
    "muchisimo",
    "super",
    "tan",
    "mas",
    "very",
    "really",
    "so",
    "much",
    "way",
];

/// Number words. Two in a row are a figure the model writes in digits
/// ("five four three two", "dos mil veinticinco"); one stays as it was said.
const NUMBER_WORDS: &[&str] = &[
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
    "veinte",
    "treinta",
    "cuarenta",
    "cincuenta",
    "sesenta",
    "setenta",
    "ochenta",
    "noventa",
    "cien",
    "ciento",
    "mil",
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
    "twenty",
    "thirty",
    "forty",
    "fifty",
    "sixty",
    "seventy",
    "eighty",
    "ninety",
    "hundred",
    "thousand",
];

/// Spanish question words, with the accent a question gives them. One
/// where a question may open (see [`may_open_a_question`]), in a sentence
/// without a question mark, may be a question the speech model heard as a
/// statement ("me puedes explicar cómo funciona.").
const ES_QUESTION_WORDS: &[&str] = &[
    "qué", "cuál", "cuáles", "cómo", "cuándo", "cuánto", "cuánta", "cuántos", "cuántas", "dónde",
    "quién", "quiénes",
];

/// Words a clause may open with before its verb: "me puedes", "tú sabes".
const BEFORE_THE_VERB: &[&str] = &[
    "me", "te", "nos", "le", "les", "lo", "la", "se", "os", "tu", "usted", "alguien", "no",
];

/// Verbs that open a request said as a question: "¿me puedes explicar cómo
/// funciona?". Folded, as [`Word::folded`] is.
const CAN_YOU: &[&str] = &[
    "puedes", "podes", "podrias", "podeis", "podriais", "puede", "podria", "pueden", "podrian",
    "sabes", "sabeis", "sabe", "saben", "dirias",
];

/// Words "digo" follows as the verb it is, not as a take-back: "si digo",
/// "lo que digo".
const BEFORE_DIGO: &[&str] = &[
    "si", "yo", "te", "lo", "le", "les", "os", "se", "me", "nos", "que", "como", "cuando", "no",
    "ya",
];

/// Verbs that ask for something to be found out, as said and without
/// accents. After one, a question word needs the accent the speech model may
/// have left out: "investiga como lo hacen" is "cómo".
const ASKING_VERBS: &[&str] = &[
    "investiga",
    "investigar",
    "averigua",
    "averiguar",
    "dime",
    "decidme",
    "explica",
    "explicame",
    "explicar",
    "cuentame",
    "sabes",
    "sabe",
    "saber",
    "sabemos",
    "pregunta",
    "preguntale",
    "preguntar",
    "mira",
    "mirar",
    "ver",
    "comprueba",
    "comprobar",
    "revisa",
    "revisar",
    "busca",
    "buscar",
    "analiza",
    "analizar",
    "entiendo",
    "entender",
    "piensa",
    "pensar",
    "decidir",
];

/// How many words may lie between a verb that asks and the question word
/// it governs: "averigua en la documentación como se configura". Further
/// on, the word belongs to something else ("busca el resto de casos donde
/// pueda pasar").
const ASKING_REACH: usize = 3;

/// The question words of [`ES_QUESTION_WORDS`] as they read without the
/// accent. "que" is left out: it is in every other sentence.
const ES_BARE_QUESTION_WORDS: &[&str] = &[
    "cual", "cuales", "como", "cuando", "cuanto", "cuanta", "cuantos", "cuantas", "donde", "quien",
    "quienes",
];

/// How an English question opens.
const EN_QUESTION_WORDS: &[&str] = &[
    "what", "whats", "how", "why", "when", "where", "who", "which", "is", "are", "do", "does",
    "did", "can", "could", "would", "should", "will",
];

/// From this many words on, a text without a single comma or stop inside was
/// not punctuated by the speech model. A sentence of thirty-odd words said in
/// one breath needs none, and the model returns it as it was.
const UNPUNCTUATED_WORDS: usize = 40;

/// A word of the text, folded for comparing, and where it is.
pub(super) struct Word {
    pub(super) folded: String,
    pub(super) start: usize,
    pub(super) end: usize,
}

pub(super) fn words(text: &str) -> Vec<Word> {
    let mut found = Vec::new();
    let mut start = None;
    for (at, c) in text.char_indices() {
        match (c.is_alphanumeric(), start) {
            (true, None) => start = Some(at),
            (false, Some(from)) => {
                found.push((from, at));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(from) = start {
        found.push((from, text.len()));
    }
    found
        .into_iter()
        .map(|(start, end)| Word {
            folded: text[start..end].chars().flat_map(fold_char).collect(),
            start,
            end,
        })
        .collect()
}

/// The phrase of `phrases` that starts at word `i`, as how many words it
/// takes. The longest wins.
pub(super) fn phrase_at(words: &[Word], i: usize, phrases: &[&str]) -> Option<usize> {
    phrases
        .iter()
        .filter_map(|phrase| {
            let mut count = 0;
            for part in phrase.split(' ') {
                if words.get(i + count)?.folded != part {
                    return None;
                }
                count += 1;
            }
            Some(count)
        })
        .max()
}

/// Whether only spaces, with a comma among them, lie in `between`.
pub(super) fn is_comma(between: &str) -> bool {
    between.contains(',') && between.chars().all(|c| c == ',' || c == ' ')
}

/// Whether a sentence ends in `between`: a stop, a question or exclamation
/// mark, or a line break.
pub(super) fn ends_sentence(between: &str) -> bool {
    between.contains(['.', '?', '!', '\n'])
}

/// What sends a piece to the model. The log names it, never the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    Language,
    ContinuesASentence,
    TermSpeltOtherwise,
    Ellipsis,
    NoFinalStop,
    Unpunctuated,
    LowerCaseAfterAStop,
    CutSentence,
    BareOpener,
    NumberedList,
    QuestionWithoutMark,
    MissingAccent,
    Hesitation,
    Correction,
    SpokenList,
    SpokenSymbol,
    Filler,
    RepeatedWord,
    Figure,
}

/// What in `text` is the model's to mend, if anything. `text` has been
/// through [`crate::output_rules::cleaned`] already.
fn sign_in(text: &str) -> Option<Sign> {
    let trimmed = text.trim();
    let words = words(trimmed);
    let last = words.last()?;
    if trimmed.contains('…') || trimmed.contains("..") {
        return Some(Sign::Ellipsis);
    }
    // The speech model closes what it took for a sentence.
    let tail = &trimmed[last.end..];
    // Both voice-command bullets and numbered lists lose their final
    // stop. A two-item enumeration can still be an incomplete list.
    let list = trimmed
        .lines()
        .next_back()
        .is_some_and(|line| line.starts_with("- "))
        || (trimmed.contains("\n2. ")
            && trimmed.contains("\n3. ")
            && super::split::ends_in_list_item(trimmed));
    if !tail.contains(['.', '?', '!']) && !list {
        return Some(Sign::NoFinalStop);
    }
    let inside = &trimmed[..last.end];
    if words.len() >= UNPUNCTUATED_WORDS && !inside.contains([',', ';', ':', '.', '?', '!']) {
        return Some(Sign::Unpunctuated);
    }

    let gap_before = |i: usize| match i {
        0 => "",
        i => &trimmed[words[i - 1].end..words[i].start],
    };
    let gap_after = |i: usize| match words.get(i + 1) {
        Some(next) => &trimmed[words[i].end..next.start],
        None => tail,
    };

    // Whether word `i` starts a sentence or a clause, an "and" aside.
    let starts_clause = |i: usize| {
        let starts =
            |i: usize| i == 0 || gap_before(i).contains(['.', '?', '!', '\n', ',', ':', ';']);
        starts(i)
            || (["y", "and", "then", "luego"].contains(&words[i - 1].folded.as_str())
                && starts(i - 1))
    };

    let mut number_run = 0;
    // Where the last verb that asks was, in this sentence.
    let mut asked: Option<usize> = None;
    for (i, word) in words.iter().enumerate() {
        // A dot between letters without any space belongs to the same
        // token (Jose@example.com, a filename, a URL).
        let opens_sentence = i == 0 || (gap_before(i) != "." && ends_sentence(gap_before(i)));
        if opens_sentence {
            asked = None;
        }
        // "Investiga en internet como lo hacen": the accent is missing.
        let written = &trimmed[word.start..word.end];
        let within_reach = asked.is_some_and(|verb| i - verb <= ASKING_REACH + 1);
        if within_reach && ES_BARE_QUESTION_WORDS.contains(&written.to_lowercase().as_str()) {
            return Some(Sign::MissingAccent);
        }
        if ASKING_VERBS.contains(&word.folded.as_str()) || written.eq_ignore_ascii_case("sé") {
            asked = Some(i);
        }
        if opens_sentence {
            // A lower-case start after a stop is a sentence the speech model
            // cut in two. After a question it only lacks its capital, and
            // the very first letter is settled by the caller.
            let lowered = trimmed[word.start..]
                .chars()
                .next()
                .is_some_and(char::is_lowercase);
            // "etc., y luego", "etc. y luego": the stop is the
            // abbreviation's.
            let abbreviated = gap_before(i).contains(".,")
                || (i > 0
                    && gap_before(i) == ". "
                    && crate::audio_toolkit::chunking::ABBREVIATIONS.contains(
                        &trimmed[words[i - 1].start..words[i - 1].end]
                            .to_lowercase()
                            .as_str(),
                    ));
            if lowered && i > 0 && !follows_a_mark(gap_before(i)) && !abbreviated {
                return Some(Sign::LowerCaseAfterAStop);
            }
            if BARE_OPENERS.contains(&word.folded.as_str()) {
                return Some(Sign::BareOpener);
            }
            // "One, migrate the database. Two, ...": a list said by number.
            let numbered = NUMBER_WORDS.contains(&word.folded.as_str())
                && gap_after(i).starts_with([',', ':']);
            if numbered {
                return Some(Sign::NumberedList);
            }
        }
        if asks_without_mark(trimmed, &words, i, opens_sentence) {
            return Some(Sign::QuestionWithoutMark);
        }
        if HESITATIONS.contains(&word.folded.as_str()) {
            return Some(Sign::Hesitation);
        }
        // "si digo Posthog" says so; "el martes, digo, el miércoles" takes back.
        let a_verb = word.folded == "digo"
            && i > 0
            && gap_before(i).trim().is_empty()
            && BEFORE_DIGO.contains(&words[i - 1].folded.as_str());
        let aside = matches!(
            word.folded.as_str(),
            "perdona" | "disculpa" | "corrijo" | "miento"
        );
        if !a_verb && (!aside || (i > 0 && is_comma(gap_after(i)))) {
            if let Some(n) = phrase_at(&words, i, CORRECTIONS) {
                if !super::takeback::separate_facts(trimmed, &words, i, i + n) {
                    return Some(Sign::Correction);
                }
            }
        }
        if phrase_at(&words, i, LIST_OPENERS).is_some() && starts_clause(i) {
            return Some(Sign::SpokenList);
        }
        // "porque las. Transcripciones": no sentence ends on such a word.
        let closed = gap_after(i).starts_with('.') && (i + 1 == words.len() || gap_after(i) != ".");
        if closed
            && crate::audio_toolkit::chunking::NEVER_LAST.contains(&written.to_lowercase().as_str())
        {
            return Some(Sign::CutSentence);
        }
        if phrase_at(&words, i, SPOKEN_SYMBOLS).is_some() {
            return Some(Sign::SpokenSymbol);
        }
        if let Some(len) = phrase_at(&words, i, SET_OFF_FILLERS) {
            let before = gap_before(i);
            let set_off_before = is_comma(before) || (opens_sentence && word.folded == "no");
            if set_off_before
                && is_comma(gap_after(i + len - 1))
                && !(word.folded == "no"
                    && super::takeback::separate_facts(trimmed, &words, i, i + len))
            {
                return Some(Sign::Filler);
            }
        }
        if let Some(next) = words.get(i + 1) {
            // As written: "sí, si quieres" is two words.
            let same = trimmed[next.start..next.end].to_lowercase() == written.to_lowercase();
            let again = same && !ends_sentence(gap_after(i));
            if again && !EMPHASIS.contains(&word.folded.as_str()) {
                return Some(Sign::RepeatedWord);
            }
        }
        if NUMBER_WORDS.contains(&word.folded.as_str()) {
            number_run += 1;
            if number_run >= 2 {
                return Some(Sign::Figure);
            }
        } else {
            number_run = 0;
        }
    }
    None
}

/// Whether word `i` is a question word in a sentence written without a
/// question mark: the speech model heard a statement, the model may not.
/// A Spanish one counts by its accent, where a question may open; an
/// English one where it opens the sentence.
fn asks_without_mark(text: &str, words: &[Word], i: usize, opens_sentence: bool) -> bool {
    let word = &words[i];
    let written = text[word.start..word.end].to_lowercase();
    let asks = (ES_QUESTION_WORDS.contains(&written.as_str())
        && may_open_a_question(text, words, i))
        || (opens_sentence && EN_QUESTION_WORDS.contains(&word.folded.as_str()));
    if !asks {
        return false;
    }
    let rest = &text[word.end..];
    let end = rest.find(['.', '?', '!', '\n']).unwrap_or(rest.len());
    !rest[end..].starts_with('?')
}

/// Whether the Spanish question word `i` is where a question may open: at
/// the start of its clause, alone or after one word ("por qué", "tú qué
/// crees"), or in a clause that opens by asking for something ("me puedes
/// explicar cómo"). Further in it belongs to a statement, which the model
/// returns as it was: "me dices cuál crees", "a ver qué tal funciona", "no
/// sé cómo se llama".
fn may_open_a_question(text: &str, words: &[Word], i: usize) -> bool {
    let mut start = i;
    while start > 0
        && !text[words[start - 1].end..words[start].start]
            .contains(['.', '?', '!', '\n', ',', ':', ';'])
    {
        start -= 1;
    }
    // "sé cómo": known, not asked.
    let known = i > start && text[words[i - 1].start..words[i - 1].end].eq_ignore_ascii_case("sé");
    if known {
        return false;
    }
    let lead: Vec<&str> = words[start..i]
        .iter()
        .map(|word| word.folded.as_str())
        .collect();
    let lead = match lead.split_first() {
        Some((first, rest)) if ["y", "pero", "o"].contains(first) => rest,
        _ => &lead[..],
    };
    if lead.len() <= 1 {
        return true;
    }
    lead.iter()
        .find(|word| !BEFORE_THE_VERB.contains(word))
        .is_some_and(|verb| CAN_YOU.contains(verb))
}

/// Whether `gap`, what lies between two words, is the end of a question or
/// an exclamation and nothing else: "? ", "! ¿".
fn follows_a_mark(gap: &str) -> bool {
    let rest = gap.trim_start_matches(['?', '!']);
    rest.len() < gap.len() && rest.trim_end_matches(['¿', '¡']).chars().all(|c| c == ' ')
}

/// `text` with a capital where a sentence starts in lower case: the first
/// letter, which the speech model leaves small when a recording sounds like
/// the middle of a sentence, and one after a question or an exclamation
/// ("¿qué tal? esto es una prueba."). A word with capitals of its own
/// ("iPhone") is left.
fn capitalised(text: String) -> String {
    let words = words(&text);
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (i, word) in words.iter().enumerate() {
        let starts = i == 0 || follows_a_mark(&text[words[i - 1].end..word.start]);
        let written = &text[word.start..word.end];
        let mut letters = written.chars();
        let Some(first) = letters.next() else {
            continue;
        };
        if !starts || !first.is_lowercase() || letters.any(char::is_uppercase) {
            continue;
        }
        out.push_str(&text[at..word.start]);
        out.extend(first.to_uppercase());
        at = word.start + first.len_utf8();
    }
    out.push_str(&text[at..]);
    out
}

/// What to write for `input` without asking the model, when nothing in it
/// calls for one: the text with the rules every reply gets. Otherwise, what
/// calls for the model.
pub fn judged(input: &PromptInput<'_>) -> Result<String, Sign> {
    let supported = |code: &str| matches!(code.split('-').next(), Some("en" | "es"));
    if let Some(code) = input.language {
        return if supported(code) {
            judged_in_language(input)
        } else {
            Err(Sign::Language)
        };
    }

    // A short sentence or identifier can give the detector too little
    // evidence. Never pick a language: both sets of rules must independently
    // find nothing to fix and return the input byte for byte. Keep fragments
    // and small numbers (amounts and times) with the model.
    let words = input.text.split_whitespace().count();
    let digits = input.text.bytes().filter(u8::is_ascii_digit).count();
    if input.spoken_languages.is_empty()
        || !input.spoken_languages.iter().all(|code| supported(code))
        || words > 10
        || input.text.contains('\n')
        || (digits < 4 && (digits != 0 || words < 5))
    {
        return Err(Sign::Language);
    }
    for language in ["es", "en"] {
        let checked = judged_in_language(&PromptInput {
            language: Some(language),
            ..input.clone()
        });
        if checked.as_deref() != Ok(input.text) {
            return Err(Sign::Language);
        }
    }
    Ok(input.text.to_owned())
}

fn judged_in_language(input: &PromptInput<'_>) -> Result<String, Sign> {
    // Carrying on a sentence already in the field, the first word's case
    // depends on what the word is, which the model judges.
    let continues = input
        .before
        .and_then(|before| before.trim_end().chars().next_back())
        .is_some_and(|last| !crate::context::ends_sentence(last));
    if continues {
        return Err(Sign::ContinuesASentence);
    }
    // A term the piece may hold under another spelling is the model's call.
    if term_spelt_otherwise(input).is_some() {
        return Err(Sign::TermSpeltOtherwise);
    }
    let text = with_final_stop(crate::output_rules::cleaned(input.text, input.language));
    match sign_in(&text) {
        Some(sign) => Err(sign),
        None => Ok(capitalised(text)),
    }
}

/// `text` with the full stop its last sentence lacks, when the sentences
/// before it have theirs. The speech model leaves the last one open now and
/// then, where the recording ends on the last word; on real dictations the
/// cleanup model, asked for that alone, added the stop and little else.
/// A text with no sentence end inside it may not be punctuated at all, a
/// list has no final stop, and both stay as they are for [`sign_in`].
fn with_final_stop(mut text: String) -> String {
    let said = text.trim_end();
    // An address or a file name ends the text as it is written.
    let last_word = said.rsplit(char::is_whitespace).next().unwrap_or_default();
    let open = said.chars().next_back().is_some_and(char::is_alphanumeric)
        && !last_word.contains(['@', '/', '.', '_', '\\']);
    // "El Sr. García llega mañana" has no sentence end inside.
    let closes_a_sentence = |(at, mark): (usize, &str)| {
        let before = said[..at]
            .rsplit(|c: char| !c.is_alphanumeric())
            .next()
            .unwrap_or_default()
            .to_lowercase();
        mark != ". " || !crate::audio_toolkit::chunking::ABBREVIATIONS.contains(&before.as_str())
    };
    let punctuated = [". ", "? ", "! "]
        .iter()
        .any(|mark| said.match_indices(mark).any(closes_a_sentence));
    let list = said.lines().next_back().is_some_and(|line| {
        line.starts_with("- ")
            || line
                .split_once(". ")
                .is_some_and(|(n, _)| n.parse::<u8>().is_ok())
    });
    if open && punctuated && !list && said.len() == text.len() {
        text.push('.');
    }
    text
}

/// The term of `input`'s vocabulary or names that `said` may hold under
/// another spelling. The terms it was offered for their sound alone were
/// never said.
pub fn term_spelt_otherwise<'a>(input: &PromptInput<'a>) -> Option<&'a String> {
    let said = input.text;
    input.vocabulary.iter().chain(input.names).find(|term| {
        // "Maialen" is a prefix of "Maialene". A plural such as "APIs"
        // already has the dictionary spelling.
        let letter = |c: char| c.is_alphanumeric() || c == '_';
        let holds = |said: &str, term: &str| {
            said.match_indices(term).any(|(i, spelling)| {
                let tail = &said[i + spelling.len()..];
                !said[..i].ends_with(letter)
                    && ["", "s", "es"].iter().any(|suffix| {
                        tail.strip_prefix(suffix)
                            .is_some_and(|after| !after.starts_with(letter))
                    })
            })
        };
        // A term the user wrote without capitals has none to restore: it
        // is written when it opens a sentence too ("Nomi es…" for "nomi";
        // on real dictations that capital alone sent six to the model,
        // which returned them as they were).
        let written = holds(said, term)
            || (!term.chars().any(char::is_uppercase) && holds(&said.to_lowercase(), term));
        !written && crate::audio_toolkit::may_be_written_otherwise(said, term)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn without_model(input: &PromptInput<'_>) -> Option<String> {
        judged(input).ok()
    }

    fn plain(text: &str) -> Option<String> {
        without_model(&PromptInput {
            text,
            language: Some("es"),
            ..PromptInput::default()
        })
    }

    fn plain_en(text: &str) -> Option<String> {
        without_model(&PromptInput {
            text,
            language: Some("en"),
            ..PromptInput::default()
        })
    }

    #[test]
    fn only_unchanged_short_sentences_and_identifiers_pass_without_a_language() {
        let languages = ["es-ES".into(), "en".into()];
        let input = PromptInput {
            text: "Mi NIF es 12.345.678 Z.",
            spoken_languages: &languages,
            ..Default::default()
        };
        for text in [
            input.text,
            "Mi NIF es 12345678 Z.",
            "Your order number is 4371.",
            "He quedado con Ana en Madrid.",
            "I just finished the last report.",
            "Can you send a link to the workshop?",
        ] {
            assert_eq!(
                judged(&PromptInput {
                    text,
                    ..input.clone()
                })
                .as_deref(),
                Ok(text)
            );
        }
        let mixed = ["es".into(), "pt".into()];
        let names = ["PostHog".into()];
        for uncertain in [
            PromptInput {
                spoken_languages: &[],
                ..input.clone()
            },
            PromptInput {
                spoken_languages: &mixed,
                ..input.clone()
            },
            PromptInput {
                language: Some("pt"),
                ..input.clone()
            },
            PromptInput {
                before: Some("Creo que"),
                ..input.clone()
            },
            PromptInput {
                text: "El número de post hog es 1234.",
                names: &names,
                ..input.clone()
            },
        ] {
            assert_eq!(judged(&uncertain), Err(Sign::Language));
        }
        for text in [
            "Quiero pedir una cosa.",
            "La cifra es 123.",
            "Nos vemos a las 9.",
            "He quedado, perdón, quedaremos mañana.",
            "Can you send me the link",
            "La reunión es el martes, digo, el miércoles.",
            "Mi NIF es 12345678 Z",
            "El código es 1234, perdón, 4321.",
            "Um, the code is 1234.",
            "Ayer hablamos con el equipo y nos dijeron que llevaban 1245 pedidos.",
        ] {
            assert_eq!(
                judged(&PromptInput {
                    text,
                    ..input.clone()
                }),
                Err(Sign::Language),
                "{text}"
            );
        }
    }

    #[test]
    fn a_sentence_said_cleanly_needs_no_model() {
        for text in [
            "Mañana tengo reunión con el equipo de producto.",
            "Vale, entonces el plan de pago de Workers, que es pagando 5 dólares al mes, ya puedo enviar correos a cualquier dirección, sean destinatarios verificados o no, ¿verdad?",
            "Mediante el Computer use usa mi navegador y, cuando necesites, yo te hago el inicio de sesión. Y así lo haces tú todo.",
            "El vino estaba bueno, pero la comida tardó mucho en llegar.",
            "Hola, ¿qué tal? Esto es una prueba.",
        ] {
            assert_eq!(plain(text).as_deref(), Some(text), "{text}");
        }
        let text = "I talked to the client this morning, and they want the discount in writing.";
        assert_eq!(plain_en(text).as_deref(), Some(text));
    }

    #[test]
    fn emphasis_is_not_a_stutter() {
        let text = "O sea, no van muy muy lentas, pero estoy seguro de que se pueden agilizar.";
        // The opener goes by rule; the repeated "muy" was meant.
        assert_eq!(
            plain(text).as_deref(),
            Some("No van muy muy lentas, pero estoy seguro de que se pueden agilizar.")
        );
        assert_eq!(plain("He visto el el coche de tu hermano."), None);
    }

    #[test]
    fn the_rules_every_reply_gets_still_apply() {
        assert_eq!(
            plain("A ver, la reunión es mañana a las diez y media en la sala grande.").as_deref(),
            Some("La reunión es mañana a las 10:30 en la sala grande.")
        );
        // A hesitation between commas goes by rule too.
        assert_eq!(
            plain("Creo que, eh, deberíamos quedar el viernes.").as_deref(),
            Some("Creo que deberíamos quedar el viernes.")
        );
    }

    #[test]
    fn a_recording_that_starts_in_lower_case_gets_its_capital() {
        assert_eq!(
            plain("que también lo puedes mirar mañana.").as_deref(),
            Some("Que también lo puedes mirar mañana.")
        );
        assert_eq!(
            plain("iPhone es lo que quiero probar.").as_deref(),
            Some("iPhone es lo que quiero probar.")
        );
        // Carrying on what is already written is the model's to case.
        let continued = PromptInput {
            text: "Esperar a la semana que viene.",
            language: Some("es"),
            before: Some("Yo creo que lo mejor es"),
            ..PromptInput::default()
        };
        assert_eq!(without_model(&continued), None);
        let after_a_stop = PromptInput {
            before: Some("Ya está hecho. "),
            ..continued.clone()
        };
        assert!(without_model(&after_a_stop).is_some());
    }

    #[test]
    fn a_clear_schedule_change_needs_no_model_but_other_signs_still_count() {
        let settings = crate::settings::get_default_settings();
        let prepared = |text| plain(&super::super::prepare(text, &settings, &[], Some("es")));
        assert_eq!(
            prepared("Quedamos el martes, no, perdón, el miércoles por la mañana.").as_deref(),
            Some("Quedamos el miércoles por la mañana.")
        );
        assert_eq!(
            prepared("La reunión es a las cuatro, no, espera, mejor a las cinco y media.")
                .as_deref(),
            Some("La reunión es a las 5:30.")
        );
        assert_eq!(
            prepared("Dime como llego el lunes, digo, el martes a tu casa."),
            None
        );
    }

    #[test]
    fn a_dot_inside_a_word_needs_no_cleanup() {
        for text in [
            "Escribe a Jose@example.com para el alta.",
            "Dejé el archivo en la ruta /Users/Jose/informe.pdf.",
            "Mira la página https://github.com/realed11/cotorra.",
        ] {
            assert_eq!(plain(text).as_deref(), Some(text), "{text}");
        }
        assert!(plain("Quedamos aquí. mañana te aviso.").is_none());
    }

    #[test]
    fn a_contrast_or_a_second_fact_must_keep_both_values() {
        for text in [
            "El lunes, no, el martes tampoco.",
            "No digo el jueves, digo el martes.",
            "El martes, no, el viernes sí quiero reservar.",
            "Te lo envío el lunes. Perdón, el viernes se me pasó.",
            "Llego a las 4. Perdona, a las 5 tengo otra reunión.",
            "Es para Julia, perdón, para Laura ya he hecho otra cosa.",
            "He enviado la factura a Laura. Perdón, a Marta se la envío mañana.",
            "Quería llamar a Irene. Perdón, a Pilar ya le he escrito.",
            "I sent the form to Mark. Sorry, to Alice I sent a different document.",
            "We planned it for Tuesday. Actually, Thursday works better.",
            "I sent the report to Maria on Friday. Actually, I sent the invoice to Maria on Friday too.",
        ] {
            assert_eq!(plain(text).as_deref(), Some(text), "{text}");
        }
    }

    #[test]
    fn fillers_and_ambiguous_corrections_go_to_the_model() {
        for text in [
            "Salimos el martes, digo, el viernes temprano.",
            "Es que, bueno, no sé si llegaremos a tiempo.",
            "Quedamos con Pedro, no, perdón, con Luis.",
            "Mándalo a Miguel, perdón, a Miguel Ángel, por favor.",
            "Mándalo a Miguel, perdón, a Laura ya mismo.",
            "Quedamos en casa, digo, en la oficina por la tarde.",
            "No, no creo que sea buena idea.",
            "Lo que pasa es que, bueno, no llegamos a tiempo.",
        ] {
            assert_eq!(plain(text), None, "{text}");
        }
        assert_eq!(plain_en("It went up by, like, twenty percent."), None);
        assert_eq!(plain_en("Send it Monday, I mean Tuesday."), None);
        assert_eq!(plain_en("So I talked to the client this morning."), None);
    }

    #[test]
    fn lists_figures_and_symbols_go_to_the_model() {
        for text in [
            "Tenemos tres tareas. Primero, migrar la base de datos. Segundo, actualizar la API.",
            "El puerto es el cinco cuatro tres dos.",
            "Escríbeme a daniel arroba ejemplo punto com.",
        ] {
            assert_eq!(plain(text), None, "{text}");
        }
        assert_eq!(plain_en("The file is auth dot test dot ts."), None);
        assert_eq!(
            plain_en("The plan has three steps. One, migrate the database. Two, update the API."),
            None
        );
        // One number word is a count, and stays as it was said.
        assert!(plain("Tengo tres reuniones mañana.").is_some());
    }

    #[test]
    fn clearly_enumerated_items_need_no_second_formatting_pass() {
        assert_eq!(plain("Para mañana necesito tres cosas, primero, revisar el contrato, segundo, llamar al gestor y, tercero, enviar la factura.").as_deref(),
            Some("Para mañana necesito tres cosas:\n1. Revisar el contrato\n2. Llamar al gestor\n3. Enviar la factura"));
        assert_eq!(plain_en("The plan has three steps. One, migrate the database. Two, update the API. And three, deploy the new frontend.").as_deref(),
            Some("The plan has three steps:\n1. Migrate the database\n2. Update the API\n3. Deploy the new frontend"));
    }

    #[test]
    fn a_last_sentence_left_open_is_closed_without_the_model() {
        assert_eq!(
            plain("Ya he subido los cambios. Mañana reviso lo que falta del login").as_deref(),
            Some("Ya he subido los cambios. Mañana reviso lo que falta del login.")
        );
        assert_eq!(
            plain("Trae pan, leche, etc. y lo que veas por ahí.").as_deref(),
            Some("Trae pan, leche, etc. y lo que veas por ahí.")
        );
        // One sentence with no stop may not be punctuated at all, and a
        // list keeps its items open.
        assert_eq!(plain("Mañana reviso lo que falta del login"), None);
        assert_eq!(plain("El Sr. García llega mañana a la oficina"), None);
        for text in [
            "Escríbeme cuando puedas. Mi correo es ana@example.com",
            "Ya está subido. El archivo es src/main.rs",
        ] {
            assert_eq!(with_final_stop(text.to_string()), text);
        }
        assert_eq!(
            plain("Mira la pág. siguiente del informe.").as_deref(),
            Some("Mira la pág. siguiente del informe.")
        );
        let list = "La compra:\n- Pan\n- Leche";
        assert_eq!(with_final_stop(list.to_string()), list);
        let numbered = "Hay dos pasos. Son estos:\n1. Migrar\n2. Probar";
        assert_eq!(with_final_stop(numbered.to_string()), numbered);
    }

    #[test]
    fn unfinished_punctuation_goes_to_the_model() {
        for text in [
            "Mañana tengo reunión con el equipo de producto",
            "Cuál es la capital de Australia.",
            "Oye, me puedes explicar cómo funciona el índice de la base de datos.",
            "Hola, qué tal, cómo va todo.",
            "Y luego lo quiera borrar. le va a ser difícil.",
            "No sé... igual mañana lo vemos.",
            "esto es una frase larga que el modelo de voz no ha puntuado en ningún sitio y que sigue y sigue sin parar hasta que ya no se entiende nada de lo que el que habla quería decir cuando empezó a hablar.",
            // A question that opens after a word or two, or by asking.
            "Y eso cómo se hace.",
            "Oye, tú sabes dónde está el archivo.",
            "Me dirías cómo funciona.",
            "Me podés explicar cómo funciona.",
            "Por qué va tan lento.",
            // A take-back without enough evidence for the rules.
            "Quedamos en Madrid, digo, en Zaragoza.",
            "Quedamos el martes digo el miércoles.",
            "Empieza y sigue con ello porque las. Transcripciones siguen siendo lentas.",
        ] {
            assert_eq!(plain(text), None, "{text}");
        }
        assert_eq!(
            plain_en("What's the fastest way to sort a list in Python."),
            None
        );
        // Asked with its marks, there is nothing left to mend.
        assert!(plain("¿Cuál es la capital de Australia?").is_some());
    }

    #[test]
    fn words_that_only_look_like_a_sign_need_no_model() {
        for text in [
            // "pues" on its own, which the model keeps as well.
            "Vale, pues apúntalo para que el día de lanzamiento hagamos ese cambio.",
            // An ordinal that is not the start of a list item.
            "Lo del monitor de producción y la segunda copia da igual.",
            "Estoy viendo varias cosas que fallan. La primera, si pulso dos veces, no se queda bloqueado.",
            // Two words, not one said twice.
            "Vale, sí, si quieres, empieza ya.",
            // A long sentence that needs no comma.
            "No sé si quieres seguir iterando para hacerlo aún más rápido o si quieres que lo pongamos con alguna otra cosa.",
            "Enséñame la página en el navegador del portátil o dame la dirección del servidor local y miro yo la lista de pruebas que me quedan por hacer en el móvil antes de publicar.",
            // A question word inside a statement.
            "Haz un análisis con calma y me dices cuál crees que es la mejor.",
            "Estoy probando la vía rápida a ver qué tal funciona.",
            "Me pongo una crema por las mañanas, no sé cómo se llama.",
            "Quiero que hagas una investigación de cómo mejorar el rendimiento.",
            // The stop of an abbreviation.
            "Mira los tipos que hay, las medidas, etc., y me haces un resumen.",
            // "digo" as the verb it is.
            "Ahora, si digo la palabra, me la escribe bien.",
            "Es lo que digo siempre.",
        ] {
            assert_eq!(plain(text).as_deref(), Some(text), "{text}");
        }
    }

    #[test]
    fn a_sentence_after_a_question_gets_its_capital() {
        assert_eq!(
            plain("Hola, ¿qué tal? esto es una prueba.").as_deref(),
            Some("Hola, ¿qué tal? Esto es una prueba.")
        );
        assert_eq!(
            plain("Vale, y eso, ¿qué tal? ¿tenemos nuevos datos?").as_deref(),
            Some("Vale, y eso, ¿qué tal? ¿Tenemos nuevos datos?")
        );
        // After a stop it is a sentence cut in two, which the model mends.
        assert_eq!(
            plain("Y luego lo quiera borrar. le va a ser difícil."),
            None
        );
    }

    #[test]
    fn a_question_word_that_may_lack_its_accent_goes_to_the_model() {
        assert_eq!(
            plain("Investiga en internet como lo hacen los demás."),
            None
        );
        assert_eq!(plain("No sé donde lo he dejado."), None);
        // Not a question word without a verb that asks before it.
        let text = "Lo hago como siempre, cuando llegue a casa.";
        assert_eq!(plain(text).as_deref(), Some(text));
        // Nor far from one, where it belongs to something else.
        let text = "Corrige eso y busca también el resto de casos donde pueda pasar.";
        assert_eq!(plain(text).as_deref(), Some(text));
        assert_eq!(
            plain("Averigua en la documentación como se configura el servidor."),
            None
        );
        // Nor in the sentence after one.
        let text = "Mira esto. Funciona como antes.";
        assert_eq!(plain(text).as_deref(), Some(text));
    }

    #[test]
    fn a_term_or_another_language_goes_to_the_model() {
        let text = "Mañana tengo reunión con el equipo de producto a las diez.";
        for (text, term) in [
            ("Las APIs están caídas.", "API"),
            ("Los servidores funcionan correctamente.", "servidor"),
        ] {
            assert_eq!(
                without_model(&PromptInput {
                    text,
                    language: Some("es"),
                    vocabulary: &[term.to_string()],
                    ..PromptInput::default()
                })
                .as_deref(),
                Some(text)
            );
        }

        // "Bercel" may be the dictionary's "Vercel"; one already written
        // right needs nobody.
        let terms = vec!["Vercel".to_string()];
        let misheard = PromptInput {
            text: "Lo estoy dejando en Bercel de momento.",
            language: Some("es"),
            vocabulary: &terms,
            ..PromptInput::default()
        };
        assert_eq!(without_model(&misheard), None);
        assert_eq!(
            without_model(&PromptInput {
                text: "Le he pasado el informe a Maialene.",
                language: Some("es"),
                names: &["Maialen".to_string()],
                ..PromptInput::default()
            }),
            None
        );
        let written = PromptInput {
            text: "Lo estoy dejando en Vercel de momento.",
            language: Some("es"),
            vocabulary: &terms,
            ..PromptInput::default()
        };
        assert!(without_model(&written).is_some());
        // A term offered for its sound alone was not said: Soundex hears
        // "SignedUp" in "siguiente" and in "segunda".
        let terms = vec!["SignedUp".to_string(), "Posthog".to_string()];
        for text in [
            "¿Qué es lo siguiente? ¿Con qué podemos continuar?",
            "La segunda no es un fallo como tal.",
        ] {
            let sounds_alike = PromptInput {
                text,
                language: Some("es"),
                vocabulary: &terms,
                ..PromptInput::default()
            };
            assert!(without_model(&sounds_alike).is_some(), "{text}");
        }
        for text in [
            "Vale, y post hoc, ¿qué tal? ¿Tenemos nuevos datos?",
            "Usa el correo que tenemos de Signet Upp.",
            "Lo he mirado en posthog esta mañana.",
        ] {
            let misheard = PromptInput {
                text,
                language: Some("es"),
                vocabulary: &terms,
                ..PromptInput::default()
            };
            assert_eq!(without_model(&misheard), None, "{text}");
        }

        // A term written without capitals is the same one where a sentence
        // gives it a capital.
        let terms = vec!["nomi".to_string()];
        for text in [
            "Nomi es la que lleva las cuentas este mes.",
            "Se lo paso a Nomi esta tarde.",
        ] {
            let capitalised = PromptInput {
                text,
                language: Some("es"),
                vocabulary: &terms,
                ..PromptInput::default()
            };
            assert_eq!(without_model(&capitalised).as_deref(), Some(text));
        }

        let french = PromptInput {
            text: "Demain j'ai une réunion avec l'équipe.",
            language: Some("fr"),
            ..PromptInput::default()
        };
        assert_eq!(without_model(&french), None);
        let unknown = PromptInput {
            text,
            ..PromptInput::default()
        };
        assert_eq!(without_model(&unknown), None);
    }
}
