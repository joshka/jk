//! Undo and redo, with the graph they would bring back.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind};
use jk_cli::{JjLog, JjRecovery, RecoveryCommand};
use jk_tui::log_view::LogView;
use ratatui::Frame;
use ratatui::prelude::{Line, Span};

use crate::choosing::{command_line, lead_span, render_panel};
use crate::forecast::{Forecaster, Kind, Question, result_lines};
use crate::mutation_preview::PendingCommandPreview;
use crate::state::{AppState, AppView, InputMode};

/// An undo or redo that waits for `Enter`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PendingRecovery {
    command: RecoveryCommand,
    pending: PendingCommandPreview,
}

impl PendingRecovery {
    pub fn question(&self) -> Question {
        Question {
            spec: self.pending.preview.spec.clone(),
            sources: Vec::new(),
            kind: Kind::Restore,
        }
    }

    pub fn render(&self, frame: &mut Frame<'_>, log: &LogView, forecaster: &Forecaster) {
        let latest = forecaster.latest(Some(&self.question()));
        let mut lines = Vec::new();
        if let Some((Ok(forecast), true)) = latest {
            forecast.log.render_choosing(frame, &forecast.parts, None);
            // jj names the operation it would undo, and that is the question being asked.
            let named = forecast.said.iter().find_map(|line| {
                let lead = match self.command {
                    RecoveryCommand::Undo => "Undid operation: ",
                    RecoveryCommand::Redo => "Restored to operation: ",
                };
                line.strip_prefix(lead)
            });
            if let Some(operation) = named {
                let (_, what) = operation.split_once(") ").unwrap_or(("", operation));
                lines.push(Line::from(vec![
                    lead_span("Undoes"),
                    Span::styled(short_ids(what), jk_tui::styles::TITLE),
                ]));
                if self.command == RecoveryCommand::Redo {
                    lines[0].spans[0] = lead_span("Redoes");
                }
                lines.push(Line::default());
            }
        } else {
            log.render_choosing(frame, &[], None);
        }
        let (title, command) = match self.command {
            RecoveryCommand::Undo => ("Undo", "jj undo"),
            RecoveryCommand::Redo => ("Redo", "jj redo"),
        };
        lines.push(command_line(command.to_owned()));
        lines.extend(result_lines(latest));
        let hint = if self.command == RecoveryCommand::Undo {
            "undo"
        } else {
            "redo"
        };
        render_panel(frame, title, lines, &[("enter", hint), ("esc", "cancel")]);
    }
}

/// jj writes whole commit IDs in an operation's description, and eight characters are enough here.
fn short_ids(text: &str) -> String {
    text.split(' ')
        .map(|word| {
            let is_id = word.len() >= 40 && word.bytes().all(|byte| byte.is_ascii_hexdigit());
            if is_id { &word[..8] } else { word }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Asks before an undo or redo, showing what it would bring back.
pub fn open(
    state: &mut AppState,
    log_source: &JjLog,
    source: &JjRecovery,
    command: RecoveryCommand,
) {
    // Unsaved files become an operation of their own when jj runs next. Taking them in now means
    // the forecast and the command are about the same operation.
    let AppView::Log(log) = state.views.active_mut() else {
        return;
    };
    crate::refresh::refresh_log_with_runner(
        log,
        &mut state.history,
        log_source,
        jk_core::CommandSource::new(jk_core::SourceView::Log, jk_core::SourceAction::Refresh),
        crate::runner::system_runner(),
    );
    let preview = source.spec_for(command).command_preview();
    let pending = match command {
        RecoveryCommand::Undo => PendingCommandPreview::undo(preview),
        RecoveryCommand::Redo => PendingCommandPreview::redo(preview),
    };
    state.modes.push(InputMode::Recovery {
        pending: Box::new(PendingRecovery { command, pending }),
    });
}

/// Asks before an undo or redo where there is no graph to show it in: on another list, or in a
/// terminal that can't tint a panel.
pub fn open_command(state: &mut AppState, source: &JjRecovery, command: RecoveryCommand) {
    let preview = source.spec_for(command).command_preview();
    let mut pending = match command {
        RecoveryCommand::Undo => PendingCommandPreview::undo(preview),
        RecoveryCommand::Redo => PendingCommandPreview::redo(preview),
    };
    pending.details = vec![
        match command {
            RecoveryCommand::Undo => "Takes back the latest operation, whatever made it.",
            RecoveryCommand::Redo => "Brings back the operation that was undone last.",
        }
        .to_owned(),
    ];
    state.modes.push(InputMode::CommandPreview { pending });
}

/// Handles a key. `Enter` turns the question into a command that is ready to run.
pub fn handle_input(state: &mut AppState, key: KeyEvent) {
    let Some(InputMode::Recovery { pending }) = state.modes.active() else {
        return;
    };
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => {
            state.modes.pop();
        }
        KeyCode::Enter if key.kind == KeyEventKind::Press => {
            if matches!(
                state.forecaster.latest(Some(&pending.question())),
                Some((Err(_), true))
            ) {
                return;
            }
            let pending = pending.pending.clone();
            state.modes.pop();
            state.modes.push(InputMode::CommandPreview { pending });
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use crossterm::event::KeyModifiers;

    use super::*;
    use crate::test_support::log_app_view;

    fn asking(command: RecoveryCommand) -> AppState {
        let preview = JjRecovery::default().spec_for(command).command_preview();
        let pending = match command {
            RecoveryCommand::Undo => PendingCommandPreview::undo(preview),
            RecoveryCommand::Redo => PendingCommandPreview::redo(preview),
        };
        let mut state = AppState::new(log_app_view("aaa"));
        state.modes.push(InputMode::Recovery {
            pending: Box::new(PendingRecovery { command, pending }),
        });
        state
    }

    fn press(state: &mut AppState, code: KeyCode) {
        handle_input(state, KeyEvent::new(code, KeyModifiers::NONE));
    }

    #[test]
    fn escape_leaves_everything_as_it_is() {
        let mut state = asking(RecoveryCommand::Undo);
        press(&mut state, KeyCode::Esc);
        assert_eq!(state.modes.active(), None);

        let mut state = asking(RecoveryCommand::Undo);
        press(&mut state, KeyCode::Char('q'));
        assert_eq!(state.modes.active(), None);
    }

    #[test]
    fn enter_runs_it_unless_jj_has_nothing_to_undo() {
        let mut state = asking(RecoveryCommand::Redo);
        let Some(InputMode::Recovery { pending }) = state.modes.active() else {
            panic!("expected the question");
        };
        let question = pending.question();
        state
            .forecaster
            .answer(question, Err("Nothing to redo".to_owned()));
        press(&mut state, KeyCode::Enter);
        assert!(matches!(
            state.modes.active(),
            Some(InputMode::Recovery { .. })
        ));

        state.forecaster.clear();
        press(&mut state, KeyCode::Enter);
        let Some(InputMode::CommandPreview { pending }) = state.modes.active() else {
            panic!("expected the command");
        };
        assert!(pending.preview.command_line.ends_with(" redo"));
    }

    #[test]
    fn only_whole_commit_ids_are_shortened() {
        let id = "16794143761a3e2e67974a58e6536a39d46bb3eb";
        assert_eq!(
            short_ids(&format!("abandon commit {id}")),
            "abandon commit 16794143"
        );
        assert_eq!(short_ids("describe commit abc"), "describe commit abc");
    }
}
