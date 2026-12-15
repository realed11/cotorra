//! Spellings available to the local cleanup, including in a greeting
//! too short to ask the model about. A name is evidence for its spelling,
//! never a reason to turn an ordinary word into a name.

use super::guard::fold_char;
use crate::settings::AppSettings;
use icu_normalizer::ComposingNormalizerBorrowed;
use std::borrow::Cow;
use std::collections::HashMap;

/// A name with just its initial capitalised. Keep comparisons narrow:
/// accents, initial silent H, and Chr/Kr with the entire rest unchanged.
/// A one-letter distance alone would turn Bruno into Bruna.
fn key(name: &str) -> Option<String> {
    let name = ComposingNormalizerBorrowed::new_nfc().normalize(name);
    let mut chars = name.chars();
    if !chars.next()?.is_uppercase() || !chars.all(char::is_lowercase) {
        return None;
    }
    let mut key: String = name.chars().flat_map(fold_char).collect();
    if key.len() < 4 || !key.is_ascii() {
        return None;
    }
    if key.starts_with("chr") {
        key.replace_range(..2, "k");
    } else if key.starts_with('h') && key.len() >= 6 && b"aeiou".contains(&key.as_bytes()[1]) {
        key.remove(0);
    }
    Some(key)
}

/// Only one spelling per key. A dictionary entry takes precedence over
/// everything on screen. Two people on screen may really have both names.
fn spellings(terms: &[String]) -> HashMap<String, Option<&str>> {
    let mut found = HashMap::new();
    for term in terms {
        if let Some(key) = key(term) {
            let spelling = found.entry(key).or_insert(Some(term.as_str()));
            if *spelling != Some(term.as_str()) {
                *spelling = None;
            }
        }
    }
    found
}

/// Don't undo the dictionary's precedence by giving the model two
/// incompatible spellings, including at the beginning of a sentence.
pub(super) fn already_offered(name: &str, terms: &[String]) -> bool {
    let spelling = key(name);
    terms.iter().any(|term| {
        term.eq_ignore_ascii_case(name) || (spelling.is_some() && key(term) == spelling)
    })
}

/// Avoid offering a conflicting screen name after the high-confidence
/// pass. In particular, "customer" doesn't need "Customer", and "Bruno"
/// is not a request for "Bruna". An insertion can change the person too
/// ("Gabriel" and "Gabriela"). Still allow split and lower-case names.
pub(super) fn useful_hint(said: &[&str], name: &str) -> bool {
    if said.contains(&name) {
        return false;
    }
    let Some(spelling) = key(name) else {
        return true;
    };
    let first = said.iter().find(|word| !word.is_empty());
    !said.iter().any(|word| {
        if word.eq_ignore_ascii_case(name) {
            return true;
        }
        word.starts_with(char::is_uppercase)
            && key(word).is_some_and(|heard| {
                if heard == spelling {
                    // The initial capital alone cannot trigger an automatic
                    // change. The local model can still weigh this spelling.
                    return Some(word) != first;
                }
                heard.len().abs_diff(spelling.len()) <= 1
                    && strsim::levenshtein(&heard, &spelling) == 1
            })
    })
}

pub(super) fn restore<'a>(
    text: &'a str,
    settings: &AppSettings,
    screen: &[String],
    language: Option<&str>,
) -> Cow<'a, str> {
    if settings.custom_words.is_empty() && screen.is_empty() {
        return Cow::Borrowed(text);
    }
    let mut names = spellings(&settings.custom_words);
    for (key, name) in spellings(screen) {
        names.entry(key).or_insert(name);
    }
    if names.is_empty() {
        return Cow::Borrowed(text);
    }
    let reserved = settings
        .dictionary_corrections
        .iter()
        .map(|c| c.wrong.as_str())
        .chain(settings.text_shortcuts.iter().map(|s| s.trigger.as_str()))
        .flat_map(str::split_whitespace)
        .map(str::to_lowercase)
        .collect::<std::collections::HashSet<_>>();
    let mut out = String::new();
    let mut copied = 0;
    let mut start = 0;
    let mut opening = true;
    for token in text.split_inclusive(char::is_whitespace) {
        let word = token.trim_end();
        let can_be_name = !opening && !word.starts_with(['¿', '¡']);
        start += token.len();
        if !word.is_empty() {
            opening = word
                .trim_end_matches(['"', '\'', '»', '”', ')'])
                .ends_with(['.', '?', '!', '…', ':']);
        }
        opening |= token.ends_with(['\n', '\r']);
        if !can_be_name {
            continue;
        }
        // The entire token must be a name, never part of a URL, a handle,
        // a filename or an email address.
        let rest = word.trim_start_matches(['"', '\'', '«', '“', '(']);
        let name =
            rest.trim_end_matches(['.', ',', ':', ';', '!', '?', '…', '"', '\'', '»', '”', ')']);
        let Some(spelling) = key(name).and_then(|k| names.get(&k).copied().flatten()) else {
            continue;
        };
        if name == spelling || reserved.contains(&name.to_lowercase()) {
            continue;
        }
        let at = start - token.len() + word.len() - rest.len();
        // In English, a capitalised "Christian" may be an adjective or a
        // noun. Only use the Chr/Kr variant with evidence of a person.
        if name.starts_with("Chr") && spelling.starts_with("Kr") {
            let previous = text[..at]
                .rsplit(|c: char| !c.is_alphabetic())
                .find(|s| !s.is_empty())
                .unwrap_or_default()
                .to_lowercase();
            let addressed = matches!(
                previous.as_str(),
                "hola"
                    | "gracias"
                    | "con"
                    | "para"
                    | "llama"
                    | "hi"
                    | "hello"
                    | "dear"
                    | "thanks"
                    | "call"
                    | "invite"
                    | "ask"
                    | "email"
            );
            let spanish_to = previous == "a"
                && language.is_some_and(|code| code.split('-').next() == Some("es"));
            if !addressed && !spanish_to {
                continue;
            }
        }
        out.push_str(&text[copied..at]);
        out.push_str(spelling);
        copied = at + name.len();
    }
    if copied == 0 {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[copied..]);
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::get_default_settings;

    fn terms(names: &[&str]) -> Vec<String> {
        names.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_name_inside_a_sentence_can_take_its_spelling_from_context() {
        let settings = get_default_settings();
        let names = terms(&[
            "Helena", "Saez", "Kristian", "Pérez", "Iñaki", "José", "Héctor",
        ]);
        for (said, written) in [
            ("Hola, Christian.", "Hola, Kristian."),
            ("Lo sabe Elena Sáez.", "Lo sabe Helena Saez."),
            ("Te llama Inaki Perez.", "Te llama Iñaki Pérez."),
            ("Hola, «Jose».\nY  Hector.", "Hola, «José».\nY  Héctor."),
            ("De parte de Sa\u{301}ez.", "De parte de Saez."),
        ] {
            assert_eq!(restore(said, &settings, &names, Some("es")), written);
        }
    }

    #[test]
    fn a_capitalised_adjective_is_not_necessarily_a_person() {
        let settings = get_default_settings();
        let names = terms(&["Kristian"]);
        for language in [Some("en"), None] {
            for said in [
                "A Christian church stands near the station.",
                "She is a Christian.",
                "Our Christian community.",
            ] {
                assert_eq!(restore(said, &settings, &names, language), said);
            }
            assert_eq!(
                restore("Hi, Christian.", &settings, &names, language),
                "Hi, Kristian."
            );
        }
        assert_eq!(
            restore("Veo a Christian.", &settings, &names, Some("es-ES")),
            "Veo a Kristian."
        );
    }

    #[test]
    fn a_context_spelling_must_be_unambiguous_and_a_name() {
        let settings = get_default_settings();
        let names = terms(&[
            "Tomás", "Bruna", "Pérez", "Elena", "Helena", "Customer", "José",
        ]);
        for text in [
            "Tomas café. ¿Tomas té? Y tú tomas café.",
            "A quien vi fue a Bruno, no a Elena.",
            "Please email the customer about this.",
            "Escribe a Jose@example.com o a @Jose, lee Jose.txt desde /Jose.",
            "Primera línea\nJose me contó que vino. Jose sigue aquí.",
            "Se llama JOSE y su apellido es Perez-Gil.",
        ] {
            assert_eq!(restore(text, &settings, &names, Some("es")), text);
        }
        assert_eq!(
            restore("Me dijo Jose.", &settings, &[], None),
            "Me dijo Jose."
        );
    }

    #[test]
    fn explicit_choices_come_first() {
        let mut settings = get_default_settings();
        settings.custom_words = terms(&["Christian", "Raúl"]);
        settings.dictionary_corrections.push(
            crate::output_rules::corrections::DictionaryCorrection {
                wrong: "Jose".into(),
                right: "Pepe".into(),
            },
        );
        settings
            .text_shortcuts
            .push(crate::text_shortcuts::TextShortcut {
                trigger: "Mi oficina Perez".into(),
                replacement: "Madrid".into(),
            });
        let names = terms(&["Kristian", "Raul", "Pérez", "José"]);
        assert_eq!(
            restore("Para Christian y Raul.", &settings, &names, Some("es")),
            "Para Christian y Raúl."
        );
        assert_eq!(
            restore(
                "Con Jose en Mi oficina Perez.",
                &settings,
                &names,
                Some("es")
            ),
            "Con Jose en Mi oficina Perez."
        );
    }
}
