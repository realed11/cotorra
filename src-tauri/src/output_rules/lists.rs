//! A list spoken as sentences, one per item: "Necesito tres cosas.
//! Primero, el informe. Segundo, la lista de errores. Y tercero, una
//! estimación." → a numbered list.
//!
//! Three consecutive markers are enough even when the speaker counts
//! ("One, ... Two, ... Three, ...") or gives all the ordinals in one
//! sentence. Shorter or less clearly delimited lists stay with the model.
//!
//! The rule: two or more sentences in a row on one line that open with the
//! ordinals in order ("Primero/Primera", "Segundo/a", … or "First",
//! "Second", …; an "y"/"and" before one, and "Por último"/"Finally"/"Lastly"
//! for the last, count), each followed by a comma, become items "1." to
//! "n." of a list, one per line, the ordinal and its comma gone, and without
//! a final stop (see `punctuation::list_items_without_period`). The
//! sentence before them ends in a colon, and what follows them starts on a
//! line of its own.

use crate::cleanup::guard::fold_char;

const ORDINALS: &[&[&str]] = &[
    &["primero", "primera", "first"],
    &["segundo", "segunda", "second"],
    &["tercero", "tercera", "third"],
    &["cuarto", "cuarta", "fourth"],
    &["quinto", "quinta", "fifth"],
    &["sexto", "sexta", "sixth"],
];

const CARDINALS: &[&[&str]] = &[
    &["uno", "one"],
    &["dos", "two"],
    &["tres", "three"],
    &["cuatro", "four"],
    &["cinco", "five"],
    &["seis", "six"],
];

/// Openers of a last item, whatever its number.
const LAST: &[&str] = &["por ultimo", "finally", "lastly"];

/// The sentences of `line`, as byte ranges, cut after `.`, `?` or `!` and a
/// space before a capital.
fn sentences(line: &str) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut start = 0;
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    for (k, &(index, c)) in chars.iter().enumerate() {
        if !".?!".contains(c) {
            continue;
        }
        let next = chars.get(k + 1).map(|&(_, c)| c);
        let after = chars.get(k + 2).map(|&(_, c)| c);
        if next == Some(' ') && after.is_some_and(|c| c.is_uppercase() || "¿¡".contains(c)) {
            found.push((start, index + 1));
            start = index + 2;
        }
    }
    if start < line.len() {
        found.push((start, line.len()));
    }
    found
}

/// The item a sentence holds when it opens with ordinal `number` (from 1),
/// or with a last-item opener from the third item: the text after the
/// ordinal and its comma, and whether it was a last-item opener.
fn item(sentence: &str, number: usize, counting: bool) -> Option<(&str, bool)> {
    let folded: String = sentence.chars().flat_map(fold_char).collect();
    let rest = ["y ", "and "]
        .iter()
        .find_map(|and| folded.strip_prefix(and))
        .unwrap_or(&folded);
    let markers = if counting { CARDINALS } else { ORDINALS };
    let ordinals = markers.get(number - 1).copied().unwrap_or(&[]);
    let opens = |ordinal: &&str| {
        rest.strip_prefix(*ordinal)
            .is_some_and(|after| after.starts_with(','))
    };
    let last = number >= 3 && LAST.iter().any(opens);
    if !last && !ordinals.iter().any(opens) {
        return None;
    }
    // The ordinals hold no comma, so the first one is theirs.
    let at = sentence.find(',')? + 1;
    let text = sentence[at..].trim_start();
    (!text.is_empty()).then_some((text, last))
}

/// Turn the unambiguous boundaries of a single sentence into the
/// sentence breaks the ordinary list formatter already understands.
fn inline_items(line: &str) -> Option<String> {
    if line.matches(',').take(5).count() < 5
        || [". ", "? ", "! "].iter().any(|stop| line.contains(stop))
    {
        return None;
    }
    let mut out = String::new();
    let mut next = 0;
    let mut needs_text = false;
    for part in line.split(", ") {
        let folded = part.to_lowercase();
        let marker = folded
            .strip_prefix("y ")
            .or_else(|| folded.strip_prefix("and "))
            .unwrap_or(&folded);
        if let Some(index) = ORDINALS.iter().position(|row| row.contains(&marker)) {
            if index != next || needs_text {
                return None;
            }
            if !out.is_empty() {
                if next > 0 {
                    if let Some(base) = out.strip_suffix(" y").or_else(|| out.strip_suffix(" and"))
                    {
                        out.truncate(base.len());
                    }
                }
                out.push_str(". ");
            }
            out.push_str(&capitalised(part));
            next += 1;
            needs_text = true;
        } else {
            if !out.is_empty() {
                out.push_str(", ");
            }
            out.push_str(part);
            needs_text = part.is_empty();
        }
    }
    (next >= 3 && !needs_text).then_some(out)
}

fn capitalised(text: &str) -> String {
    super::join::Casing::default().capitalise_start(text)
}

fn list_line(line: &str) -> String {
    let expanded = inline_items(line);
    let line = expanded.as_deref().unwrap_or(line);
    let spans = sentences(line);
    let texts: Vec<&str> = spans.iter().map(|&(a, b)| &line[a..b]).collect();
    let mut out = String::new();
    let mut k = 0;
    let mut previous_end = 0;
    while k < texts.len() {
        // The longest run of items from here.
        let mut items = Vec::new();
        let counting = item(texts[k], 1, true).is_some();
        while k + items.len() < texts.len() {
            let number = items.len() + 1;
            match item(texts[k + items.len()], number, counting) {
                Some((text, last)) => {
                    items.push(text);
                    if last {
                        break;
                    }
                }
                None => break,
            }
        }
        if items.len() < if counting { 3 } else { 2 } {
            let (start, end) = spans[k];
            out.push_str(&line[previous_end..start]);
            out.push_str(&line[start..end]);
            previous_end = end;
            k += 1;
            continue;
        }
        // The sentence before introduces the list.
        if out.ends_with('.') {
            out.pop();
            out.push(':');
        }
        if !out.is_empty() {
            out.push('\n');
        }
        let numbered: Vec<String> = items
            .iter()
            .enumerate()
            .map(|(n, text)| format!("{}. {}", n + 1, capitalised(text)))
            .collect();
        out.push_str(&numbered.join("\n"));
        k += items.len();
        previous_end = spans[k - 1].1;
        if k < texts.len() {
            out.push('\n');
            previous_end = spans[k].0;
        }
    }
    out.push_str(&line[previous_end..]);
    out
}

/// `text` with every list spoken a sentence per item made a numbered list.
pub fn sentences_to_lists(text: &str) -> String {
    text.split('\n')
        .map(list_line)
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_spoken_a_sentence_per_item_is_numbered() {
        assert_eq!(
            sentences_to_lists("For that meeting I need three things. First, the traffic report for last month. Second, the list of bugs that are still open. And third, an estimate of what is left. If anyone cannot make it, tell me."),
            "For that meeting I need three things:\n1. The traffic report for last month.\n2. The list of bugs that are still open.\n3. An estimate of what is left.\nIf anyone cannot make it, tell me."
        );
        assert_eq!(
            sentences_to_lists(
                "Primero, el informe. Segundo, la lista. Y por último, la estimación."
            ),
            "1. El informe.\n2. La lista.\n3. La estimación."
        );
    }

    #[test]
    fn three_consecutive_items_can_be_counted_or_spoken_inline() {
        assert_eq!(
            sentences_to_lists(
                "Hay tres cosas, primero, el pan, segundo, la leche y, tercero, el café."
            ),
            "Hay tres cosas:\n1. El pan.\n2. La leche.\n3. El café."
        );
        assert_eq!(
            sentences_to_lists("Three steps. One, migrate. Two, test. And three, deploy."),
            "Three steps:\n1. Migrate.\n2. Test.\n3. Deploy."
        );
        assert_eq!(
            sentences_to_lists("Primero, iPhone, segundo, macOS y, tercero, iPad."),
            "1. iPhone.\n2. macOS.\n3. iPad."
        );
    }

    #[test]
    fn ordinals_out_of_order_or_alone_are_prose() {
        for text in [
            "One, two. Two, three.",
            "Hay tres cosas, primero, el pan, tercero, el café, segundo, la leche.",
            "First, we went home. Then we slept.",
            "Primero, el informe. Tercero, la lista.",
            "Segundo, la lista. Tercero, la estimación.",
            "Fue el primero en llegar. Segundo, nadie más.",
            "Hay que comprar:\n1. Pan\n2. Leche",
        ] {
            assert_eq!(sentences_to_lists(text), text, "{text}");
        }
    }
}
