//! Going to a place in the repository.
//!
//! A place takes over from the one before it, so however many are visited, one step back leads to
//! the first screen.

use jk_cli::{JjLog, JjLogCommand};
use jk_core::{CommandSource, LogSnapshot, SourceAction, SourceView};
use jk_tui::command_discovery::MenuAction;
use jk_tui::log_view::LogView;

use crate::actions::AppSources;
use crate::state::{AppState, AppView};

/// Goes to a place. Returns whether the menu row was one.
pub fn go(state: &mut AppState, sources: &mut AppSources<'_>, place: MenuAction) -> bool {
    if !matches!(
        place,
        MenuAction::Log
            | MenuAction::Home
            | MenuAction::Status
            | MenuAction::Bookmarks
            | MenuAction::Workspaces
            | MenuAction::OperationLog
            | MenuAction::CommandHistory
    ) {
        return false;
    }
    state.reader.close();
    return_to_first_screen(state, sources.log);
    match place {
        MenuAction::Log => show_log(state, sources.log, JjLogCommand::Log),
        MenuAction::Home => show_log(state, sources.log, JjLogCommand::ConfiguredDefault),
        MenuAction::Status => {
            if let AppView::Status { view, query } = state.views.active_mut() {
                crate::refresh::refresh_status(view, query, &mut state.history, sources.status);
            } else {
                crate::workspace_routes::push_status(state, sources.status);
            }
        }
        MenuAction::Bookmarks => {
            if matches!(state.views.active(), AppView::Bookmarks { .. }) {
                crate::bookmark_routes::refresh_bookmarks(state, sources.bookmarks);
            } else {
                crate::bookmark_routes::open_bookmarks(state, sources.bookmarks);
            }
        }
        MenuAction::Workspaces => {
            crate::workspace_routes::open_workspaces(state, sources.workspaces);
        }
        MenuAction::OperationLog => {
            crate::command_history::open_operation_log(state, sources.operation);
        }
        _ => crate::command_history::open_command_history(state),
    }
    true
}

/// Closes everything that was opened from the first screen.
fn return_to_first_screen(state: &mut AppState, source: &mut JjLog) {
    while state.pop_log_drill(source) || state.views.pop() {}
}

/// Shows one of the two logs, in the first screen if that is a log.
fn show_log(state: &mut AppState, source: &mut JjLog, command: JjLogCommand) {
    let mut next = source.clone().with_command(command);
    if command == JjLogCommand::ConfiguredDefault {
        next = next.with_configured_template();
    }
    state.refreshes.cancel_active();
    if let AppView::Log(log) = state.views.active_mut() {
        if next == *source {
            // It is already on screen, so it can be read while it is brought up to date.
            log.show_loading();
            state.refreshes.start_manual(next);
        } else {
            crate::refresh::switch_log_command(log, &mut state.history, source, command);
        }
        return;
    }
    let mut runner = crate::recording_runner(
        &mut state.history,
        CommandSource::new(SourceView::Log, SourceAction::Refresh),
    );
    let view = match next.load_with_runner(&mut runner) {
        Ok(snapshot) => LogView::new(snapshot),
        Err(error) => {
            let mut view = LogView::new(LogSnapshot::default());
            view.show_error(error.to_string());
            view
        }
    };
    *source = next;
    state.views.push(AppView::Log(view));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{diff_app_view, log_app_view, workspace_app_view};

    #[test]
    fn going_somewhere_else_closes_what_was_open() {
        let first = log_app_view("aaa");
        let mut state = AppState::new(first.clone());
        let mut source = JjLog::default();
        let original = source.clone();
        // An opened `~`, and then other screens on top of it.
        source = source.with_revset("aaa::bbb");
        state.push_log_source(original.clone());
        state.views.push(log_app_view("bbb"));
        state.views.push(diff_app_view("bbb"));
        state.views.push(AppView::Workspaces {
            view: workspace_app_view(),
        });

        return_to_first_screen(&mut state, &mut source);

        assert_eq!(state.views.len(), 1);
        assert_eq!(state.views.active(), &first);
        assert_eq!(source, original);
    }
}
