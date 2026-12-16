//! Names of products and companies of the trade (hosting, development, AI,
//! marketing, payments) that the speech model hears and spells some other
//! way: "Bercel" for "Vercel", "super base" for "Supabase".
//!
//! The list is an inventory, not a guess: every form in `known_names.tsv` was
//! written by Parakeet when the name was said to it, by seven voices in
//! Spanish and English sentences (`scripts/hear-names.py`), and then picked
//! by hand. Only those exact forms are changed. Nothing here is told to the
//! speech model or to the cleanup model, and nothing is matched by likeness,
//! so the list can grow without slowing a dictation down, sending it to the
//! cleanup model or reaching a word it does not hold.
//!
//! What keeps an ordinary word safe:
//!
//! - a form that is an ordinary word of Spanish or English is not in the
//!   list, or only with the capital that makes it a name there ("Cloud
//!   Code"): a form written with capitals in the list must have them in the
//!   text too;
//! - a form that has to do with the user's own vocabulary, corrections
//!   or text shortcuts stays, since those always come first (and a name they
//!   have there is written the way they spell it);
//! - so does part of an address, a path or a handle;
//! - a dictation known to be in another language is left alone.

use icu_normalizer::ComposingNormalizerBorrowed;
use once_cell::sync::Lazy;
use std::borrow::Cow;
use std::collections::HashMap;

/// One line per name: the name, a tab, and its forms between commas.
static LIST: &str = include_str!("known_names.tsv");

/// The most words a form has.
const LONGEST: usize = 4;

const OPEN: &[char] = &['¿', '¡', '(', '[', '{', '"', '\'', '«', '“', '‘'];
const CLOSE: &[char] = &[
    '.', ',', ';', ':', '!', '?', '…', ')', ']', '}', '"', '\'', '»', '”', '’',
];

struct Form {
    name: &'static str,
    /// As it must be written, when its capitals are what tells it apart.
    written: Option<&'static str>,
}

static FORMS: Lazy<HashMap<String, Form>> = Lazy::new(|| {
    entries()
        .flat_map(|(name, forms)| forms.map(move |form| (name, form)))
        .map(|(name, form)| {
            let written = form.chars().any(char::is_uppercase).then_some(form);
            (form.to_lowercase(), Form { name, written })
        })
        .collect()
});

/// The names and their forms, in the order of the list.
fn entries() -> impl Iterator<Item = (&'static str, impl Iterator<Item = &'static str>)> {
    LIST.lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
        .filter_map(|line| line.split_once('\t'))
        .map(|(name, forms)| {
            let forms = forms
                .split(',')
                .map(str::trim)
                .filter(|form| !form.is_empty());
            (name.trim(), forms)
        })
}

/// `word` without the marks around it: where it starts, and itself.
fn core(word: &str) -> (usize, &str) {
    let rest = word.trim_start_matches(OPEN);
    (word.len() - rest.len(), rest.trim_end_matches(CLOSE))
}

/// What the user wrote themselves.
struct Own {
    /// Each term in lower case, a space at both ends.
    phrases: Vec<String>,
    /// Each term's letters and digits, for the spelling they gave a name.
    spellings: HashMap<String, String>,
}

fn letters(term: &str) -> String {
    term.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

impl Own {
    fn new(terms: &[&str]) -> Self {
        Self {
            phrases: terms
                .iter()
                .map(|term| format!(" {} ", core(term.trim()).1.to_lowercase()))
                .collect(),
            spellings: terms
                .iter()
                .map(|term| (letters(term), term.trim().to_string()))
                .collect(),
        }
    }

    /// Whether the form `heard` (in lower case) is a term of theirs, part of
    /// one or around one.
    fn claims(&self, heard: &str) -> bool {
        let heard = format!(" {heard} ");
        self.phrases.iter().any(|phrase| {
            !phrase.trim().is_empty() && (phrase.contains(&heard) || heard.contains(phrase))
        })
    }

    /// `name` as they spell it ("Posthog"), when they do.
    fn spelling<'a>(&'a self, name: &'a str) -> &'a str {
        self.spellings
            .get(&letters(name))
            .map_or(name, String::as_str)
    }
}

/// Writes the names of the list where `text` holds one of their forms.
/// `own` is what the user wrote themselves (terms, corrections, shortcuts);
/// `language` is the dictation's code, when known.
pub fn restore_known_names<'a>(
    text: &'a str,
    own: &[&str],
    language: Option<&str>,
) -> Cow<'a, str> {
    let known = language
        .and_then(|code| code.split(['-', '_']).next())
        .is_none_or(|code| matches!(code, "es" | "en"));
    if !known {
        return Cow::Borrowed(text);
    }
    let own = Own::new(own);
    // Each word with where it starts.
    let words: Vec<(usize, &str)> = text
        .split_whitespace()
        .map(|word| (word.as_ptr() as usize - text.as_ptr() as usize, word))
        .collect();
    let mut out = String::new();
    let mut copied = 0;
    let mut i = 0;
    while i < words.len() {
        let found = (1..=LONGEST.min(words.len() - i))
            .rev()
            .find_map(|n| form_at(text, &words[i..i + n], &own).map(|found| (n, found)));
        let Some((n, (from, to, name))) = found else {
            i += 1;
            continue;
        };
        out.push_str(&text[copied..from]);
        out.push_str(name);
        copied = to;
        i += n;
    }
    if copied == 0 {
        return Cow::Borrowed(text);
    }
    out.push_str(&text[copied..]);
    Cow::Owned(out)
}

/// The name that `words` are a form of, and the stretch of `text` it takes.
fn form_at<'a>(
    text: &str,
    words: &[(usize, &str)],
    own: &'a Own,
) -> Option<(usize, usize, &'a str)> {
    let last = words.len() - 1;
    let (opened, _) = core(words[0].1);
    let (_, ending) = core(words[last].1);
    // Marks are around a name. One inside is part of what is compared, so it
    // must be in the form too ("next. js").
    let mut heard = String::new();
    for (n, (_, word)) in words.iter().enumerate() {
        let start = if n == 0 { opened } else { 0 };
        let end = if n == last {
            ending.as_ptr() as usize - word.as_ptr() as usize + ending.len()
        } else {
            word.len()
        };
        if n > 0 {
            heard.push(' ');
        }
        heard.push_str(word.get(start..end)?);
    }
    let heard = ComposingNormalizerBorrowed::new_nfc().normalize(&heard);
    let lower = heard.to_lowercase();
    let form = FORMS.get(&lower)?;
    if heard == form.name
        || form.written.is_some_and(|written| written != heard)
        || own.claims(&lower)
    {
        return None;
    }
    let from = words[0].0 + opened;
    let to =
        words[last].0 + (ending.as_ptr() as usize - words[last].1.as_ptr() as usize) + ending.len();
    debug_assert!(text.is_char_boundary(from) && text.is_char_boundary(to));
    Some((from, to, own.spelling(form.name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(text: &str) -> String {
        restore_known_names(text, &[], None).into_owned()
    }

    #[test]
    fn the_list_is_sound() {
        let mut seen: HashMap<String, &str> = HashMap::new();
        for (name, forms) in entries() {
            let mut any = false;
            for form in forms {
                any = true;
                assert_ne!(form, name, "a name is no form of itself");
                assert!(form.split(' ').count() <= LONGEST, "{form} is too long");
                assert_eq!(core(form), (0, form), "{form} has marks around it");
                let before = seen.insert(form.to_lowercase(), name);
                assert_eq!(before, None, "{form} is also listed for {name}");
            }
            assert!(any, "{name} has no forms");
        }
        assert!(seen.len() > 400);
    }

    #[test]
    fn names_heard_otherwise_are_written_right() {
        for (heard, written) in [
            (
                "Lo he subido a Bercel esta mañana.",
                "Lo he subido a Vercel esta mañana.",
            ),
            (
                "Usamos Superbase, Cloud Flare y Hiroku.",
                "Usamos Supabase, Cloudflare y Heroku.",
            ),
            ("¿Lo tienes en (git hub)?", "¿Lo tienes en (GitHub)?"),
            ("Se lo pedí a Cloud Code.", "Se lo pedí a Claude Code."),
            (
                "Está hecho con Next. JS y Svelkit",
                "Está hecho con Next.js y SvelteKit",
            ),
            (
                "The page uses tailwin and graph QL.",
                "The page uses Tailwind and GraphQL.",
            ),
            (
                "Págame por Bisum.\nO por Pay Pal.",
                "Págame por Bizum.\nO por PayPal.",
            ),
        ] {
            assert_eq!(write(heard), written);
        }
    }

    #[test]
    fn other_text_stays_as_it_was() {
        for text in [
            "Ya está en Vercel, Supabase y GitHub.",
            "Tengo la cabeza en la cloud, code no he tocado.",
            "The cloud code is messy and it was a big query.",
            "A fast API needs a fresh desk and a hot jar of coffee.",
            "Me voy a la super, base de todo.",
            "Escribe a hola@vercel.com o mira github.com/supabase y @netlify.",
            "La gira por Versalles fue un globo.",
            "",
        ] {
            assert!(
                matches!(restore_known_names(text, &[], None), Cow::Borrowed(same) if same == text)
            );
        }
    }

    #[test]
    fn the_users_own_words_come_first() {
        let own = ["Posthog", "super base"];
        assert_eq!(
            restore_known_names("Mira post hog en super base y bercel", &own, Some("es")),
            "Mira Posthog en super base y Vercel"
        );
    }

    #[test]
    fn only_in_spanish_and_english() {
        let text = "Das ist auf bercel";
        assert_eq!(restore_known_names(text, &[], Some("de")), text);
        assert_eq!(
            restore_known_names(text, &[], Some("en-US")),
            "Das ist auf Vercel"
        );
    }
}
