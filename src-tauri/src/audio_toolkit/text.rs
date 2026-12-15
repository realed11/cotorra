use icu_normalizer::ComposingNormalizerBorrowed;
use natural::phonetics::soundex;
use once_cell::sync::Lazy;
use regex::Regex;
use strsim::levenshtein;

/// Builds an n-gram string by cleaning and concatenating words
///
/// Strips punctuation from each word, lowercases, and joins without spaces.
/// This allows matching "Charge B" against "ChargeBee".
fn build_ngram(words: &[&str]) -> String {
    let mut key = String::new();
    for word in words {
        // Compose a decomposed accent before is_alphanumeric can drop it.
        // Keep the original bytes for any term we leave alone.
        let word = ComposingNormalizerBorrowed::new_nfc().normalize(word);
        key.extend(
            word.chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase),
        );
    }
    key
}

fn build_match_key(word: &str) -> String {
    build_ngram(&[word])
}

/// How a run of words is matched to a custom word.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Matching {
    /// Close in writing or in sound.
    Fuzzy,
    /// A suggestion for cleanup, never a direct replacement.
    Hint,
    /// A few letters away in writing and not the term's own letters. For
    /// the text of a speech model that was told the terms: what it still
    /// wrote a letter off ("post hoc" for "Posthog") is the term, and what
    /// it wrote as a plain word is that word.
    NearMiss,
}

struct CustomWordMatchKey {
    word_index: usize,
    key: String,
    len: usize,
    letters: u64,
}

impl CustomWordMatchKey {
    fn new(word_index: usize, key: String) -> Self {
        Self {
            word_index,
            len: key.chars().count(),
            letters: letter_set(&key),
            key,
        }
    }
}

/// Each edit can add at most one missing letter and remove at most one
/// extra one. Two letters sharing a bit only makes this lower bound looser.
fn letter_set(key: &str) -> u64 {
    key.chars().fold(0, |set, c| set | (1 << (c as u32 % 64)))
}

/// Soundex keeps the initial and at most three consonant codes. Only
/// trust a more distant hint if they all fit and the last consonant
/// itself agrees ("shiv on" / "Siobhan", "tory" / "Tauri").
fn short_hint_ending(key: &str) -> Option<u8> {
    let mut tail = key.bytes().skip(1).filter(|c| !b"aeiouyhw".contains(c));
    let last = tail.next_back()?;
    (tail.count() < 3).then_some(last)
}

fn build_custom_word_match_keys(
    word: &str,
    word_index: usize,
    matching: Matching,
) -> Vec<CustomWordMatchKey> {
    let primary_key = build_match_key(word);
    let mut keys = Vec::with_capacity(2);

    // The fallback matcher is intentionally limited to ASCII terms. Its
    // whitespace tokenization and Soundex scoring are not suitable for CJK
    // scripts. Unicode custom words remain available to models that accept
    // them as native decode prompts; they are simply skipped by this fallback.
    if is_supported_key(&primary_key, matching) {
        keys.push(CustomWordMatchKey::new(word_index, primary_key.clone()));
    }

    if word.contains('&') {
        let expanded_key = build_match_key(&word.replace('&', " and "));
        if is_supported_key(&expanded_key, matching) && expanded_key != primary_key {
            keys.push(CustomWordMatchKey::new(word_index, expanded_key));
        }
    }

    keys
}

fn is_supported_fuzzy_key(key: &str) -> bool {
    !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric())
}

/// Whether `key` can be matched at all. A near miss is counted in letters
/// alone, so it also holds for the accented letters of a script with two
/// cases ("Cótora" for "Córtora"); where a sign is a whole word, one sign
/// off is another word.
fn is_supported_key(key: &str, matching: Matching) -> bool {
    match matching {
        Matching::Fuzzy | Matching::Hint => is_supported_fuzzy_key(key),
        Matching::NearMiss => {
            !key.is_empty()
                && key
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c.is_lowercase())
        }
    }
}

fn supports_soundex(key: &str) -> bool {
    !key.is_empty() && key.chars().all(|c| c.is_ascii_alphabetic())
}

/// The words a language is held together with. The speech model writes
/// them reliably, so they are never the evidence that a run of words is a
/// term misheard: see [`said_as_written`].
const SMALL_WORDS: &[&str] = &[
    // Spanish
    "a", "al", "con", "de", "del", "e", "el", "en", "es", "la", "las", "le", "les", "lo", "los",
    "me", "mi", "mis", "ni", "no", "nos", "o", "os", "para", "pero", "por", "que", "se", "si",
    "sin", "su", "sus", "te", "tu", "tus", "u", "un", "una", "y", "ya", "yo", // English
    "an", "and", "are", "as", "at", "be", "but", "by", "for", "he", "her", "his", "i", "if", "in",
    "is", "it", "its", "my", "not", "of", "on", "or", "our", "she", "so", "the", "their", "they",
    "to", "us", "was", "we", "you", "your",
];

pub(crate) fn is_small_word(word: &str) -> bool {
    let word = build_match_key(word);
    SMALL_WORDS.contains(&word.as_str())
}

type WordCheck = Box<dyn Fn(&str) -> Option<bool> + Send + Sync>;

/// Says whether a word is an ordinary one of the user's languages; see
/// [`set_ordinary_word_check`].
static ORDINARY_WORD: std::sync::OnceLock<WordCheck> = std::sync::OnceLock::new();

#[cfg(test)]
thread_local! {
    /// A test's own word list, in place of [`ORDINARY_WORD`].
    static ORDINARY_WORDS_HERE: std::cell::RefCell<Option<&'static [&'static str]>> =
        const { std::cell::RefCell::new(None) };
}

/// Runs `check` with `ordinary` as the only ordinary words there are.
#[cfg(test)]
pub(crate) fn with_ordinary_words<T>(
    ordinary: &'static [&'static str],
    check: impl FnOnce() -> T,
) -> T {
    ORDINARY_WORDS_HERE.with(|here| *here.borrow_mut() = Some(ordinary));
    let result = check();
    ORDINARY_WORDS_HERE.with(|here| *here.borrow_mut() = None);
    result
}

/// Gives the matching a way to ask whether a word is an ordinary one (the
/// app asks the system's spell checker), which answers `None` when it
/// cannot tell. Without it no word is, and every near miss of a term counts
/// as before. The first call wins.
pub fn set_ordinary_word_check(check: impl Fn(&str) -> Option<bool> + Send + Sync + 'static) {
    let _ = ORDINARY_WORD.set(Box::new(check));
}

/// Whether `word`, in lower case, is an ordinary word of the user's
/// languages and not a name; `None` when nothing can say.
pub fn ordinary_word(word: &str) -> Option<bool> {
    #[cfg(test)]
    if let Some(words) = ORDINARY_WORDS_HERE.with(|here| *here.borrow()) {
        return Some(words.contains(&word));
    }
    ORDINARY_WORD.get().and_then(|check| check(word))
}

fn is_ordinary_word(word: &str) -> bool {
    ordinary_word(word) == Some(true)
}

/// Whether `heard` and `term` are two ordinary words: "recargo" beside a
/// dictionary's "encargo". A user adds a plain word so that the speech model
/// hears it; another plain word a letter or two away was said as it was
/// written far more often than not, and with nothing in the sentence to tell
/// them apart the cleanup model wrote the term over it every time. A term
/// with a capital, a digit or a sign is a name, and still corrects.
fn two_ordinary_words(heard: &str, term: &str) -> bool {
    let plain = |word: &str| !word.is_empty() && word.chars().all(char::is_lowercase);
    if !plain(term) {
        return false;
    }
    let heard: String = ComposingNormalizerBorrowed::new_nfc()
        .normalize(heard)
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    plain(&heard) && heard != term && is_ordinary_word(term) && is_ordinary_word(&heard)
}

/// Whether the words of a run (`words`, matched to the custom word `term`
/// whose keys are `term_keys`) are no mishearing of it after all.
///
/// The small words of a run are not evidence: "no me" is a letter from
/// "nomi" and "tipo de" two from "T3 Code", and nobody said either term (on
/// real dictations those two sent one in seven to the cleanup model). What
/// is left of the run without them must still be near the term, as "signet"
/// is in "signet as" for "SignedAs", and must not be a plain word beside a
/// plain term (see [`two_ordinary_words`]) or an ordinary word several
/// letters away ([`an_ordinary_word_apart`]). The term's own letters with
/// other spaces ("signed as") always count.
fn said_as_written<'a>(
    words: &[&str],
    term: &str,
    term_keys: impl Iterator<Item = &'a str>,
) -> bool {
    let keys: Vec<&str> = term_keys.collect();
    let joined = build_ngram(words);
    if keys.contains(&joined.as_str()) {
        return false;
    }
    let content: Vec<&str> = if words.len() < 2 {
        words.to_vec()
    } else {
        words
            .iter()
            .copied()
            .filter(|word| !is_small_word(word))
            .collect()
    };
    match content.as_slice() {
        [] => return true,
        [heard] if two_ordinary_words(heard, term) || an_ordinary_word_apart(heard, &keys) => {
            return true
        }
        _ => {}
    }
    if content.len() == words.len() {
        return false;
    }
    let rest = build_ngram(&content);
    let rest_len = rest.chars().count();
    !keys.iter().any(|key| {
        let longest = rest_len.max(key.chars().count());
        levenshtein(&rest, key) * 100 <= longest * MISHEARD_LETTERS_PERCENT
    })
}

/// How many letters in each hundred an ordinary word may differ from a
/// term's and still be that term misheard: "marca" for "Marta" is 20.
/// "pistachos" is 44 from "Posthog" and "posts" 43, and both were said.
const ORDINARY_WORD_LETTERS_PERCENT: usize = 30;

/// Whether `heard`, one word written in lower case, is an ordinary word too
/// far from every key of the term to be it misheard. The speech model
/// writes the words of the language well: one of them several letters from
/// a name was said, and sending its sentence to the cleanup model only
/// risks the rest of it.
fn an_ordinary_word_apart(heard: &str, keys: &[&str]) -> bool {
    let word = heard.trim_matches(|c: char| !c.is_alphanumeric());
    if word.is_empty() || !word.chars().all(char::is_lowercase) {
        return false;
    }
    let run = build_ngram(&[word]);
    let run_len = run.chars().count();
    keys.iter().all(|key| {
        let longest = run_len.max(key.chars().count());
        levenshtein(&run, key) * 100 > longest * ORDINARY_WORD_LETTERS_PERCENT
    }) && is_ordinary_word(word)
}

/// The index and score of the closest dictionary entry below `threshold`.
fn find_best_match(
    candidate: &str,
    custom_word_match_keys: &[CustomWordMatchKey],
    threshold: f64,
    matching: Matching,
) -> Option<(usize, f64)> {
    let candidate_len = candidate.chars().count();
    if !is_supported_key(candidate, matching) || candidate_len > 50 {
        return None;
    }
    // A term's own letters are not a near miss of it, nor of another term
    // a letter away: told the terms, the speech model wrote this one
    // ("posthog" beside "PostDog"), or the plain word ("handy" for "Handy").
    if matching == Matching::NearMiss
        && custom_word_match_keys
            .iter()
            .any(|key| key.key == candidate)
    {
        return None;
    }

    let mut best_match = None;
    let mut best_score = f64::MAX;

    let letters = letter_set(candidate);
    let phonetic = matching != Matching::NearMiss && supports_soundex(candidate);
    for term in custom_word_match_keys {
        let longest = candidate_len.max(term.len);
        let len_diff = candidate_len.abs_diff(term.len);
        if matching != Matching::NearMiss && len_diff > (longest / 4).max(2) {
            continue;
        }

        // Most dictionary entries are nowhere near this run. Don't build
        // an edit-distance matrix for them, even on a large vocabulary.
        let missing = (term.letters & !letters).count_ones();
        let extra = (letters & !term.letters).count_ones();
        let least = len_diff.max(missing.max(extra) as usize);
        let can_sound_alike = phonetic
            && candidate.as_bytes()[0] == term.key.as_bytes()[0]
            && supports_soundex(&term.key);
        // Keep equal scores for direct corrections. Two equally close
        // spellings are a reason to keep what was heard.
        let lower_bound = least as f64 / longest as f64;
        if !can_sound_alike && (lower_bound >= threshold || lower_bound > best_score) {
            continue;
        }

        let edits = levenshtein(candidate, &term.key);
        let levenshtein_score = edits as f64 / longest as f64;
        // Soundex alone hears "SignedAs" in "segunda". Require the same
        // written resemblance as the cleanup check for any replacement.
        // Only a hint to the model can rely on a short phonetic match.
        let phonetic_match = can_sound_alike
            && (edits * 100 <= longest * MISHEARD_LETTERS_PERCENT
                || (matching == Matching::Hint
                    && candidate_len.min(term.len) >= 4
                    && short_hint_ending(candidate)
                        .is_some_and(|last| short_hint_ending(&term.key) == Some(last))))
            && soundex(candidate, &term.key);

        // Combine scores: favor phonetic matches, but also consider string similarity
        let combined_score = if phonetic_match {
            levenshtein_score * 0.3 // Give significant boost to phonetic matches
        } else {
            levenshtein_score
        };

        // Accept if the score is good enough (configurable threshold)
        if combined_score < threshold && combined_score < best_score {
            best_match = Some(term);
            best_score = combined_score;
        } else if matching == Matching::NearMiss
            && combined_score == best_score
            && best_match
                .is_some_and(|best| best.word_index != term.word_index && best.key != term.key)
        {
            best_match = None;
        }
    }

    best_match.map(|m| (m.word_index, best_score))
}

/// The custom words `text` plausibly holds: said as they are, or misheard
/// closely enough over one to three words ("supa base" for "Supabase"). The
/// matching allows a looser `threshold` than [`apply_custom_words`], to find
/// the terms it was not sure enough to write itself.
/// Returned in the order they come up, at most `limit` of them.
pub fn custom_words_in(
    text: &str,
    custom_words: &[String],
    threshold: f64,
    limit: usize,
) -> Vec<String> {
    if custom_words.is_empty() || limit == 0 {
        return Vec::new();
    }
    let fuzzy_keys: Vec<CustomWordMatchKey> = custom_words
        .iter()
        .enumerate()
        .flat_map(|(index, word)| build_custom_word_match_keys(word, index, Matching::Hint))
        .collect();
    // The fuzzy keys are ASCII only; a term in another script still matches
    // when it is said exactly.
    let exact_keys: Vec<String> = custom_words.iter().map(|w| build_match_key(w)).collect();

    let words: Vec<&str> = text.split_whitespace().collect();
    let mut found: Vec<usize> = Vec::new();
    for start in 0..words.len() {
        // Prefer the closest run at each position. "signet up" suggests
        // "SignedUp" without also offering "SignedAs" for "signet". On an
        // exact match, still look for a longer one ("git hub" after "git").
        let mut best = None;
        let mut score = threshold;
        for n in 1..=3.min(words.len() - start) {
            let ngram = build_ngram(&words[start..start + n]);
            if ngram.is_empty() {
                continue;
            }
            if let Some(index) = exact_keys.iter().position(|key| *key == ngram) {
                best = Some(index);
                score = 0.0;
                continue;
            }
            if score == 0.0 {
                continue;
            }
            if let Some((index, closer)) =
                find_best_match(&ngram, &fuzzy_keys, score, Matching::Hint)
            {
                // A long name offered for its sound ("shiv on" for
                // "Siobhan") is a suggestion the model may ignore: only a
                // short term, or a run near it in letters, is held to the
                // small words.
                let keys = || {
                    fuzzy_keys
                        .iter()
                        .filter(|key| key.word_index == index)
                        .map(|key| key.key.as_str())
                };
                let by_sound_alone = keys().all(|key| {
                    let longest = ngram.chars().count().max(key.chars().count());
                    key.chars().count() >= 6
                        && levenshtein(&ngram, key) * 100 > longest * MISHEARD_LETTERS_PERCENT
                });
                if !by_sound_alone
                    && said_as_written(&words[start..start + n], &custom_words[index], keys())
                {
                    continue;
                }
                best = Some(index);
                score = closer;
            }
        }
        if let Some(index) = best.filter(|index| !found.contains(index)) {
            found.push(index);
            if found.len() == limit {
                break;
            }
        }
    }
    found
        .into_iter()
        .map(|index| custom_words[index].clone())
        .collect()
}

/// How many letters in each hundred of a run of words may differ from a
/// term's for the run to be that term misheard: "post hoc" for "Posthog"
/// is 14, "Signet Upp" for "SignedUp" 22, "pos joc" 43. "segunda" is 63
/// from "SignedUp" and "siguiente" 56, two words nobody misheard.
const MISHEARD_LETTERS_PERCENT: usize = 45;

/// Whether `text` may hold `term` written another way: a run of one to
/// three of its words is the term but for a few letters, or for its case
/// and spaces. A phonetic hint alone never calls for cleanup.
pub fn may_be_written_otherwise(text: &str, term: &str) -> bool {
    let key = build_match_key(term);
    let key_len = key.chars().count();
    if key_len == 0 {
        return false;
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    (0..words.len()).any(|start| {
        (1..=3.min(words.len() - start)).any(|n| {
            let heard = &words[start..start + n];
            let run = build_ngram(heard);
            let longest = run.chars().count().max(key_len);
            !run.is_empty()
                && levenshtein(&run, &key) * 100 <= longest * MISHEARD_LETTERS_PERCENT
                && !said_as_written(heard, term, std::iter::once(key.as_str()))
        })
    })
}

/// Applies custom word corrections to transcribed text using fuzzy matching
///
/// This function corrects words in the input text by finding the best matches
/// from a list of custom words using a combination of:
/// - Levenshtein distance for string similarity
/// - Soundex phonetic matching for pronunciation similarity
/// - N-gram matching for multi-word speech artifacts (e.g., "Charge B" -> "ChargeBee")
///
/// # Arguments
/// * `text` - The input text to correct
/// * `custom_words` - List of custom words to match against
/// * `threshold` - Maximum similarity score to accept (0.0 = exact match, 1.0 = any match)
///
/// # Returns
/// The corrected text with custom words applied
pub fn apply_custom_words(text: &str, custom_words: &[String], threshold: f64) -> String {
    correct_custom_words(text, custom_words, threshold, Matching::Fuzzy)
}

/// [`apply_custom_words`] for the text of a speech model that was already
/// told the custom words: only a run of words a few letters away from one
/// is corrected. A like sound is not enough, and neither is the term's own
/// letters in another case, which the model chose knowing the term.
pub fn apply_custom_words_near_misses(
    text: &str,
    custom_words: &[String],
    threshold: f64,
) -> String {
    correct_custom_words(text, custom_words, threshold, Matching::NearMiss)
}

fn correct_custom_words(
    text: &str,
    custom_words: &[String],
    threshold: f64,
    matching: Matching,
) -> String {
    if custom_words.is_empty() {
        return text.to_string();
    }

    // Pre-compute normalized comparison keys to avoid repeated allocations.
    let custom_word_match_keys: Vec<CustomWordMatchKey> = custom_words
        .iter()
        .enumerate()
        .flat_map(|(index, word)| build_custom_word_match_keys(word, index, matching))
        .collect();

    let words: Vec<&str> = text.split_whitespace().collect();
    let mut result = Vec::new();
    let mut i = 0;

    while i < words.len() {
        let mut best_match: Option<(usize, &String, f64)> = None;

        // Consider n-grams up to three words and choose the closest match. A
        // longest-first match can consume a following ordinary word when both
        // candidates happen to share a Soundex code (for example,
        // "Charge B, che" matching "ChargeBee").
        for n in (1..=3).rev() {
            if i + n > words.len() {
                continue;
            }

            let ngram_words = &words[i..i + n];
            // Do not consume across a punctuation boundary. In
            // "Charge B, che", the comma closes the candidate at "B,".
            if ngram_words[..n.saturating_sub(1)]
                .iter()
                .any(|word| !extract_punctuation(word).1.is_empty())
            {
                continue;
            }
            let ngram = build_ngram(ngram_words);

            if let Some((index, score)) =
                find_best_match(&ngram, &custom_word_match_keys, threshold, matching)
            {
                let replacement = &custom_words[index];
                let keys = custom_word_match_keys
                    .iter()
                    .filter(|key| key.word_index == index)
                    .map(|key| key.key.as_str());
                if said_as_written(ngram_words, replacement, keys) {
                    continue;
                }
                // "a Posthog" is one letter from "Posthog", and so is
                // "signed up a" from "SignedUp": the words around a run
                // that is already as near are not part of the term.
                if n > 1
                    && holds_a_nearer_run(
                        ngram_words,
                        &ngram,
                        replacement,
                        &custom_word_match_keys,
                        custom_words,
                    )
                {
                    continue;
                }
                let is_better = best_match
                    .as_ref()
                    .is_none_or(|(_, _, best_score)| score < *best_score);
                if is_better {
                    best_match = Some((n, replacement, score));
                }
            }
        }

        if let Some((n, replacement, _)) = best_match {
            let ngram_words = &words[i..i + n];
            // Extract punctuation from first and last words of the n-gram.
            let (prefix, _) = extract_punctuation(ngram_words[0]);
            // A final decomposed accent belongs to the replaced word,
            // not the punctuation we keep after it.
            let last = ComposingNormalizerBorrowed::new_nfc().normalize(ngram_words[n - 1]);
            let (_, suffix) = extract_punctuation(&last);

            // Preserve case from first word.
            let corrected = preserve_case_pattern(ngram_words[0], replacement);

            result.push(format!("{}{}{}", prefix, corrected, suffix));
            i += n;
        } else {
            result.push(words[i].to_string());
            i += 1;
        }
    }

    result.join(" ")
}

/// Whether a shorter run of `words` is as near to `term` as all of them
/// joined (`joined`) are.
fn holds_a_nearer_run(
    words: &[&str],
    joined: &str,
    term: &str,
    keys: &[CustomWordMatchKey],
    custom_words: &[String],
) -> bool {
    let keys: Vec<&str> = keys
        .iter()
        .filter(|key| custom_words[key.word_index] == term)
        .map(|key| key.key.as_str())
        .collect();
    let distance = |run: &str| keys.iter().map(|key| levenshtein(run, key)).min();
    let Some(whole) = distance(joined) else {
        return false;
    };
    (1..words.len()).any(|len| {
        words
            .windows(len)
            .any(|run| distance(&build_ngram(run)).is_some_and(|shorter| shorter <= whole))
    })
}

/// Preserves the case pattern of the original word when applying a replacement
fn preserve_case_pattern(original: &str, replacement: &str) -> String {
    if original.chars().all(|c| c.is_uppercase()) {
        replacement.to_uppercase()
    } else if original.chars().next().is_some_and(|c| c.is_uppercase()) {
        let mut chars: Vec<char> = replacement.chars().collect();
        if let Some(first_char) = chars.get_mut(0) {
            *first_char = first_char.to_uppercase().next().unwrap_or(*first_char);
        }
        chars.into_iter().collect()
    } else {
        replacement.to_string()
    }
}

/// Extracts punctuation prefix and suffix from a word
fn extract_punctuation(word: &str) -> (&str, &str) {
    // String slices use byte offsets. Derive both boundaries from char_indices
    // so multibyte punctuation such as `。` and `「」` can never be split.
    let prefix_end = word
        .char_indices()
        .find(|(_, c)| c.is_alphanumeric())
        .map(|(index, _)| index)
        .unwrap_or(word.len());
    let suffix_start = word
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_alphanumeric())
        .map(|(index, c)| index + c.len_utf8())
        .unwrap_or(0);

    let prefix = if prefix_end > 0 {
        &word[..prefix_end]
    } else {
        ""
    };

    let suffix = if suffix_start < word.len() {
        &word[suffix_start..]
    } else {
        ""
    };

    (prefix, suffix)
}

/// Evidence for the language of the text being cleaned.
///
/// This intentionally describes the transcription output, not Handy's UI
/// language. Unknown output languages fail closed: built-in filler removal is
/// skipped rather than applying a language profile speculatively.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutputLanguageEvidence {
    UserSelected(String),
    ModelConstrained(String),
    /// The transcription model itself identified the language (audio-based
    /// LID, e.g. Whisper in auto mode).
    ModelDetected(String),
    /// Handy's spoken-language detector picked it, and the model ran with it.
    Detected(String),
    /// Detected from the transcribed text with high confidence, constrained to
    /// the model's supported languages. Weakest accepted evidence.
    TextDetected(String),
    TranslatedToEnglish,
    Unknown,
}

impl OutputLanguageEvidence {
    pub(crate) fn language(&self) -> Option<&str> {
        match self {
            Self::UserSelected(language)
            | Self::ModelConstrained(language)
            | Self::ModelDetected(language)
            | Self::Detected(language)
            | Self::TextDetected(language) => Some(language),
            Self::TranslatedToEnglish => Some("en"),
            Self::Unknown => None,
        }
    }
}

/// Filler tokens that are not lexical words in any language Handy's models can
/// output, so removing them cannot corrupt text regardless of the (possibly
/// unknown) output language. Kept deliberately conservative: anything that is a
/// real word somewhere ("um" pt/de, "ha" es, "ah"/"eh" interjections, "mm"
/// millimetres) belongs in the language-gated lists instead.
const UNIVERSAL_FILLER_WORDS: &[&str] = &[
    "uh", "uhm", "umm", "uhh", "uhhh", "ehh", "ehm", "ahm", "hmm", "hm", "mmm", "хм", "ммм",
];

/// Filler words that are only safe to remove with evidence for the output
/// language, because the same token is a real word elsewhere (e.g. Portuguese
/// "um" = "a/an", German "um" = "at/around", Spanish "ha" = "has").
fn gated_filler_words_for_language(lang: &str) -> &'static [&'static str] {
    let base_lang = lang.split(&['-', '_'][..]).next().unwrap_or(lang);

    match base_lang {
        "en" => &["um", "ah", "eh"],
        "de" => &["äh", "ähm"],
        "fr" => &["euh"],
        _ => &[],
    }
}

static MULTI_SPACE_PATTERN: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s{2,}").unwrap());

/// Collapses repeated words (3+ repetitions) to a single instance.
/// E.g., "wh wh wh wh" -> "wh", "I I I I" -> "I"
fn collapse_stutters(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return text.to_string();
    }

    let mut result: Vec<&str> = Vec::new();
    let mut i = 0;

    while i < words.len() {
        let word = words[i];
        let word_lower = word.to_lowercase();

        if word_lower.chars().all(|c| c.is_alphabetic()) {
            // Count consecutive repetitions (case-insensitive)
            let mut count = 1;
            while i + count < words.len() && words[i + count].to_lowercase() == word_lower {
                count += 1;
            }

            // If 3+ repetitions, collapse to single instance
            if count >= 3 {
                result.push(word);
                i += count;
            } else {
                result.push(word);
                i += 1;
            }
        } else {
            result.push(word);
            i += 1;
        }
    }

    result.join(" ")
}

/// Whether a word appended to `kept` would open a sentence: nothing but
/// whitespace so far, or the last visible character ends a sentence.
fn opens_sentence(kept: &str) -> bool {
    kept.trim_end()
        .chars()
        .next_back()
        .is_none_or(|c| matches!(c, '.' | '!' | '?' | '…'))
}

/// Appends `segment` to `kept`. While `capital_owed` is set, the first
/// alphanumeric character of `segment` is uppercased and the debt is settled.
fn push_restoring_capital(kept: &mut String, segment: &str, capital_owed: &mut bool) {
    if *capital_owed {
        if let Some((index, first)) = segment.char_indices().find(|(_, c)| c.is_alphanumeric()) {
            *capital_owed = false;
            kept.push_str(&segment[..index]);
            kept.extend(first.to_uppercase());
            kept.push_str(&segment[index + first.len_utf8()..]);
            return;
        }
    }
    kept.push_str(segment);
}

/// Deletes every match of one filler pattern. A capitalized filler that opened
/// a sentence hands its capital to the word that takes its place, so
/// "Um, so I think" becomes "So I think" rather than "so I think".
fn remove_filler_matches(text: &str, pattern: &Regex) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut resume = 0;
    let mut capital_owed = false;

    for filler in pattern.find_iter(text) {
        push_restoring_capital(&mut kept, &text[resume..filler.start()], &mut capital_owed);
        let capitalized = filler.as_str().starts_with(char::is_uppercase);
        capital_owed |= capitalized && opens_sentence(&kept);
        resume = filler.end();
    }
    push_restoring_capital(&mut kept, &text[resume..], &mut capital_owed);

    kept
}

/// Removes filler words from transcription output when enabled.
///
/// Built-in removal is two-tiered: [`UNIVERSAL_FILLER_WORDS`] apply regardless
/// of language evidence, while [`gated_filler_words_for_language`] tokens are
/// only removed when the output language is known. A custom list is an
/// explicit user override and replaces both tiers without requiring language
/// evidence. `Some(empty vec)` disables removal, preserving the legacy
/// power-user setting. The master toggle takes precedence over both built-in
/// and custom lists.
///
/// # Arguments
/// * `text` - The raw transcription text to filter
/// * `language` - Evidence for the language of the transcription output
/// * `custom_filler_words` - Optional user-provided filler word list. `Some(vec)` overrides
///   language defaults; `Some(empty vec)` disables filtering; `None` uses language defaults.
/// * `enabled` - Whether filler-word removal is enabled
///
/// # Returns
/// The text with configured filler words removed
pub fn remove_filler_words(
    text: &str,
    language: &OutputLanguageEvidence,
    custom_filler_words: &Option<Vec<String>>,
    enabled: bool,
) -> String {
    if !enabled {
        return text.to_string();
    }

    // Build filler patterns from custom list or the built-in tiers
    let patterns: Vec<Regex> = match custom_filler_words {
        Some(words) => words
            .iter()
            .filter_map(|word| Regex::new(&format!(r"(?i)\b{}\b[,.]?", regex::escape(word))).ok())
            .collect(),
        None => UNIVERSAL_FILLER_WORDS
            .iter()
            .chain(
                language
                    .language()
                    .map(gated_filler_words_for_language)
                    .unwrap_or_default(),
            )
            .map(|word| Regex::new(&format!(r"(?i)\b{}\b[,.]?", regex::escape(word))).unwrap())
            .collect(),
    };

    // Remove filler words
    let mut filtered = text.to_string();
    for pattern in &patterns {
        filtered = remove_filler_matches(&filtered, pattern);
    }

    filtered
}

/// Applies non-filler transcription cleanup.
///
/// Kept separate from [`remove_filler_words`] so disabling filler deletion
/// does not also disable the existing repeated-word and whitespace cleanup.
pub fn normalize_transcription_output(text: &str) -> String {
    let mut normalized = collapse_stutters(text);

    // Clean up multiple spaces to single space
    normalized = MULTI_SPACE_PATTERN
        .replace_all(&normalized, " ")
        .to_string();

    // Trim leading/trailing whitespace
    normalized.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terms(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    /// Runs `check` with a spell checker that knows only `ordinary`.
    fn knowing<T>(ordinary: &'static [&'static str], check: impl FnOnce() -> T) -> T {
        with_ordinary_words(ordinary, check)
    }

    #[test]
    fn small_words_are_not_a_term_misheard() {
        // From real dictations with "nomi" and "T3 Code" in the dictionary.
        let dictionary = terms(&["nomi", "T3 Code", "SignedAs", "Posthog"]);
        for said in [
            "Eso no me convence mucho.",
            "Ni mi hermano ni yo vamos.",
            "Es un tipo de letra nuevo.",
            "No, mira, lo dejamos así.",
        ] {
            for term in &dictionary {
                assert!(!may_be_written_otherwise(said, term), "{term} in {said}");
            }
            assert!(
                custom_words_in(said, &dictionary, 0.4, 20).is_empty(),
                "{said}"
            );
            assert_eq!(apply_custom_words(said, &dictionary, 0.4), said);
            assert_eq!(apply_custom_words_near_misses(said, &dictionary, 0.4), said);
        }
        // The term's own letters with other spaces, and a run whose other
        // word is the one misheard, still count.
        assert!(may_be_written_otherwise(
            "Lo abro en signed as ahora.",
            "SignedAs"
        ));
        assert!(may_be_written_otherwise(
            "Lo abro en signet as ahora.",
            "SignedAs"
        ));
        assert!(may_be_written_otherwise("Míralo en post hoc.", "Posthog"));
        assert!(may_be_written_otherwise("Hablo con nami luego.", "nomi"));
        assert_eq!(
            custom_words_in("Lo abro en te tres code ahora.", &dictionary, 0.4, 20),
            terms(&["T3 Code"])
        );
    }

    #[test]
    fn an_ordinary_word_is_not_another_ordinary_word_misheard() {
        let dictionary = terms(&["encargo", "cuenta", "Marta", "Posthog"]);
        knowing(
            &["encargo", "recargo", "cuenta", "cuento", "marca", "marta"],
            || {
                for said in ["El recargo es para Julia.", "Te cuento lo del recargo."] {
                    assert!(!may_be_written_otherwise(said, "encargo"), "{said}");
                    assert!(!may_be_written_otherwise(said, "cuenta"), "{said}");
                    assert_eq!(apply_custom_words_near_misses(said, &dictionary, 0.3), said);
                    assert_eq!(apply_custom_words(said, &dictionary, 0.3), said);
                    assert!(custom_words_in(said, &dictionary, 0.4, 20).is_empty());
                }
                // A word the checker does not know may be the term misheard, and
                // a name still corrects an ordinary word.
                assert!(may_be_written_otherwise(
                    "El encarjo es para Julia.",
                    "encargo"
                ));
                assert!(may_be_written_otherwise("Quedo con marca luego.", "Marta"));
            },
        );
        // With nothing to ask, as before.
        assert!(may_be_written_otherwise(
            "El recargo es para Julia.",
            "encargo"
        ));
    }

    #[test]
    fn an_ordinary_word_several_letters_from_a_name_was_said() {
        knowing(&["pistachos", "posts", "marca", "ella"], || {
            for (said, term) in [
                ("Compra pistachos y algo de fruta.", "Posthog"),
                ("He visto los posts de ayer.", "Posthog"),
                ("Se lo digo a ella luego.", "Elena"),
            ] {
                assert!(!may_be_written_otherwise(said, term), "{said}");
            }
            // Near enough, capitalised like a name, or no word at all.
            assert!(may_be_written_otherwise("Quedo con marca luego.", "Marta"));
            assert!(may_be_written_otherwise("Míralo en Pistachos.", "Posthog"));
            assert!(may_be_written_otherwise("Míralo en postog.", "Posthog"));
        });
        assert!(may_be_written_otherwise(
            "Compra pistachos y algo de fruta.",
            "Posthog"
        ));
    }

    #[test]
    fn custom_words_in_finds_the_terms_a_text_holds() {
        let dictionary = terms(&["Vercel", "Plumify", "Supabase", "Rumbo", "Kubernetes"]);
        // Said exactly, said in pieces, and misheard; in the order they come up.
        assert_eq!(
            custom_words_in(
                "He subido la migración a supa base y he apuntado la tarea en rumbo para el equipo de plumi fai.",
                &dictionary,
                0.4,
                20,
            ),
            terms(&["Supabase", "Rumbo", "Plumify"])
        );
        assert_eq!(
            custom_words_in(
                "The app is built with tory and it runs para keet for speech and lama c p p for the cleanup.",
                &terms(&["Tauri", "Parakeet", "llama.cpp", "Zustand"]),
                0.4,
                20,
            ),
            terms(&["Tauri", "Parakeet", "llama.cpp"])
        );
    }

    #[test]
    fn a_phonetic_collision_neither_rewrites_a_word_nor_hints_it_to_cleanup() {
        let dictionary = terms(&["SignedAs", "SignedUp"]);
        for text in [
            "La segunda revisión.",
            "Vamos al siguiente paso.",
            "Segunda",
            "Siguiente",
        ] {
            assert_eq!(apply_custom_words(text, &dictionary, 0.18), text);
            assert!(
                custom_words_in(text, &dictionary, 0.4, 20).is_empty(),
                "{text}"
            );
        }
        assert_eq!(
            apply_custom_words("revisa signetup", &dictionary, 0.18),
            "revisa SignedUp"
        );
        assert_eq!(
            custom_words_in("revisa signet up", &dictionary, 0.4, 20),
            ["SignedUp"]
        );
    }

    #[test]
    fn a_distant_name_can_be_suggested_without_replacing_the_words() {
        let names = terms(&["Siobhan", "Dublin"]);
        let text = "I told shiv on about it.";
        assert_eq!(custom_words_in(text, &names, 0.25, 20), ["Siobhan"]);
        assert_eq!(apply_custom_words(text, &names, 0.18), text);
        assert!(!may_be_written_otherwise(text, "Siobhan"));
    }

    #[test]
    fn a_shorter_prefix_does_not_hide_an_exact_split_name() {
        let dictionary = terms(&["Git", "GitHub", "GitHub Desktop"]);
        assert_eq!(
            custom_words_in("Abre git hub desktop.", &dictionary, 0.4, 1),
            ["GitHub Desktop"]
        );
        assert_eq!(
            custom_words_in("Usamos git y git hub.", &dictionary, 0.4, 20),
            ["Git", "GitHub"]
        );
    }

    #[test]
    fn custom_words_in_leaves_out_terms_that_were_not_said() {
        let dictionary = terms(&["Kubernetes", "Supabase", "Plumify"]);
        assert!(custom_words_in(
            "Mañana tengo reunión con el equipo de producto a las diez.",
            &dictionary,
            0.4,
            20
        )
        .is_empty());
        assert!(custom_words_in("anything", &[], 0.4, 20).is_empty());
    }

    #[test]
    fn a_term_written_otherwise_is_a_few_letters_away_not_a_like_sound() {
        for (text, term) in [
            ("Vale, y post hoc, ¿qué tal?", "Posthog"),
            ("el correo de Signet Upp.", "SignedUp"),
            ("lo he subido a ver cel", "Vercel"),
            ("está en supa base", "Supabase"),
            ("lo vi en posthog", "Posthog"),
        ] {
            assert!(may_be_written_otherwise(text, term), "{text}");
        }
        for (text, term) in [
            ("¿Qué es lo siguiente?", "SignedUp"),
            ("La segunda no es un fallo.", "SignedUp"),
            ("¿Con qué podemos continuar?", "Posthog"),
            ("", "Posthog"),
            ("Mañana tengo reunión.", "…"),
        ] {
            assert!(!may_be_written_otherwise(text, term), "{text}");
        }
    }

    #[test]
    fn a_model_told_the_terms_is_corrected_only_a_few_letters_off() {
        let terms = vec![
            "Posthog".to_string(),
            "SignedUp".to_string(),
            "Handy".to_string(),
        ];
        for (heard, written) in [
            (
                "si digo post hoc, me lo pilla",
                "si digo Posthog, me lo pilla",
            ),
            ("lo de post-hoc no pasa nada", "lo de Posthog no pasa nada"),
            ("el correo de Signetup.", "el correo de SignedUp."),
        ] {
            assert_eq!(apply_custom_words_near_misses(heard, &terms, 0.18), written);
        }
        for text in [
            // The term's own letters: the model chose the plain word.
            "it is very handy to have",
            "I signed up a friend",
            // Already written, beside a short word.
            "se lo paso a Posthog y a SignedUp",
            // Near in sound only.
            "la segunda vez que lo pruebo",
            "lo miro en posdok ahora",
        ] {
            assert_eq!(apply_custom_words_near_misses(text, &terms, 0.18), text);
        }
    }

    #[test]
    fn a_term_written_right_is_not_a_near_miss_of_another() {
        let terms = terms(&["Posthog", "PostDog"]);
        for text in ["lo miro en posthog ahora", "lo miro en Postdog ahora"] {
            assert_eq!(apply_custom_words_near_misses(text, &terms, 0.18), text);
        }
    }

    #[test]
    fn near_misses_use_the_configured_distance_and_canonical_letters() {
        let post = terms(&["Posthog"]);
        assert_eq!(apply_custom_words_near_misses("post", &post, 0.18), "post");
        assert_eq!(
            apply_custom_words_near_misses("post", &post, 0.50),
            "Posthog"
        );
        let composed = terms(&["Córtora"]);
        let decomposed = "CO\u{301}RTORA";
        assert_eq!(
            apply_custom_words_near_misses("Vino Perake\u{301}.", &terms(&["Paraké"]), 0.18),
            "Vino Paraké."
        );
        assert_eq!(
            apply_custom_words_near_misses(decomposed, &composed, 0.18),
            decomposed
        );
        assert_eq!(
            apply_custom_words_near_misses("CóRtOrA", &terms(&[decomposed]), 0.18),
            "CóRtOrA"
        );
        assert_eq!(
            apply_custom_words_near_misses("Lo vio en Co\u{301}tora.", &composed, 0.18),
            "Lo vio en Córtora."
        );
    }

    #[test]
    fn a_tie_is_not_enough_to_pick_a_dictionary_spelling() {
        assert_eq!(
            apply_custom_words_near_misses("Ver post hoc.", &terms(&["PostHog", "Post Hog"]), 0.18),
            "Ver PostHog."
        );
        for choices in [["PostDog", "PostHog"], ["PostHog", "PostDog"]] {
            assert_eq!(
                apply_custom_words_near_misses("Ver PostLog.", &terms(&choices), 0.18),
                "Ver PostLog."
            );
        }
    }

    #[test]
    fn a_near_miss_counts_accented_letters_and_no_other_script() {
        let terms = terms(&["Córtora", "東京スカイツリー"]);
        assert_eq!(
            apply_custom_words_near_misses("abro Cótora y cortora ahora", &terms, 0.18),
            "abro Córtora y Córtora ahora"
        );
        let other_script = "東京スカイツリ一 に行く";
        assert_eq!(
            apply_custom_words_near_misses(other_script, &terms, 0.18),
            other_script
        );
    }

    #[test]
    fn the_words_beside_a_term_are_not_taken_into_it() {
        let terms = vec!["Vercel".to_string(), "Posthog".to_string()];
        assert_eq!(
            apply_custom_words("lo subo a vercel y a posthog", &terms, 0.18),
            "lo subo a Vercel y a Posthog"
        );
        assert_eq!(
            apply_custom_words("lo subo a bercel hoy", &terms, 0.18),
            "lo subo a Vercel hoy"
        );
    }

    #[test]
    fn custom_words_in_stops_at_the_limit_and_lists_each_term_once() {
        let dictionary = terms(&["Rumbo", "Vercel", "Tauri"]);
        let text = "rumbo and vercel and rumbo again and tauri";
        assert_eq!(
            custom_words_in(text, &dictionary, 0.4, 2),
            terms(&["Rumbo", "Vercel"])
        );
        assert_eq!(
            custom_words_in(text, &dictionary, 0.4, 20),
            terms(&["Rumbo", "Vercel", "Tauri"])
        );
        assert!(custom_words_in(text, &dictionary, 0.4, 0).is_empty());
    }

    #[test]
    fn custom_words_in_matches_other_scripts_only_exactly() {
        let dictionary = terms(&["Añover", "東京"]);
        assert_eq!(
            custom_words_in("vivo en añover, cerca de 東京 no", &dictionary, 0.4, 20),
            terms(&["Añover", "東京"])
        );
    }

    /// Exercise the complete cleanup sequence with an explicitly selected
    /// language. Individual tests below predate the split between filler
    /// removal and non-filler normalization.
    fn filter_transcription_output(
        text: &str,
        language: &str,
        custom_filler_words: &Option<Vec<String>>,
    ) -> String {
        let language = OutputLanguageEvidence::UserSelected(language.to_string());
        let filtered = remove_filler_words(text, &language, custom_filler_words, true);
        normalize_transcription_output(&filtered)
    }

    #[test]
    fn test_apply_custom_words_exact_match() {
        let text = "hello world";
        let custom_words = vec!["Hello".to_string(), "World".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.5);
        assert_eq!(result, "Hello World");
    }

    #[test]
    fn test_apply_custom_words_fuzzy_match() {
        let text = "helo wrold";
        let custom_words = vec!["hello".to_string(), "world".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.5);
        assert_eq!(result, "hello world");
    }

    #[test]
    fn test_preserve_case_pattern() {
        assert_eq!(preserve_case_pattern("HELLO", "world"), "WORLD");
        assert_eq!(preserve_case_pattern("Hello", "world"), "World");
        assert_eq!(preserve_case_pattern("hello", "WORLD"), "WORLD");
    }

    #[test]
    fn test_extract_punctuation() {
        assert_eq!(extract_punctuation("hello"), ("", ""));
        assert_eq!(extract_punctuation("!hello?"), ("!", "?"));
        assert_eq!(extract_punctuation("...hello..."), ("...", "..."));
    }

    #[test]
    fn test_extract_punctuation_uses_unicode_boundaries() {
        assert_eq!(extract_punctuation("你好。"), ("", "。"));
        assert_eq!(extract_punctuation("「你好」"), ("「", "」"));
        assert_eq!(extract_punctuation("你好！"), ("", "！"));
    }

    #[test]
    fn test_empty_custom_words() {
        let text = "hello world";
        let custom_words = vec![];
        let result = apply_custom_words(text, &custom_words, 0.5);
        assert_eq!(result, "hello world");
    }

    #[test]
    fn test_filter_filler_words() {
        let text = "So uhm I was thinking uh about this";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "So I was thinking about this");
    }

    #[test]
    fn test_filter_filler_words_case_insensitive() {
        let text = "UHM this is UH a test";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "This is a test");
    }

    #[test]
    fn test_filter_filler_words_with_punctuation() {
        let text = "Well, uhm, I think, uh. that's right";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "Well, I think, that's right");
    }

    #[test]
    fn test_filter_cleans_whitespace() {
        let text = "Hello    world   test";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "Hello world test");
    }

    #[test]
    fn test_filter_trims() {
        let text = "  Hello world  ";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "Hello world");
    }

    #[test]
    fn test_filter_combined() {
        let text = "  Uhm, so I was, uh, thinking about this  ";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "So I was, thinking about this");
    }

    #[test]
    fn test_filter_leading_filler_keeps_sentence_capital() {
        let result = filter_transcription_output("Um, so I think we should ship it.", "en", &None);
        assert_eq!(result, "So I think we should ship it.");

        let result = filter_transcription_output("That works. Um, let me check.", "en", &None);
        assert_eq!(result, "That works. Let me check.");

        // Mid-sentence there is no capital to hand over.
        let result = filter_transcription_output("He said, Um, not today.", "en", &None);
        assert_eq!(result, "He said, not today.");
    }

    #[test]
    fn test_filter_preserves_valid_text() {
        let text = "This is a completely normal sentence.";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "This is a completely normal sentence.");
    }

    #[test]
    fn test_filter_stutter_collapse() {
        let text = "w wh wh wh wh wh wh wh wh wh why";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "w wh why");
    }

    #[test]
    fn test_filter_stutter_short_words() {
        let text = "I I I I think so so so so";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "I think so");
    }

    #[test]
    fn test_filter_stutter_longer_words() {
        let text = "Check data doc doc doc doc documentation.";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "Check data doc documentation.");
    }

    #[test]
    fn test_filter_stutter_mixed_case() {
        let text = "No NO no NO no";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "No");
    }

    #[test]
    fn test_filter_stutter_preserves_two_repetitions() {
        let text = "no no is fine";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "no no is fine");
    }

    #[test]
    fn test_filter_english_removes_um() {
        let text = "um I think um this is good";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "I think this is good");
    }

    #[test]
    fn test_filter_portuguese_preserves_um() {
        // "um" means "a/an" in Portuguese
        let text = "um gato bonito";
        let result = filter_transcription_output(text, "pt", &None);
        assert_eq!(result, "um gato bonito");
    }

    #[test]
    fn test_filter_spanish_preserves_ha() {
        // "ha" means "has" in Spanish
        let text = "ha sido un buen día";
        let result = filter_transcription_output(text, "es", &None);
        assert_eq!(result, "ha sido un buen día");
    }

    #[test]
    fn test_filter_language_code_with_region() {
        // "pt-BR" should normalize to "pt"
        let text = "um gato bonito";
        let result = filter_transcription_output(text, "pt-BR", &None);
        assert_eq!(result, "um gato bonito");
    }

    #[test]
    fn test_filter_custom_filler_words_override() {
        let custom = Some(vec!["okay".to_string(), "right".to_string()]);
        let text = "okay so I think right this works";
        let result = filter_transcription_output(text, "en", &custom);
        assert_eq!(result, "so I think this works");
    }

    #[test]
    fn test_filter_custom_filler_words_empty_disables() {
        let custom = Some(vec![]);
        let text = "So uhm I was thinking uh about this";
        let result = filter_transcription_output(text, "en", &custom);
        // No filler words removed since custom list is empty
        assert_eq!(result, "So uhm I was thinking uh about this");
    }

    #[test]
    fn test_filter_unknown_language_still_removes_universal_fillers() {
        let text = "uh I think uhm this works";
        let result = filter_transcription_output(text, "xx", &None);
        assert_eq!(result, "I think this works");
    }

    #[test]
    fn test_filter_unknown_language_does_not_remove_um() {
        let text = "um I think this works";
        let result = filter_transcription_output(text, "xx", &None);
        assert_eq!(result, "um I think this works");
    }

    #[test]
    fn test_filter_unknown_evidence_removes_universal_keeps_gated() {
        let filtered = remove_filler_words(
            "uhh bueno hmm creo que um ha llegado",
            &OutputLanguageEvidence::Unknown,
            &None,
            true,
        );
        assert_eq!(
            normalize_transcription_output(&filtered),
            "bueno creo que um ha llegado"
        );

        let cyrillic = remove_filler_words(
            "хм я думаю ммм это работает",
            &OutputLanguageEvidence::Unknown,
            &None,
            true,
        );
        assert_eq!(
            normalize_transcription_output(&cyrillic),
            "я думаю это работает"
        );
    }

    #[test]
    fn test_filter_german_gated_fillers_require_evidence() {
        let text = "äh ich glaube ähm das passt";

        let unknown = remove_filler_words(text, &OutputLanguageEvidence::Unknown, &None, true);
        assert_eq!(normalize_transcription_output(&unknown), text);

        let result = filter_transcription_output(text, "de", &None);
        assert_eq!(result, "ich glaube das passt");
    }

    #[test]
    fn test_filter_preserves_millimetre_unit() {
        // "mm" was removed from the filler lists because it eats units.
        let text = "the screw is 5 mm long";
        let result = filter_transcription_output(text, "en", &None);
        assert_eq!(result, "the screw is 5 mm long");
    }

    #[test]
    fn test_filter_detected_evidence_unlocks_gated_fillers() {
        let model = remove_filler_words(
            "um I think this works",
            &OutputLanguageEvidence::ModelDetected("en".to_string()),
            &None,
            true,
        );
        assert_eq!(normalize_transcription_output(&model), "I think this works");

        let text = remove_filler_words(
            "euh je pense que ça marche",
            &OutputLanguageEvidence::TextDetected("fr".to_string()),
            &None,
            true,
        );
        assert_eq!(
            normalize_transcription_output(&text),
            "je pense que ça marche"
        );
    }

    #[test]
    fn test_filter_master_toggle_disables_custom_and_builtin_removal() {
        let text = "um customword I think";
        let language = OutputLanguageEvidence::UserSelected("en".to_string());
        let custom = Some(vec!["customword".to_string()]);

        let result = remove_filler_words(text, &language, &custom, false);

        assert_eq!(result, text);
    }

    #[test]
    fn test_filter_custom_words_apply_without_language_evidence() {
        let custom = Some(vec!["customword".to_string()]);
        let text = "customword should be removed but um should remain";

        let filtered = remove_filler_words(text, &OutputLanguageEvidence::Unknown, &custom, true);
        let result = normalize_transcription_output(&filtered);

        assert_eq!(result, "should be removed but um should remain");
    }

    #[test]
    fn test_apply_custom_words_ngram_two_words() {
        let text = "il cui nome è Charge B, che permette";
        let custom_words = vec!["ChargeBee".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.5);
        assert!(result.contains("ChargeBee,"), "unexpected result: {result}");
        assert!(!result.contains("Charge B"));
    }

    #[test]
    fn test_apply_custom_words_ngram_three_words() {
        let text = "use Chat G P T for this";
        let custom_words = vec!["ChatGPT".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.5);
        assert!(result.contains("ChatGPT"));
    }

    #[test]
    fn test_apply_custom_words_prefers_longer_ngram() {
        let text = "Open AI GPT model";
        let custom_words = vec!["OpenAI".to_string(), "GPT".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.5);
        assert_eq!(result, "OpenAI GPT model");
    }

    #[test]
    fn test_apply_custom_words_ngram_preserves_case() {
        let text = "CHARGE B is great";
        let custom_words = vec!["ChargeBee".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.5);
        assert!(result.contains("CHARGEBEE"));
    }

    #[test]
    fn test_apply_custom_words_ngram_with_spaces_in_custom() {
        // Custom word with space should also match against split words
        let text = "using Mac Book Pro";
        let custom_words = vec!["MacBook Pro".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.5);
        assert_eq!(result, "using MacBook Pro");
    }

    #[test]
    fn test_apply_custom_words_trailing_number_not_doubled() {
        // Verify that trailing non-alpha chars (like numbers) aren't double-counted
        // between build_ngram stripping them and extract_punctuation capturing them
        let text = "use GPT4 for this";
        let custom_words = vec!["GPT-4".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.5);
        // Should NOT produce "GPT-44" (double-counting the trailing 4)
        assert!(
            !result.contains("GPT-44"),
            "got double-counted result: {}",
            result
        );
    }

    #[test]
    fn test_apply_custom_words_matches_ampersand_word() {
        let text = "send it to RD for review";
        let custom_words = vec!["R&D".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.18);
        assert_eq!(result, "send it to R&D for review");
    }

    #[test]
    fn test_apply_custom_words_matches_spoken_ampersand_word() {
        let text = "send it to R and D for review";
        let custom_words = vec!["R&D".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.18);
        assert_eq!(result, "send it to R&D for review");
    }

    #[test]
    fn test_apply_custom_words_preserves_ampersand_word() {
        let text = "send it to R&D for review";
        let custom_words = vec!["R&D".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.18);
        assert_eq!(result, "send it to R&D for review");
    }

    #[test]
    fn test_apply_custom_words_handles_unicode_punctuation() {
        let text = "「Handee。」";
        let custom_words = vec!["Handy".to_string()];
        let result = apply_custom_words(text, &custom_words, 0.5);
        assert_eq!(result, "「Handy。」");
    }

    #[test]
    fn test_apply_custom_words_skips_cjk_fuzzy_matching() {
        let text = "你好。";
        let custom_words = vec!["你号".to_string()];
        let result = apply_custom_words(text, &custom_words, 1.0);
        assert_eq!(result, text);
    }
}
