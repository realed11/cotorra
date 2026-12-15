//! Which words of a correction are worth adding to the dictionary.
//!
//! The input is what Cotorra pasted and what the user turned it into. Only
//! substitutions count (one or two words replaced by one or two words), and
//! only when the new words look like a name or a term:
//!
//! - an inner capital or a digit next to letters (`iPhone`, `macOS`, `API`,
//!   `GPT4`), or
//! - a capital in the middle of a sentence (`Marta`, `Cotorra`), or
//! - a word the system spell checker doesn't know in any of the user's
//!   languages (`kubectl`).
//!
//! How far the new word is from the old one is not a gate: a misheard name
//! (`Katora` for `Cotorra`) and a typo fix (`Cotora`) are both worth learning
//! once the new word passes the test above. A capitalised common word at the
//! start of a sentence, or a common word swapped for another, is a rewording
//! and is never learned.

/// Words compared at most; a longer dictation is not followed.
pub const MAX_WORDS: usize = 300;

/// Most substitutions one correction may make before it counts as rewriting.
const MAX_SUBSTITUTIONS: usize = 3;

/// Longest term kept, in characters.
const MAX_TERM_CHARS: usize = 40;

/// A word of the text: as written, and without the punctuation around it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Word<'a> {
    raw: &'a str,
    core: &'a str,
}

fn words(text: &str) -> Vec<Word<'_>> {
    text.split_whitespace()
        .map(|raw| Word {
            raw,
            core: raw.trim_matches(|c: char| !c.is_alphanumeric()),
        })
        .filter(|word| !word.core.is_empty())
        .collect()
}

/// A run of original words the user replaced with a run of new ones; either
/// may be empty.
#[derive(Debug, PartialEq, Eq)]
struct Hunk {
    old: std::ops::Range<usize>,
    new: std::ops::Range<usize>,
}

/// Word-level differences between `old` and `new`, from their longest common
/// subsequence.
fn hunks(old: &[Word], new: &[Word]) -> Vec<Hunk> {
    let (n, m) = (old.len(), new.len());
    // lcs[i][j]: common words of old[i..] and new[j..].
    let mut lcs = vec![vec![0u16; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if old[i].core == new[j].core {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }

    let mut hunks = Vec::new();
    let (mut i, mut j) = (0, 0);
    let mut start: Option<(usize, usize)> = None;
    while i < n || j < m {
        if i < n && j < m && old[i].core == new[j].core {
            if let Some((si, sj)) = start.take() {
                hunks.push(Hunk {
                    old: si..i,
                    new: sj..j,
                });
            }
            i += 1;
            j += 1;
            continue;
        }
        start.get_or_insert((i, j));
        if j < m && (i == n || lcs[i][j + 1] >= lcs[i + 1][j]) {
            j += 1;
        } else {
            i += 1;
        }
    }
    if let Some((si, sj)) = start {
        hunks.push(Hunk {
            old: si..n,
            new: sj..m,
        });
    }
    hunks
}

/// Whether the word at `index` of `words` begins a sentence. The first word
/// does unless the text it was pasted after left a sentence open.
fn starts_sentence(words: &[Word], index: usize, continues_sentence: bool) -> bool {
    match index.checked_sub(1) {
        None => !continues_sentence,
        Some(previous) => words[previous]
            .raw
            .trim_end_matches(['"', '\'', ')', '»', '”', '’'])
            .ends_with(['.', '!', '?', '…', ':']),
    }
}

/// Text that is code, an address or a path rather than a word.
fn looks_like_code(word: &str) -> bool {
    word.contains(['@', '/', '\\', '=', '<', '>', '{', '}', '_', '#', '$', '%'])
}

/// Whether `word` looks like a name or a term; see the module docs.
/// `is_common` says whether the spell checker knows a word.
fn looks_like_term(word: &str, at_sentence_start: bool, is_common: &dyn Fn(&str) -> bool) -> bool {
    let letters = word.chars().filter(|c| c.is_alphabetic()).count();
    if letters == 0 || looks_like_code(word) {
        return false;
    }
    let has_digit = word.chars().any(|c| c.is_numeric());
    let inner_capital = word.chars().skip(1).any(char::is_uppercase);
    let capitalised = word.chars().next().is_some_and(char::is_uppercase);
    if has_digit || inner_capital || (capitalised && !at_sentence_start) {
        return true;
    }
    // The spell checker runs on the main thread. A lower-case correction
    // needs just one call, even when the spelling is new.
    !is_common(word) && (!capitalised || !is_common(&word.to_lowercase()))
}

/// The same candidates are compared across reads while the user types.
/// A prefix may still grow. It becomes a valid shorter name if confirmed.
#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct Candidates {
    pub terms: Vec<String>,
    pub has_prefix: bool,
}

/// Ignore case and a word break when checking for a partial replacement.
/// "post hoc" → "Post" or "PostH" can still become "PostHog".
fn is_prefix(old: &[Word], new: &[Word]) -> bool {
    let letters = |words: &[Word]| {
        words
            .iter()
            .flat_map(|w| w.core.chars())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    let old = letters(old);
    let new = letters(new);
    new.len() < old.len() && old.starts_with(&new)
}

/// Compare replacements without calling the system spell checker on every keystroke.
pub(super) fn candidates(original: &str, edited: &str, continues_sentence: bool) -> Candidates {
    collect(original, edited, continues_sentence, &[], &|_| false)
}

/// The terms worth learning from turning `original` into `edited`.
///
/// `continues_sentence`: the text before the paste left a sentence open, so
/// the first word is mid-sentence. `known` are the dictionary's terms, which
/// are skipped whatever their case.
pub fn learnable_terms(
    original: &str,
    edited: &str,
    continues_sentence: bool,
    known: &[String],
    is_common: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    collect(original, edited, continues_sentence, known, is_common).terms
}

fn collect(
    original: &str,
    edited: &str,
    continues_sentence: bool,
    known: &[String],
    is_common: &dyn Fn(&str) -> bool,
) -> Candidates {
    let old = words(original);
    let new = words(edited);
    if old.is_empty() || old.len() > MAX_WORDS || new.len() > MAX_WORDS * 2 {
        return Candidates::default();
    }

    let hunks = hunks(&old, &new);
    // Words added after the dictation (the user kept typing) are insertions,
    // and so is a sentence added in the middle; neither says anything.
    let changes: Vec<&Hunk> = hunks.iter().filter(|hunk| !hunk.old.is_empty()).collect();
    let replaced: usize = changes.iter().map(|hunk| hunk.old.len()).sum();
    if changes.len() > MAX_SUBSTITUTIONS || replaced > (old.len() / 2).max(2) {
        return Candidates::default();
    }

    let mut found = Candidates::default();
    for hunk in changes {
        if !(1..=2).contains(&hunk.old.len()) || !(1..=2).contains(&hunk.new.len()) {
            continue;
        }
        let all_terms = hunk.new.clone().all(|index| {
            let at_start =
                index == hunk.new.start && starts_sentence(&new, index, continues_sentence);
            looks_like_term(new[index].core, at_start, is_common)
        });
        if !all_terms {
            continue;
        }
        let term = new[hunk.new.clone()]
            .iter()
            .map(|word| word.core)
            .collect::<Vec<_>>()
            .join(" ");
        let count = term.chars().count();
        if !(2..=MAX_TERM_CHARS).contains(&count) {
            continue;
        }
        let already = |list: &[String]| {
            list.iter()
                .any(|known| known.to_lowercase() == term.to_lowercase())
        };
        if already(known) || already(&found.terms) {
            continue;
        }
        found.has_prefix |= is_prefix(&old[hunk.old.clone()], &new[hunk.new.clone()]);
        found.terms.push(term);
    }
    found
}

/// Whether `term`, learned from an earlier state of the same edit, was only
/// the beginning of a word the user had not finished: the text no longer
/// holds it as a word, and holds a longer one that starts with its letters
/// ("Kuber" once "Kubernetes" is there). A term that is simply gone was
/// reworded away, and stays learned.
pub(super) fn grew_into_another(edited: &str, term: &str) -> bool {
    let letters = |text: &str| {
        text.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    let term_words: Vec<&str> = term.split_whitespace().collect();
    let words = words(edited);
    let still_there = words.windows(term_words.len().max(1)).any(|run| {
        run.iter()
            .map(|word| word.core)
            .eq(term_words.iter().copied())
    });
    if still_there {
        return false;
    }
    let begun = letters(term);
    !begun.is_empty()
        && words.iter().any(|word| {
            let whole = letters(word.core);
            whole.len() > begun.len() && whole.starts_with(&begun)
        })
}

/// What the user did to a paste, counted in words: how much of a dictation
/// had to be corrected. Only the counts are kept, never the words.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EditStats {
    /// Words pasted.
    pub words: usize,
    /// Pasted words replaced by others, a change of case included.
    pub substituted: usize,
    /// Pasted words taken out.
    pub deleted: usize,
    /// Words added between the pasted ones. What is typed before the paste
    /// or after it is the user carrying on, not a correction, and is left
    /// out.
    pub inserted: usize,
    /// Words kept whose punctuation changed.
    pub repunctuated: usize,
}

impl EditStats {
    /// Pasted words the user did not keep as they were.
    pub fn corrected(&self) -> usize {
        self.substituted + self.deleted
    }
}

/// Counts the differences between a paste and what the user left of it, from
/// the same word alignment the terms are found with.
pub fn edit_stats(original: &str, edited: &str) -> Option<EditStats> {
    let old = words(original);
    let new = words(edited);
    if old.is_empty() || old.len() > MAX_WORDS || new.len() > MAX_WORDS * 2 {
        return None;
    }
    let mut stats = EditStats {
        words: old.len(),
        ..EditStats::default()
    };
    let mut kept = |olds: std::ops::Range<usize>, news: std::ops::Range<usize>| {
        olds.zip(news)
            .filter(|(i, j)| old[*i].raw != new[*j].raw)
            .count()
    };
    let (mut i, mut j) = (0, 0);
    for hunk in hunks(&old, &new) {
        stats.repunctuated += kept(i..hunk.old.start, j..hunk.new.start);
        let (gone, came) = (hunk.old.len(), hunk.new.len());
        let swapped = gone.min(came);
        stats.substituted += swapped;
        stats.deleted += gone - swapped;
        let at_an_end = hunk.old.start == 0 || hunk.old.end == old.len();
        if !at_an_end {
            stats.inserted += came - swapped;
        }
        (i, j) = (hunk.old.end, hunk.new.end);
    }
    stats.repunctuated += kept(i..old.len(), j..new.len());
    Some(stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A spell checker that knows a handful of words.
    fn common(word: &str) -> bool {
        [
            "the", "meeting", "with", "send", "it", "to", "tomorrow", "is", "at", "we", "parrot",
            "cotorra", "hola", "monday", "and", "parakeet", "cat", "dog",
        ]
        .contains(&word)
    }

    fn learn(original: &str, edited: &str) -> Vec<String> {
        learnable_terms(original, edited, false, &[], &common)
    }

    #[test]
    fn only_a_prefix_of_the_words_being_replaced_needs_longer() {
        let short = |before, after| candidates(before, after, false).has_prefix;
        assert!(short("Mira post hoc.", "Mira Post."));
        assert!(short("Mira post hoc.", "Mira PostHo."));
        assert!(short("Con Ángela.", "Con Áng."));
        assert!(!short("Mira post hoc.", "Mira PostHog."));
        assert!(!short("Mira post hoc.", "Mira PostHoc."));
        assert!(!short("Llama a marta.", "Llama a Marta."));
        assert!(!short("PostHog usa Mail.", "PostHog usa Post."));
    }

    #[test]
    fn a_name_fixed_mid_sentence_is_learned() {
        assert_eq!(
            learn("Send it to marta tomorrow.", "Send it to Marta tomorrow."),
            vec!["Marta"]
        );
        assert_eq!(
            learn(
                "The meeting with Catora is at noon",
                "The meeting with Cotorra is at noon"
            ),
            vec!["Cotorra"]
        );
    }

    #[test]
    fn a_misheard_pair_of_words_becomes_one_term() {
        assert_eq!(
            learn("We use cube control daily", "We use kubectl daily"),
            vec!["kubectl"]
        );
        assert_eq!(
            learn("Open the i phone app", "Open the iPhone app"),
            vec!["iPhone"]
        );
        assert_eq!(
            learn("Ask Ana Belen now", "Ask Ana Belén now"),
            vec!["Belén"]
        );
    }

    #[test]
    fn inner_capitals_and_digits_count_even_at_a_sentence_start() {
        assert_eq!(learn("Mac os is fine", "macOS is fine"), vec!["macOS"]);
        assert_eq!(learn("Gpt four is out", "GPT4 is out"), vec!["GPT4"]);
    }

    #[test]
    fn a_capital_at_a_sentence_start_is_just_grammar() {
        assert!(learn("parrot is here", "Parrot is here").is_empty());
        assert!(learn("It works. parrot is here", "It works. Parrot is here").is_empty());
    }

    #[test]
    fn a_dictation_that_continues_a_sentence_has_no_start() {
        assert_eq!(
            learnable_terms("parrot is here", "Cotorra is here", true, &[], &common),
            vec!["Cotorra"]
        );
    }

    #[test]
    fn common_words_swapped_for_common_words_are_rewording() {
        assert!(learn("Send it to the cat", "Send it to the dog").is_empty());
        assert!(learn("The parakeet is here", "The parrot is here").is_empty());
    }

    #[test]
    fn insertions_deletions_and_rewrites_teach_nothing() {
        assert!(learn("Send it", "Send it to Marta").is_empty());
        assert!(learn("Send it to Marta", "Send it").is_empty());
        assert!(learn(
            "We meet with the team on monday at noon",
            "Nos vemos con Ana, Pedro y Luis el Lunes"
        )
        .is_empty());
        // Three words for one is not a substitution.
        assert!(learn("Ask the big cat now", "Ask Kubernetes now").is_empty());
    }

    #[test]
    fn known_terms_and_code_are_skipped() {
        let known = vec!["marta".to_string()];
        assert!(learnable_terms(
            "Send it to marta",
            "Send it to Marta",
            false,
            &known,
            &common
        )
        .is_empty());
        assert!(learn("Mail dani at home", "Mail dani@example.com at home").is_empty());
        assert!(learn("Open the file", "Open the src/main.rs").is_empty());
    }

    #[test]
    fn several_fixes_are_learned_once_each() {
        assert_eq!(
            learn(
                "send it to marta and then to pedro and marta again",
                "send it to Marta and then to Pedro and Marta again"
            ),
            vec!["Marta", "Pedro"]
        );
    }

    #[test]
    fn edits_are_counted_in_words_of_the_paste() {
        let stats = |old, new| edit_stats(old, new).unwrap();
        let none = stats("Llama a Marta mañana.", "Llama a Marta mañana.");
        assert_eq!((none.words, none.corrected(), none.inserted), (4, 0, 0));

        let name = stats("Llama a marta mañana.", "Llama a Marta mañana.");
        assert_eq!((name.substituted, name.deleted, name.inserted), (1, 0, 0));

        // Two words for one: one swapped, one taken out.
        let joined = stats("Mira post hoc aquí.", "Mira PostHog aquí.");
        assert_eq!((joined.substituted, joined.deleted), (1, 1));

        let added = stats("Llama a Marta mañana.", "Llama hoy a Marta mañana.");
        assert_eq!((added.corrected(), added.inserted), (0, 1));

        let comma = stats("Hola Marta te llamo.", "Hola, Marta, te llamo.");
        assert_eq!((comma.corrected(), comma.repunctuated), (0, 2));
    }

    #[test]
    fn carrying_on_typing_is_not_a_correction() {
        let stats = |old, new| edit_stats(old, new).unwrap();
        let after = stats("Llama a Marta.", "Llama a Marta. Y dile que voy.");
        assert_eq!((after.corrected(), after.inserted), (0, 0));
        let before = stats("llama a Marta.", "Por favor, llama a Marta.");
        assert_eq!((before.corrected(), before.inserted), (0, 0));
        // The last word swapped and more typed after it: one correction.
        let both = stats("Llama a marta", "Llama a Marta y dile que voy");
        assert_eq!((both.substituted, both.inserted), (1, 0));
        assert_eq!(edit_stats("", "Hola"), None);
    }

    #[test]
    fn a_term_that_grew_was_only_half_typed() {
        assert!(grew_into_another("Usamos Kubernetes a diario", "Kuber"));
        assert!(grew_into_another("Mira PostHog aquí", "Post"));
        // Still there, or reworded away: it stays learned.
        assert!(!grew_into_another("Usamos Kuber a diario", "Kuber"));
        assert!(!grew_into_another("Usamos otra cosa", "Kuber"));
        assert!(!grew_into_another("Con T3 Code va bien", "T3 Code"));
    }

    #[test]
    fn hunks_pair_replaced_runs() {
        let old = words("a b c d");
        let new = words("a x c d e");
        assert_eq!(
            hunks(&old, &new),
            vec![
                Hunk {
                    old: 1..2,
                    new: 1..2
                },
                Hunk {
                    old: 4..4,
                    new: 4..5
                },
            ]
        );
    }
}
