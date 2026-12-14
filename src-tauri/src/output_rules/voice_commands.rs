//! Voice commands: the few phrases that do something instead of being
//! written. "nueva línea" / "new line" break the line, "nuevo párrafo" /
//! "new paragraph" leave a blank line, "viñeta" / "bullet" starts an item
//! of a hyphen list on a line of its own ("Viñeta, pan. Viñeta, leche." →
//! "- Pan\n- Leche"), and two work at the very end only: "pega el
//! portapapeles" / "paste clipboard" adds the clipboard's text after what
//! was said, and "pulsa enter" / "pulsa intro" / "press enter" presses the
//! key once the text is in.
//!
//! Willow's reviewers complained about ordinary words being taken as
//! commands, so the rule is narrow: **a command is a clause of its own.**
//! Before it comes the start of the dictation, a line break, or one of
//! `. , ; : ! ? …`; after it the end of the dictation, a line break, or one
//! of the same marks. Said in the middle of a clause it is just words:
//! "abrí una nueva línea de negocio" stays as it is, and so does "para
//! enviarlo pulsa enter". The speaker pauses around a command, and the
//! speech model writes that pause as punctuation.
//!
//! Commands are carried out on the transcript, before the cleanup, so the
//! model never sees one (see `output_rules::dictated`).

use super::join::Casing;
use crate::cleanup::guard::fold_char;
use crate::text_shortcuts::{words, Word};

/// The marks that can separate a command from the words around it.
const CLAUSE_MARKS: &[char] = &['.', ',', ';', ':', '!', '?', '…'];

/// What a line command writes, by its words (lowercase, accents folded).
/// The longer of two that open alike comes first.
const LINE_COMMANDS: &[(&[&str], &str)] = &[
    (&["nueva", "linea"], "\n"),
    (&["new", "line"], "\n"),
    (&["nuevo", "parrafo"], "\n\n"),
    (&["new", "paragraph"], "\n\n"),
    (&["nueva", "vineta"], BULLET),
    (&["vineta"], BULLET),
    (&["new", "bullet"], BULLET),
    (&["bullet", "point"], BULLET),
    (&["bullet"], BULLET),
];

/// What opens an item of a hyphen list.
const BULLET: &str = "\n- ";

const PASTE_COMMANDS: &[&[&str]] = &[
    &["pega", "el", "portapapeles"],
    &["pegar", "el", "portapapeles"],
    &["pega", "portapapeles"],
    &["pegar", "portapapeles"],
    &["paste", "the", "clipboard"],
    &["paste", "clipboard"],
];

const ENTER_COMMANDS: &[&[&str]] = &[
    &["pulsa", "enter"],
    &["pulsa", "intro"],
    &["press", "enter"],
];

/// Whether `found` are the words of `command`, with only spaces between them.
pub(super) fn says(found: &[Word], command: &[&str], text: &str) -> bool {
    found.len() == command.len()
        && found
            .iter()
            .zip(command)
            .all(|(word, expected)| word.lower.chars().flat_map(fold_char).eq(expected.chars()))
        && found
            .windows(2)
            .all(|pair| text[pair[0].end..pair[1].start].chars().all(|c| c == ' '))
}

/// Whether a clause ends where `before` does: nothing came before, or a line
/// break or a clause mark did. An opening `¿` or `¡` the speech model put on
/// the command itself does not count.
fn clause_ends(before: &str) -> bool {
    let before = before.trim_end_matches([' ', '\t', '¿', '¡']);
    before
        .chars()
        .next_back()
        .is_none_or(|c| c == '\n' || c == '\r' || CLAUSE_MARKS.contains(&c))
}

/// Whether a clause starts where `after` does.
fn clause_starts(after: &str) -> bool {
    after
        .trim_start_matches([' ', '\t'])
        .chars()
        .next()
        .is_none_or(|c| c == '\n' || c == '\r' || CLAUSE_MARKS.contains(&c))
}

/// `before` without the pause before a command: the spaces, an opening mark
/// meant for the command, and the comma or semicolon the speech model wrote
/// for the pause. A full stop, a question mark or a colon belongs to the
/// sentence and stays.
fn without_pause(before: &str) -> &str {
    let before = before.trim_end_matches(|c: char| c.is_whitespace() || matches!(c, '¿' | '¡'));
    before.strip_suffix([',', ';']).unwrap_or(before).trim_end()
}

/// `after` without the punctuation and space that went with a command.
fn without_command_tail(after: &str) -> &str {
    after
        .trim_start_matches([' ', '\t'])
        .trim_start_matches(CLAUSE_MARKS)
        .trim_start()
}

/// Takes a "press enter" command off the end of a dictation: `Some` with the
/// text that is left when the dictation ends in one, said as a clause of its
/// own. The command takes its punctuation with it.
pub fn split_press_enter(text: &str) -> Option<&str> {
    split_final(text, ENTER_COMMANDS)
}

/// Takes a "paste clipboard" command off the end of a dictation, as
/// [`split_press_enter`] takes its own.
pub fn split_paste_clipboard(text: &str) -> Option<&str> {
    split_final(text, PASTE_COMMANDS)
}

/// `text` without the one of `commands` it ends in, said as a clause of its
/// own.
fn split_final<'a>(text: &'a str, commands: &[&[&str]]) -> Option<&'a str> {
    let all = words(text);
    commands.iter().find_map(|command| {
        let tail = all.get(all.len().checked_sub(command.len())?..)?;
        let (first, last) = (tail.first()?, tail.last()?);
        let nothing_after = text[last.end..]
            .chars()
            .all(|c| c.is_whitespace() || CLAUSE_MARKS.contains(&c));
        (says(tail, command, text) && nothing_after && clause_ends(&text[..first.start]))
            .then(|| without_pause(&text[..first.start]))
    })
}

/// Replaces every line command in `text` with its line break. The word that
/// follows a break opens a line, so it is capitalised (`casing` decides
/// whether it may be).
pub fn apply_line_breaks(text: &str, casing: &Casing) -> String {
    let all = words(text);
    let mut out = String::with_capacity(text.len());
    let mut copied_to = 0;
    let mut index = 0;
    // Set once a break is written: what comes next opens a line.
    let mut opens_line = false;
    let push = |out: &mut String, piece: &str, opens_line: bool| {
        if opens_line {
            out.push_str(&casing.capitalise_start(piece));
        } else {
            out.push_str(piece);
        }
    };
    while index < all.len() {
        let command = LINE_COMMANDS.iter().find(|(command, _)| {
            all.get(index..index + command.len())
                .is_some_and(|found| says(found, command, text))
        });
        let Some((command, line_break)) = command else {
            index += 1;
            continue;
        };
        let (start, end) = (all[index].start, all[index + command.len() - 1].end);
        if start < copied_to || !clause_ends(&text[..start]) || !clause_starts(&text[end..]) {
            index += 1;
            continue;
        }
        let is_bullet = *line_break == BULLET;
        // A bullet with nothing after it opens no item.
        if is_bullet && without_command_tail(&text[end..]).is_empty() {
            index += 1;
            continue;
        }
        push(&mut out, without_pause(&text[copied_to..start]), opens_line);
        if is_bullet && (out.is_empty() || out.ends_with('\n')) {
            // The line is already open: at the start, or after a break.
            out.push_str(BULLET.trim_start());
        } else {
            out.push_str(line_break);
        }
        opens_line = true;
        copied_to = text.len() - without_command_tail(&text[end..]).len();
        index += command.len();
    }
    push(&mut out, &text[copied_to..], opens_line);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn broken(text: &str) -> String {
        apply_line_breaks(text, &Casing::default())
    }

    #[test]
    fn a_line_command_becomes_a_line_break() {
        assert_eq!(
            broken("Hola Marta. Nueva línea. Te escribo para confirmar."),
            "Hola Marta.\nTe escribo para confirmar."
        );
        assert_eq!(
            broken("Hello team. New line. See you tomorrow."),
            "Hello team.\nSee you tomorrow."
        );
        // Without its accent, as a speech model may write it.
        assert_eq!(broken("Uno. Nueva linea. Dos."), "Uno.\nDos.");
    }

    #[test]
    fn a_bullet_command_opens_an_item_of_a_hyphen_list() {
        assert_eq!(
            broken("La compra: viñeta, pan. Viñeta, leche. Viñeta, huevos."),
            "La compra:\n- Pan.\n- Leche.\n- Huevos."
        );
        assert_eq!(
            broken("Bullet, call Ana. Bullet point, send the report."),
            "- Call Ana.\n- Send the report."
        );
        assert_eq!(
            broken("Pendiente. Nueva línea. Viñeta, pan."),
            "Pendiente.\n- Pan."
        );
        // The word inside a clause, and one with nothing after it.
        assert_eq!(
            broken("La viñeta del periódico es buena."),
            "La viñeta del periódico es buena."
        );
        assert_eq!(broken("Añade pan. Viñeta."), "Añade pan. Viñeta.");
    }

    #[test]
    fn paste_clipboard_comes_off_the_end_only() {
        assert_eq!(
            split_paste_clipboard("Mira este enlace: pega el portapapeles."),
            Some("Mira este enlace:")
        );
        assert_eq!(
            split_paste_clipboard("Here it is. Paste clipboard"),
            Some("Here it is.")
        );
        assert_eq!(split_paste_clipboard("Pega el portapapeles."), Some(""));
        assert_eq!(
            split_paste_clipboard("Luego pega el portapapeles en el correo."),
            None
        );
        assert_eq!(
            split_paste_clipboard("Dile que pega el portapapeles."),
            None
        );
    }

    #[test]
    fn a_paragraph_command_leaves_a_blank_line() {
        assert_eq!(
            broken("Eso es todo. Nuevo párrafo. Otro tema."),
            "Eso es todo.\n\nOtro tema."
        );
        assert_eq!(
            broken("That is all. New paragraph. Another thing."),
            "That is all.\n\nAnother thing."
        );
    }

    #[test]
    fn the_pause_around_a_command_goes_with_it() {
        // The commas were the pauses before and after the command.
        assert_eq!(
            broken("Hola Marta, nueva línea, te escribo para confirmar."),
            "Hola Marta\nTe escribo para confirmar."
        );
        assert_eq!(broken("leche; nueva línea; huevos"), "leche\nHuevos");
        // What ends the sentence before it stays.
        assert_eq!(broken("¿Vienes? Nueva línea. Dime."), "¿Vienes?\nDime.");
        assert_eq!(broken("Lista: nueva línea, pan"), "Lista:\nPan");
        // The cleanup's exclamation marks belong to the command.
        assert_eq!(broken("Uno. ¡Nueva línea! Dos."), "Uno.\nDos.");
    }

    #[test]
    fn a_command_at_either_end_works() {
        assert_eq!(broken("Nueva línea. Hola."), "\nHola.");
        assert_eq!(broken("Hola. Nueva línea."), "Hola.\n");
        assert_eq!(broken("Nueva línea"), "\n");
        assert_eq!(broken("new paragraph."), "\n\n");
    }

    #[test]
    fn commands_in_a_row_stack() {
        assert_eq!(
            broken("Uno. Nueva línea. Nueva línea. Dos."),
            "Uno.\n\nDos."
        );
        assert_eq!(
            broken("leche, nueva línea, huevos, nueva línea, pan"),
            "leche\nHuevos\nPan"
        );
    }

    #[test]
    fn ordinary_words_are_not_commands() {
        for text in [
            "Abrí una nueva línea de negocio.",
            "Ayer abrí una nueva línea.",
            "Nueva línea de producto, ya sabes.",
            "La empresa, nueva línea de negocio incluida, crece.",
            "We need a new line of products.",
            "Start a new paragraph when the topic changes.",
            "Es un nuevo párrafo del contrato.",
            "Añade una nueva línea, por favor.",
            "Hola, nueva línea te escribo.",
        ] {
            assert_eq!(broken(text), text, "{text}");
        }
    }

    #[test]
    fn a_word_with_its_own_shape_keeps_it_after_a_break() {
        assert_eq!(
            broken("Uno. Nueva línea. iPhone nuevo."),
            "Uno.\niPhone nuevo."
        );
        let lowercase = Casing {
            lowercase_tone: true,
            ..Casing::default()
        };
        assert_eq!(
            apply_line_breaks("uno, nueva línea, dos", &lowercase),
            "uno\ndos"
        );
    }

    #[test]
    fn a_break_the_cleanup_already_wrote_is_not_doubled() {
        assert_eq!(broken("Uno.\nNueva línea.\nDos."), "Uno.\nDos.");
    }

    #[test]
    fn press_enter_is_taken_off_the_end() {
        assert_eq!(
            split_press_enter("Te veo mañana. Pulsa enter."),
            Some("Te veo mañana.")
        );
        assert_eq!(
            split_press_enter("Te veo mañana, pulsa intro"),
            Some("Te veo mañana")
        );
        assert_eq!(
            split_press_enter("See you tomorrow. Press Enter!"),
            Some("See you tomorrow.")
        );
        assert_eq!(
            split_press_enter("¿Te va bien? ¡Pulsa Enter!"),
            Some("¿Te va bien?")
        );
        assert_eq!(split_press_enter("Vale\npulsa enter"), Some("Vale"));
        // Nothing but the command.
        assert_eq!(split_press_enter("Pulsa enter."), Some(""));
        assert_eq!(split_press_enter("press enter"), Some(""));
    }

    #[test]
    fn press_enter_only_counts_at_the_very_end_and_alone() {
        for text in [
            // Not at the end.
            "Pulsa enter. Y luego me avisas.",
            "Pulsa enter y luego me avisas.",
            // Part of a clause.
            "Para enviarlo pulsa enter.",
            "Then you press enter.",
            "Cuando termines de escribir pulsa intro",
            // Other words.
            "Pulsa el enter.",
            "Presiona enter.",
            "Pulsa, enter.",
            "",
        ] {
            assert_eq!(split_press_enter(text), None, "{text}");
        }
    }
}
