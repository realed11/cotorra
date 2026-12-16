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
//! - one that means something in English only ("pay pal", "versus code") is
//!   marked `es:` and counts in a dictation known to be in Spanish;
//! - the words of the user's own terms, corrections and text shortcuts are
//!   left alone wherever they are said, since those always come first (and a
//!   name they have there is written the way they spell it);
//! - so is part of an address, a path or a handle;
//! - and a dictation known to be in another language.

use icu_normalizer::ComposingNormalizerBorrowed;
use once_cell::sync::Lazy;
use std::borrow::Cow;
use std::collections::HashMap;

/// One line per name: the name, a tab, and its forms between commas.
static LIST: &str = include_str!("known_names.tsv");

/// Before a form that counts in Spanish only.
const SPANISH_ONLY: &str = "es:";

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
    spanish_only: bool,
}

/// The forms by how they read in lower case: one may be listed twice, with
/// capitals for any dictation and without them for a Spanish one.
static FORMS: Lazy<HashMap<String, Vec<Form>>> = Lazy::new(|| {
    let mut by_text: HashMap<String, Vec<Form>> = HashMap::new();
    for (name, forms) in entries() {
        for form in forms {
            let (form, spanish_only) = match form.strip_prefix(SPANISH_ONLY) {
                Some(form) => (form, true),
                None => (form, false),
            };
            by_text.entry(form.to_lowercase()).or_default().push(Form {
                name,
                written: form.chars().any(char::is_uppercase).then_some(form),
                spanish_only,
            });
        }
    }
    by_text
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

fn composed(text: &str) -> Cow<'_, str> {
    ComposingNormalizerBorrowed::new_nfc().normalize(text)
}

fn letters(term: &str) -> String {
    composed(term)
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The words of `text` by their letters alone, so that the marks around or
/// inside one do not hide it: "hub-link" is "hub" and "link".
fn parts(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric() && !is_combining(c))
        .map(letters)
        .filter(|part| !part.is_empty())
        .collect()
}

fn is_combining(c: char) -> bool {
    ('\u{300}'..='\u{36f}').contains(&c)
}

/// Which of `words` belong to a term of `own` said in full.
fn taken_by_user(words: &[(usize, &str)], own: &[&str]) -> Vec<bool> {
    let mut taken = vec![false; words.len()];
    if own.is_empty() {
        return taken;
    }
    // Each part with the word it is in.
    let said: Vec<(usize, String)> = words
        .iter()
        .enumerate()
        .flat_map(|(n, (_, word))| parts(word).into_iter().map(move |part| (n, part)))
        .collect();
    for term in own.iter().map(|term| parts(term)) {
        if term.is_empty() {
            continue;
        }
        for run in said.windows(term.len()) {
            if run.iter().map(|(_, part)| part).eq(&term) {
                for (n, _) in run {
                    taken[*n] = true;
                }
            }
        }
    }
    taken
}

/// Writes the names of the list where `text` holds one of their forms.
/// `own` is what the user wrote themselves (terms, corrections, shortcuts),
/// of which the last to spell a name decides how it is written; `language`
/// is the dictation's code, when known.
pub fn restore_known_names<'a>(
    text: &'a str,
    own: &[&str],
    language: Option<&str>,
) -> Cow<'a, str> {
    // The inventory asks what the model wrote, not what becomes of it.
    if cfg!(debug_assertions) && std::env::var_os("COTORRA_KNOWN_NAMES").is_some_and(|v| v == "0") {
        return Cow::Borrowed(text);
    }
    let language = language.and_then(|code| code.split(['-', '_']).next());
    if !language.is_none_or(|code| matches!(code, "es" | "en")) {
        return Cow::Borrowed(text);
    }
    let spanish = language == Some("es");
    // Each word with where it starts.
    let words: Vec<(usize, &str)> = text
        .split_whitespace()
        .map(|word| (word.as_ptr() as usize - text.as_ptr() as usize, word))
        .collect();
    let taken = taken_by_user(&words, own);
    let spellings: HashMap<String, &str> = own
        .iter()
        .map(|term| (letters(term), term.trim()))
        .collect();
    let mut out = String::new();
    let mut copied = 0;
    let mut i = 0;
    while i < words.len() {
        // The longest first, so that a name inside another is not touched,
        // also when the user's words keep that other as it is.
        let found = (1..=LONGEST.min(words.len() - i))
            .rev()
            .find_map(|n| form_at(&words[i..i + n], spanish).map(|found| (n, found)));
        let Some((n, (from, to, name))) = found else {
            i += 1;
            continue;
        };
        if taken[i..i + n].contains(&true) {
            i += n;
            continue;
        }
        let name = spellings.get(&letters(name)).copied().unwrap_or(name);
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

/// The name that `words` are a form of, and the stretch of the text it takes.
fn form_at(words: &[(usize, &str)], spanish: bool) -> Option<(usize, usize, &'static str)> {
    let last = words.len() - 1;
    // Marks are around a name, never inside it.
    let mut heard = String::new();
    let (mut from, mut to) = (0, 0);
    for (n, (start, word)) in words.iter().enumerate() {
        let (opened, inner) = core(word);
        if inner.is_empty()
            || (n > 0 && opened > 0)
            || (n < last && opened + inner.len() < word.len())
        {
            return None;
        }
        if n == 0 {
            from = start + opened;
        } else {
            heard.push(' ');
        }
        heard.push_str(inner);
        to = start + opened + inner.len();
    }
    let heard = composed(&heard);
    let form = FORMS.get(&heard.to_lowercase())?.iter().find(|form| {
        (spanish || !form.spanish_only) && form.written.is_none_or(|written| written == heard)
    })?;
    Some((from, to, form.name))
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
            for listed in forms {
                let form = listed.strip_prefix(SPANISH_ONLY).unwrap_or(listed);
                any = true;
                assert_ne!(form, name, "a name is no form of itself");
                assert!(form.split(' ').count() <= LONGEST, "{form} is too long");
                assert_eq!(core(form), (0, form), "{form} has marks around it");
                let before = seen.insert(form.to_lowercase(), name);
                assert!(
                    before.is_none_or(|before| before == name),
                    "{form} is also listed for {before:?}"
                );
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
                "Usamos Superbase, Cloud Flare y Bit Bucket.",
                "Usamos Supabase, Cloudflare y Bitbucket.",
            ),
            ("¿Lo tienes en (git hub)?", "¿Lo tienes en (GitHub)?"),
            ("Se lo pedí a Cloud Code.", "Se lo pedí a Claude Code."),
            (
                "Está hecho con Next JS y Svelkit",
                "Está hecho con Next.js y SvelteKit",
            ),
            (
                "The page uses tailwin and graph QL.",
                "The page uses Tailwind and GraphQL.",
            ),
            (
                "Págame por Bisum.\nO con Super Metrics y tik tok.",
                "Págame por Bizum.\nO con Super Metrics y TikTok.",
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
            "Hablo de CSS, no de JS.",
            "Esa sustancia es una superbase.",
            "The grant supports 11 labs.",
            "We compared design versus code.",
            "Paint the sand in blue.",
            "You can use the I combinator, or the Y combinator.",
            "My son yelled, “Go Daddy!”",
            "My friend Oyama is here.",
            "Load the next JS file.",
            "Click Up to go to the parent folder.",
            "Los premios ESLAND son en Andorra.",
            "It was easy peasy lemon squeezy, with a hugging face and a pie charm.",
            "I do this next. JS comes later, and then we raycast from the camera.",
            "Lo hacemos con Google Cloud Code y no con otro.",
            "",
        ] {
            for language in [None, Some("en")] {
                assert_eq!(restore_known_names(text, &[], language), text);
            }
        }
    }

    #[test]
    fn what_means_something_in_english_is_a_name_in_spanish() {
        for (heard, written) in [
            ("Lo leí con 11 labs.", "Lo leí con ElevenLabs."),
            ("Págame por pay pal.", "Págame por PayPal."),
            ("Corre en Oyama, en local.", "Corre en Ollama, en local."),
        ] {
            assert_eq!(restore_known_names(heard, &[], Some("es")), written);
            assert_eq!(restore_known_names(heard, &[], None), heard);
        }
    }

    #[test]
    fn the_users_own_words_come_first() {
        let own = ["Posthog", "super base"];
        assert_eq!(
            restore_known_names("Mira post hog en super base y bercel", &own, Some("es")),
            "Mira Posthog en super base y Vercel"
        );
        // A shortcut that shares a word with a form, and a term that is
        // written with its accent apart.
        assert_eq!(
            restore_known_names("git hub link", &["hub link"], None),
            "git hub link"
        );
        assert_eq!(
            restore_known_names("We use Google Cloud Code.", &["Google"], None),
            "We use Google Cloud Code."
        );
        let apart = "Clavi\u{301}o";
        for said in ["Clavío", apart] {
            let text = format!("Habla con {said} hoy");
            for term in ["Clavío", apart] {
                assert_eq!(restore_known_names(&text, &[term], Some("es")), text);
            }
            assert_eq!(
                restore_known_names(&text, &[], Some("es")),
                "Habla con Klaviyo hoy"
            );
        }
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
