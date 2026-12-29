//! Texts from a backup are printed without characters that a console carries out or that make
//! another text of them: a backup may come from anybody.

use sk_core::events::Event;

/// `text` as one line that shows what it is.
pub(super) fn clean(text: &str) -> String {
    let shown = |c: char| {
        let is_hidden = c.is_control()
            || matches!(
                c,
                '\u{ad}'
                    | '\u{180e}'
                    | '\u{200b}'..='\u{200f}'
                    | '\u{2028}'..='\u{202e}'
                    | '\u{2060}'..='\u{206f}'
                    | '\u{061c}'
                    | '\u{feff}'
                    | '\u{fff9}'..='\u{fffb}'
                    | '\u{e0000}'..='\u{e007f}'
            );
        if is_hidden {
            char::REPLACEMENT_CHARACTER
        } else {
            c
        }
    };
    text.chars().map(shown).collect()
}

/// `event` with clean names and messages.
pub(super) fn clean_event(mut event: Event) -> Event {
    match &mut event {
        Event::BackupProgress {
            current: Some(text),
            ..
        }
        | Event::ProgramInstall { id: text, .. }
        | Event::Log { message: text, .. } => *text = clean(text),
        _ => {}
    }
    event
}
