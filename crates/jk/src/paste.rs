//! Pasted text, which is only ever text.
//!
//! Terminals send a paste as if it had been typed unless an application asks them not to. Then each
//! character would be a key, and on a list some of those change the repository.

use std::io;

use crossterm::event::{
    DisableBracketedPaste, EnableBracketedPaste, KeyCode, KeyEvent, KeyModifiers,
};
use crossterm::execute;

use crate::state::{AppState, InputMode};

/// Asks the terminal to mark pasted text.
pub fn enable() -> io::Result<()> {
    execute!(io::stdout(), EnableBracketedPaste)
}

/// Undoes [`enable`].
pub fn disable() -> io::Result<()> {
    execute!(io::stdout(), DisableBracketedPaste)
}

/// Takes pasted text. A description keeps its lines. Every other field has one line, so the text
/// comes back as keys to type into it. Where nothing is typed, a paste does nothing.
pub fn receive(state: &mut AppState, text: &str) -> Vec<KeyEvent> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    if let Some(InputMode::DescribeMessage { message, .. }) = state.modes.active_mut() {
        message.insert(&text);
        return Vec::new();
    }
    let is_typing =
        state.modes.is_typing() || (is_free(state) && state.reader.is_typing(state.views.active()));
    if !is_typing {
        return Vec::new();
    }
    text.trim_end()
        .chars()
        .map(|character| {
            if matches!(character, '\n' | '\t') {
                ' '
            } else {
                character
            }
        })
        .filter(|character| !character.is_control())
        .map(|character| KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE))
        .collect()
}

fn is_free(state: &AppState) -> bool {
    state.modes.active().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::description_editor::DescriptionEditor;
    use crate::test_support::log_app_view;

    fn typed(keys: &[KeyEvent]) -> String {
        keys.iter()
            .filter_map(|key| match key.code {
                KeyCode::Char(character) => Some(character),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_paste_on_a_list_does_nothing() {
        let mut state = AppState::new(log_app_view("aaa"));
        assert!(receive(&mut state, "aa\ny\n").is_empty());
        assert!(state.modes.active().is_none());
    }

    #[test]
    fn a_description_keeps_its_lines() {
        let mut state = AppState::new(log_app_view("aaa"));
        state.modes.push(InputMode::DescribeMessage {
            rev: "aaa".to_owned(),
            message: DescriptionEditor::new("Fix: "),
        });
        assert!(receive(&mut state, "one\r\ntwo\rthree").is_empty());
        let Some(InputMode::DescribeMessage { message, .. }) = state.modes.active() else {
            panic!("expected the editor to stay open");
        };
        assert_eq!(message.text(), "Fix: one\ntwo\nthree");
    }

    #[test]
    fn a_field_of_one_line_gets_one_line_and_does_not_run() {
        let mut state = AppState::new(log_app_view("aaa"));
        state.modes.push(InputMode::JjCommand {
            input: String::new(),
            error: None,
        });
        let keys = receive(&mut state, "log -r\n\t@\u{1b}\n");
        assert_eq!(typed(&keys), "log -r  @");
        assert!(keys.iter().all(|key| key.code != KeyCode::Enter));
    }
}
