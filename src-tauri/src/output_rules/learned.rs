//! Preserve the spelling the user taught us when the same letters come
//! back as "posthog" or "post hog", even on a dictation too short for the
//! cleanup model. Never save the misheard words as automatic replacements.
//! A manually added vocabulary hint still leaves the model free to choose.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

const OPEN: &[char] = &['¿', '¡', '(', '[', '{', '"', '\'', '«', '“', '‘'];
const CLOSE: &[char] = &[
    '.', ',', ';', ':', '!', '?', '…', ')', ']', '}', '"', '\'', '»', '”', '’',
];

/// A capital after a lower-case letter gives a distinctive spelling and
/// a possible word break. A simple initial ("Handy") or initials ("US")
/// could just as well be an ordinary word.
fn spellings<'a>(terms: &'a [String], reserved: &HashSet<String>) -> HashMap<String, &'a str> {
    let mut names = HashMap::new();
    for term in terms {
        if !term.chars().all(char::is_alphanumeric) {
            continue;
        }
        for (index, c) in term.char_indices() {
            if !c.is_uppercase() || !term[..index].ends_with(char::is_lowercase) {
                continue;
            }
            names.insert(term.to_lowercase(), term.as_str());
            let (left, right) = term.split_at(index);
            // "I phone" and "signed up" are plain words. A short suffix
            // is only distinctive as an acronym ("Mac OS", not "Mac os").
            let acronym = right.len() == 2 && right.bytes().all(|c| c.is_ascii_uppercase());
            if left.chars().count() >= 3
                && (right.chars().count() >= 3 || acronym)
                && !reserved.contains(&left.to_lowercase())
                && !reserved.contains(&right.to_lowercase())
            {
                names.insert(format!("{left} {right}").to_lowercase(), term.as_str());
            }
        }
    }
    names
}

/// Match whole tokens only, leaving addresses, paths, line breaks and the
/// punctuation around a name alone. Explicit dictionary corrections run next.
pub fn restore<'a>(text: &'a str, rules: &super::Rules) -> Cow<'a, str> {
    if rules.learned_words.is_empty() {
        return Cow::Borrowed(text);
    }
    // Joining two words must not take away the user's explicit correction
    // or a trigger, even if the phrase begins or ends inside the name.
    let reserved = rules
        .corrections
        .iter()
        .map(|c| c.wrong.as_str())
        .chain(rules.shortcuts.iter().map(|s| s.trigger.as_str()))
        .flat_map(str::split_whitespace)
        .map(str::to_lowercase)
        .collect();
    let names = spellings(rules.learned_words, &reserved);
    if names.is_empty() {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut words = text.split_inclusive(char::is_whitespace).peekable();
    while let Some(token) = words.next() {
        let rest = token.trim_start_matches(OPEN);
        let first = rest.trim_end();
        let core = first.trim_end_matches(CLOSE);
        let prefix = &token[..token.len() - rest.len()];

        if let Some(name) = names.get(&core.to_lowercase()) {
            out.push_str(prefix);
            out.push_str(name);
            out.push_str(&rest[core.len()..]);
            continue;
        }
        if rest.ends_with(' ') && first == core {
            if let Some(next) = words.peek() {
                let second = next.trim_end().trim_end_matches(CLOSE);
                let joined = format!("{first} {second}").to_lowercase();
                if let Some(name) = names
                    .get(&joined)
                    .filter(|name| second.chars().count() >= 3 || name.ends_with(second))
                {
                    out.push_str(prefix);
                    out.push_str(name);
                    out.push_str(&next[second.len()..]);
                    words.next();
                    continue;
                }
            }
        }
        out.push_str(token);
    }
    if out == text {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(out)
    }
}

pub(super) fn before_cleanup(text: String, rules: &super::Rules) -> String {
    use crate::cleanup::guard::skip_reason;
    if rules.learned_words.is_empty() || skip_reason(&text).is_some() {
        return text;
    }
    if let Cow::Owned(restored) = restore(&text, rules) {
        // Voice commands may have made several lines, cleaned separately.
        let crosses_limit = text.lines().zip(restored.lines()).any(|(before, after)| {
            before != after && skip_reason(before).is_none() && skip_reason(after).is_some()
        });
        if !crosses_limit {
            return restored;
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_distinctive_learned_spelling_matches() {
        let names = ["PostHog", "iPhone", "macOS", "SignedUp", "US", "Handy"].map(String::from);
        let settings = crate::settings::AppSettings {
            learned_words: names.to_vec(),
            custom_words: names.to_vec(),
            ..Default::default()
        };
        let rules = crate::output_rules::Rules::new(&settings, None, None);
        assert_eq!(
            restore("¿«POST HOG»?\nMi Iphone y MACOS.  (posthog)", &rules),
            "¿«PostHog»?\nMi iPhone y macOS.  (PostHog)"
        );
        assert_eq!(restore("Check Mac OS.", &rules), "Check macOS.");
        for text in [
            "El Mac os va a gustar.",
            "I signed up. It is handy for us when I phone home.",
            "post. Hog, post\nhog, post, hog, post hóg, pos thog",
            "posthogger @posthog posthog.com /posthog a@posthog.com",
            "post hoc. Post Hugo. Posdok.",
        ] {
            assert_eq!(restore(text, &rules), text);
        }
    }
}
