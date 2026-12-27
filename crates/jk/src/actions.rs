use jk_cli::{
    JjAbandon, JjBookmarks, JjDiff, JjEdit, JjEvolog, JjGitRemote, JjLog, JjNew, JjOperation,
    JjRecovery, JjRestore, JjShow, JjSquash, JjStatus, JjWorkspaces, RecoveryCommand,
};
use jk_tui::bookmark_view::BookmarkAction;
use jk_tui::command_discovery::MenuAction;
use jk_tui::log_view::LogAction;

use crate::key::AppKey;
use crate::state::{AppState, AppView, InputMode};
use crate::workspace_lifecycle::WorkspaceLifecycleKind;
use crate::{
    SearchDirection, abandon_or_preview, apply_action, apply_bookmark_action, apply_search_action,
    copy_selected_command, edit_command_output, execute_edit_action, execute_new_action,
    open_command_history_operation, open_diff_file_list, open_diff_formats,
    open_external_command_mode, open_help, open_jj_command_mode, open_menu, open_remote_preview,
    open_restore_preview, open_squash_preview, open_template_selector,
    push_selected_command_history_details, push_selected_evolog, push_selected_operation_show,
    push_selected_workspace_log, push_selected_workspace_status,
};

pub struct AppSources<'a> {
    pub(crate) log: &'a mut JjLog,
    pub(crate) diff: &'a JjDiff,
    pub(crate) evolog: &'a JjEvolog,
    pub(crate) show: &'a JjShow,
    pub(crate) status: &'a JjStatus,
    pub(crate) abandon: &'a JjAbandon,
    pub(crate) new_change: &'a JjNew,
    pub(crate) edit: &'a JjEdit,
    pub(crate) squash: &'a JjSquash,
    pub(crate) restore: &'a JjRestore,
    pub(crate) rebase: &'a jk_cli::JjRebase,
    pub(crate) operation: &'a JjOperation,
    pub(crate) recovery: &'a JjRecovery,
    pub(crate) workspaces: &'a JjWorkspaces,
    pub(crate) bookmarks: &'a JjBookmarks,
    pub(crate) remotes: &'a JjGitRemote,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DispatchResult {
    Continue,
    Quit,
}

/// Does what a key or a menu row asks for on the active screen.
pub fn dispatch_app_key(
    state: &mut AppState,
    sources: &mut AppSources<'_>,
    app_key: AppKey,
) -> DispatchResult {
    let was_full_screen = state.reader.zoomed(state.views.active());
    if app_key == AppKey::Action(LogAction::Refresh) {
        state.reader.forget();
    }
    if state.reader.act(state.views.active(), app_key) {
        return DispatchResult::Continue;
    }
    match app_key {
        AppKey::Quit => return DispatchResult::Quit,
        AppKey::Close => return close(state, sources.log),
        AppKey::Back => step_back(state, sources.log),
        AppKey::Action(action) => apply_view_action(state, sources, action),
        AppKey::NextRow => apply_view_action(state, sources, LogAction::Next),
        AppKey::PreviousRow => apply_view_action(state, sources, LogAction::Previous),
        AppKey::Files => apply_view_action(state, sources, LogAction::OpenDiff),
        AppKey::Open => open_selected(state, sources),
        AppKey::OpenMenu(menu) => open_menu(state, menu),
        AppKey::Menu(action) => {
            run_menu_action(state, sources, action);
            // What went wrong is on the list's bottom row, so the list has to be in view.
            if was_full_screen && state.modes.active().is_none() && list_shows_failure(state) {
                state.reader.close();
            }
        }
        AppKey::Help => open_help(state),
        AppKey::StartSearch => state.modes.push(InputMode::Search {
            query: String::new(),
        }),
        AppKey::SearchNext => apply_search_action(state, SearchDirection::Next),
        AppKey::SearchPrevious => apply_search_action(state, SearchDirection::Previous),
        AppKey::FileList => open_diff_file_list(state),
        AppKey::DiffFormat => open_diff_formats(state),
        AppKey::CopyCommand => copy_selected_command(state),
        AppKey::EditCommandOutput => edit_command_output(state),
        AppKey::StartCommandMode => open_jj_command_mode(state),
        AppKey::StartExternalCommandMode => open_external_command_mode(state),
        // Without a row there is no pane to scroll, hide, or arrange.
        AppKey::ScrollPaneDown
        | AppKey::ScrollPaneUp
        | AppKey::HidePane
        | AppKey::SideBySide
        | AppKey::Ignore => {}
    }
    DispatchResult::Continue
}

fn list_shows_failure(state: &AppState) -> bool {
    matches!(state.views.active(), AppView::Log(log) if log.shows_failure())
}

/// Closes the active screen. The first one has nothing behind it, so that ends jk.
fn close(state: &mut AppState, source: &mut JjLog) -> DispatchResult {
    if state.pop_log_drill(source) || state.views.pop() {
        DispatchResult::Continue
    } else {
        DispatchResult::Quit
    }
}

/// Takes one step back: out of a search, then marks, then an opened `~`, then the screen. On the
/// first screen there is nothing left to leave.
pub(crate) fn step_back(state: &mut AppState, source: &mut JjLog) {
    if clear_search(state) {
        return;
    }
    if let AppView::Log(log) = state.views.active_mut()
        && log.has_marks()
    {
        let _ = log.apply(LogAction::ClearMarks);
        return;
    }
    if !state.pop_log_drill(source) {
        state.views.pop();
    }
}

/// Forgets what was searched for on the active screen. Returns whether something was.
pub(crate) fn clear_search(state: &mut AppState) -> bool {
    match state.views.active_mut() {
        AppView::Log(log) => log.clear_search(),
        AppView::Diff { view, .. } => view.clear_search(),
        view => view
            .rendered_mut()
            .is_some_and(jk_tui::rendered_view::RenderedView::clear_search),
    }
}

fn apply_view_action(state: &mut AppState, sources: &mut AppSources<'_>, action: LogAction) {
    if action == LogAction::CollapseExpanded
        && matches!(state.views.active(), AppView::Log(log) if !log.is_expanded())
        && state.pop_log_drill(sources.log)
    {
        return;
    }
    if matches!(state.views.active(), AppView::Bookmarks { .. }) {
        if let Some(action) = bookmark_action_for_log_action(action) {
            apply_bookmark_action(state, sources.bookmarks, sources.show, action);
        }
        return;
    }
    apply_action(
        state,
        sources.log,
        sources.diff,
        sources.evolog,
        sources.show,
        sources.status,
        sources.operation,
        sources.workspaces,
        action,
    );
}

const fn bookmark_action_for_log_action(action: LogAction) -> Option<BookmarkAction> {
    Some(match action {
        LogAction::Previous => BookmarkAction::Previous,
        LogAction::Next => BookmarkAction::Next,
        LogAction::PagePrevious => BookmarkAction::PagePrevious,
        LogAction::PageNext => BookmarkAction::PageNext,
        LogAction::HalfPagePrevious => BookmarkAction::HalfPagePrevious,
        LogAction::HalfPageNext => BookmarkAction::HalfPageNext,
        LogAction::First => BookmarkAction::First,
        LogAction::Last => BookmarkAction::Last,
        LogAction::Refresh => BookmarkAction::Refresh,
        _ => return None,
    })
}

/// Opens a row that the pane has no answer for, such as a `~` in the log.
fn open_selected(state: &mut AppState, sources: &mut AppSources<'_>) {
    match state.views.active() {
        AppView::Log(log) if log.selected_elision_revset().is_some() => {
            state.reader.close();
            apply_view_action(state, sources, LogAction::ToggleExpanded);
        }
        AppView::Bookmarks { .. } => {
            let action = BookmarkAction::OpenTarget;
            apply_bookmark_action(state, sources.bookmarks, sources.show, action);
        }
        AppView::OperationLog { .. } => push_selected_operation_show(state, sources.operation),
        AppView::Workspaces { .. } => push_selected_workspace_log(state, sources.workspaces),
        AppView::CommandHistory { .. } => push_selected_command_history_details(state),
        _ => {}
    }
}

fn run_menu_action(state: &mut AppState, sources: &mut AppSources<'_>, action: MenuAction) {
    if crate::places::go(state, sources, action) {
        return;
    }
    let bookmark = match action {
        MenuAction::CreateBookmark => Some(BookmarkAction::Create),
        MenuAction::MoveBookmark => Some(BookmarkAction::Move),
        MenuAction::DeleteBookmark => Some(BookmarkAction::Delete),
        _ => None,
    };
    if let Some(action) = bookmark {
        apply_bookmark_action(state, sources.bookmarks, sources.show, action);
        return;
    }
    let workspace = match action {
        MenuAction::AddWorkspace => Some(WorkspaceLifecycleKind::Add),
        MenuAction::RenameWorkspace => Some(WorkspaceLifecycleKind::Rename),
        MenuAction::ForgetWorkspace => Some(WorkspaceLifecycleKind::Forget),
        MenuAction::UpdateStaleWorkspace => Some(WorkspaceLifecycleKind::UpdateStale),
        _ => None,
    };
    if let Some(kind) = workspace {
        crate::workspace_routes::open_workspace_lifecycle(state, sources.workspaces, kind);
        return;
    }
    match action {
        MenuAction::FirstRow => apply_view_action(state, sources, LogAction::First),
        MenuAction::Describe => crate::open_describe_message(state),
        MenuAction::NewChange => execute_new_action(state, sources.log, sources.new_change),
        MenuAction::EditChange => execute_edit_action(state, sources.log, sources.edit),
        MenuAction::Squash => open_squash_preview(state, sources.squash),
        MenuAction::Rebase => crate::rebase::open_rebase_destination(state, sources.rebase),
        MenuAction::Abandon => abandon_or_preview(state, sources.log, sources.abandon),
        MenuAction::Restore => open_restore_preview(state, sources.restore),
        MenuAction::Undo => start_recovery(state, sources, RecoveryCommand::Undo),
        MenuAction::Redo => start_recovery(state, sources, RecoveryCommand::Redo),
        MenuAction::Fetch => open_remote_preview(state, sources.remotes, false),
        MenuAction::PushDryRun => open_remote_preview(state, sources.remotes, true),
        MenuAction::JjDiff => apply_view_action(state, sources, LogAction::OpenDiff),
        MenuAction::Evolog => push_selected_evolog(state, sources.evolog),
        MenuAction::LogTemplate => open_template_selector(&mut state.modes, sources.log),
        MenuAction::WorkspaceLog => push_selected_workspace_log(state, sources.workspaces),
        MenuAction::WorkspaceStatus => push_selected_workspace_status(state, sources.workspaces),
        MenuAction::CommandOperation => open_command_history_operation(state, sources.operation),
        MenuAction::BackgroundCommands => {
            if let AppView::CommandHistory { view } = state.views.active_mut() {
                view.toggle_quiet();
            }
        }
        // The rest were handled above, or belong to a full screen change.
        _ => {}
    }
}

/// Undo and redo always ask first, and show what they would bring back where the graph can.
fn start_recovery(state: &mut AppState, sources: &mut AppSources<'_>, command: RecoveryCommand) {
    if jk_tui::surface::has_tints() && matches!(state.views.active(), AppView::Log(_)) {
        crate::recovery::open(state, sources.log, sources.recovery, command);
    } else {
        crate::recovery::open_command(state, sources.recovery, command);
    }
}

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
    use jk_cli::JjDescribe;
    use jk_tui::bookmark_view::{BookmarkRow, BookmarkView, BookmarkViewSnapshot};
    use jk_tui::command_discovery::{BindingContext, Menu, menu_rows};

    use super::*;
    use crate::test_support::log_app_view_with_changes;

    #[test]
    fn repeated_key_keeps_moving() {
        let mut state = AppState::new(log_app_view_with_changes(["aaa", "bbb", "ccc"]));

        send_key(&mut state, KeyCode::Char('j'), KeyEventKind::Press);
        send_key(&mut state, KeyCode::Char('j'), KeyEventKind::Repeat);

        let AppView::Log(log) = state.views.active() else {
            panic!("log view");
        };
        assert_eq!(log.selected_change_id(), Some("ccc"));
    }

    #[test]
    fn releasing_a_movement_key_does_not_move_again() {
        let mut state = AppState::new(log_app_view_with_changes(["aaa", "bbb", "ccc"]));

        send_key(&mut state, KeyCode::Char('j'), KeyEventKind::Press);
        send_key(&mut state, KeyCode::Char('j'), KeyEventKind::Release);

        let AppView::Log(log) = state.views.active() else {
            panic!("log view");
        };
        assert_eq!(log.selected_change_id(), Some("bbb"));
    }

    #[test]
    fn releasing_the_prompt_key_leaves_the_prompt_empty() {
        let mut state = AppState::new(log_app_view_with_changes(["aaa"]));

        send_key(&mut state, KeyCode::Char(':'), KeyEventKind::Press);
        send_key(&mut state, KeyCode::Char(':'), KeyEventKind::Release);

        assert_eq!(
            state.modes.active(),
            Some(&InputMode::JjCommand {
                input: String::new(),
                error: None,
            })
        );
    }

    #[test]
    fn releasing_escape_after_closing_a_prompt_does_not_quit() {
        let mut state = AppState::new(log_app_view_with_changes(["aaa"]));
        send_key(&mut state, KeyCode::Char(':'), KeyEventKind::Press);

        let press = send_key(&mut state, KeyCode::Esc, KeyEventKind::Press);
        let release = send_key(&mut state, KeyCode::Esc, KeyEventKind::Release);

        assert_eq!(press, DispatchResult::Continue);
        assert_eq!(release, DispatchResult::Continue);
        assert_eq!(state.modes.active(), None);
    }

    fn bookmark_state() -> AppState {
        let snapshot =
            BookmarkViewSnapshot::new(vec![BookmarkRow::new("feature", vec!["abc123".to_owned()])]);
        AppState::new(AppView::Bookmarks {
            view: BookmarkView::new(snapshot),
        })
    }

    /// Sends one key event through the same routing as the event loop.
    fn send_key(state: &mut AppState, code: KeyCode, kind: KeyEventKind) -> DispatchResult {
        let key = KeyEvent::new_with_kind(code, KeyModifiers::NONE, kind);
        with_default_sources(|sources| {
            crate::handle_key(state, sources, &JjDescribe::default(), None, key)
        })
    }

    fn press(state: &mut AppState, character: char) -> DispatchResult {
        send_key(state, KeyCode::Char(character), KeyEventKind::Press)
    }

    fn press_control(state: &mut AppState, character: char) -> DispatchResult {
        let key = KeyEvent::new(KeyCode::Char(character), KeyModifiers::CONTROL);
        with_default_sources(|sources| {
            crate::handle_key(state, sources, &JjDescribe::default(), None, key)
        })
    }

    fn escape(state: &mut AppState) -> DispatchResult {
        send_key(state, KeyCode::Esc, KeyEventKind::Press)
    }

    fn selected(state: &AppState) -> Option<&str> {
        match state.views.active() {
            AppView::Log(log) => log.selected_change_id(),
            _ => None,
        }
    }

    #[test]
    fn keys_without_a_use_do_nothing() {
        for view in [
            log_app_view_with_changes(["aaa"]),
            crate::test_support::diff_app_view("aaa"),
        ] {
            let mut state = AppState::new(view.clone());
            for character in [
                'x', 'm', 'u', 'R', 'S', 'F', 'P', 'L', 'H', 'W', 'B', 'C', 'O',
            ] {
                assert_eq!(press(&mut state, character), DispatchResult::Continue);
                assert_eq!(state.views.active(), &view, "{character}");
                assert_eq!(state.modes.active(), None, "{character}");
            }
        }
    }

    #[test]
    fn escape_steps_back_and_never_quits() {
        let mut state = AppState::new(log_app_view_with_changes(["aaa", "bbb"]));
        press(&mut state, ' ');
        press(&mut state, '/');
        press(&mut state, 'b');
        send_key(&mut state, KeyCode::Enter, KeyEventKind::Press);
        state.views.push(crate::test_support::diff_app_view("aaa"));

        assert_eq!(escape(&mut state), DispatchResult::Continue);
        assert_eq!(state.views.len(), 1);
        // The search goes before the marks, because it came after them.
        let marks = |state: &AppState| match state.views.active() {
            AppView::Log(log) => log.has_marks(),
            _ => false,
        };
        escape(&mut state);
        assert!(marks(&state));
        escape(&mut state);
        assert!(!marks(&state));
        for _ in 0..3 {
            assert_eq!(escape(&mut state), DispatchResult::Continue);
        }
    }

    #[test]
    fn q_closes_one_thing_at_a_time_and_quits_from_the_first_screen() {
        let mut state = bookmark_state();
        state.views.push(crate::test_support::diff_app_view("aaa"));
        press(&mut state, '?');

        assert_eq!(press(&mut state, 'q'), DispatchResult::Continue);
        assert_eq!(state.modes.active(), None);
        assert_eq!(press(&mut state, 'q'), DispatchResult::Continue);
        assert_eq!(state.views.len(), 1);
        assert_eq!(press(&mut state, 'q'), DispatchResult::Quit);
    }

    #[test]
    fn control_c_cancels_what_is_open_and_otherwise_quits() {
        let mut state = AppState::new(log_app_view_with_changes(["aaa"]));
        press(&mut state, ':');
        assert_eq!(press_control(&mut state, 'c'), DispatchResult::Continue);
        assert_eq!(state.modes.active(), None);

        send_key(&mut state, KeyCode::Enter, KeyEventKind::Press);
        press(&mut state, '/');
        assert_eq!(press_control(&mut state, 'c'), DispatchResult::Continue);
        assert!(state.reader.zoomed(state.views.active()));
        assert_eq!(press_control(&mut state, 'c'), DispatchResult::Quit);
    }

    #[test]
    fn a_menu_opens_by_key_and_does_the_row_that_is_chosen() {
        let mut state = AppState::new(log_app_view_with_changes(["aaa", "bbb"]));
        press(&mut state, 'G');
        assert_eq!(selected(&state), Some("bbb"));
        press(&mut state, 'g');
        press(&mut state, 'g');
        assert_eq!(selected(&state), Some("aaa"));
        assert_eq!(state.modes.active(), None);

        press(&mut state, 'a');
        press(&mut state, 'x');
        assert!(matches!(
            state.modes.active(),
            Some(InputMode::Menu {
                menu: Menu::Act,
                selected: 0,
                ..
            })
        ));
        send_key(&mut state, KeyCode::Enter, KeyEventKind::Press);
        assert!(matches!(
            state.modes.active(),
            Some(InputMode::DescribeMessage { .. })
        ));
    }

    #[test]
    fn a_menu_wraps_and_closes() {
        let mut state = AppState::new(log_app_view_with_changes(["aaa"]));
        for close in [KeyCode::Esc, KeyCode::Char('q'), KeyCode::Backspace] {
            press(&mut state, 'v');
            press(&mut state, 'k');
            let rows = menu_rows(Menu::View, BindingContext::Log).len();
            assert!(matches!(
                state.modes.active(),
                Some(InputMode::Menu { selected, .. }) if *selected == rows - 1
            ));
            send_key(&mut state, close, KeyEventKind::Press);
            assert_eq!(state.modes.active(), None);
        }
    }

    #[test]
    fn undo_asks_first_on_every_screen_that_offers_it() {
        for view in [
            log_app_view_with_changes(["aaa"]),
            bookmark_state().views.active().clone(),
            AppView::Workspaces {
                view: crate::test_support::workspace_app_view(),
            },
        ] {
            let mut state = AppState::new(view);
            press(&mut state, 'a');
            press(&mut state, 'u');
            assert!(matches!(
                state.modes.active(),
                Some(InputMode::CommandPreview { .. })
            ));
            assert_eq!(state.history.records().count(), 0);
        }
    }

    #[test]
    fn a_full_screen_change_has_help_and_the_same_menus() {
        let mut state = AppState::new(log_app_view_with_changes(["aaa", "bbb"]));
        send_key(&mut state, KeyCode::Enter, KeyEventKind::Press);

        press(&mut state, '?');
        assert_eq!(
            state.modes.active(),
            Some(&InputMode::Help {
                context: BindingContext::Change,
                offset: 0,
            })
        );
        press(&mut state, 'q');
        press(&mut state, 'a');
        press(&mut state, 'd');
        assert!(matches!(
            state.modes.active(),
            Some(InputMode::DescribeMessage { .. })
        ));
        escape(&mut state);
        assert!(state.reader.zoomed(state.views.active()));

        press(&mut state, 'J');
        assert_eq!(selected(&state), Some("bbb"));
        press(&mut state, 'q');
        assert!(!state.reader.zoomed(state.views.active()));
        assert_eq!(state.views.len(), 1);
    }

    #[test]
    fn help_scrolls_and_closes() {
        let mut state = AppState::new(log_app_view_with_changes(["aaa"]));
        press(&mut state, '?');
        press(&mut state, 'G');
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(60, 20)).expect("terminal");
        terminal
            .draw(|frame| crate::rendering::render_app(frame, &mut state))
            .expect("help");
        let Some(InputMode::Help { offset, .. }) = state.modes.active() else {
            panic!("expected help");
        };
        let last = *offset;
        assert!((1..200).contains(&last), "{last}");
        press(&mut state, 'k');
        assert!(matches!(
            state.modes.active(),
            Some(InputMode::Help { offset, .. }) if *offset == last - 1
        ));
        press(&mut state, '?');
        assert_eq!(state.modes.active(), None);
    }

    #[test]
    fn slash_finds_a_change_in_the_log() {
        let mut state = AppState::new(log_app_view_with_changes(["aaa", "bbb", "abb"]));
        for character in ['/', 'x', 'b'] {
            press(&mut state, character);
        }
        press_control(&mut state, 'u');
        press(&mut state, 'b');
        send_key(&mut state, KeyCode::Enter, KeyEventKind::Press);
        assert_eq!(selected(&state), Some("bbb"));
        press(&mut state, 'n');
        assert_eq!(selected(&state), Some("abb"));
        press(&mut state, 'N');
        assert_eq!(selected(&state), Some("bbb"));
    }

    #[test]
    fn a_diff_offers_its_formats_from_the_one_in_use() {
        let mut state = AppState::new(crate::test_support::diff_app_view("aaa"));
        press(&mut state, 'v');
        press(&mut state, 'k');
        assert_eq!(
            state.modes.active(),
            Some(&InputMode::DiffFormats {
                selected: crate::menus::DIFF_FORMATS.len() - 1,
            })
        );
        press(&mut state, 'q');
        assert_eq!(state.modes.active(), None);
    }

    fn with_default_sources<T>(run: impl FnOnce(&mut AppSources<'_>) -> T) -> T {
        let mut log = JjLog::default();
        let diff = JjDiff::default();
        let evolog = JjEvolog::default();
        let show = JjShow::default();
        let status = JjStatus::default();
        let abandon = JjAbandon::default();
        let new_change = JjNew::default();
        let edit = JjEdit::default();
        let squash = JjSquash::default();
        let restore = JjRestore::default();
        let rebase = jk_cli::JjRebase::default();
        let operation = JjOperation::default();
        let recovery = JjRecovery::default();
        let workspaces = JjWorkspaces::default();
        let mut sources = AppSources {
            log: &mut log,
            diff: &diff,
            evolog: &evolog,
            show: &show,
            status: &status,
            abandon: &abandon,
            new_change: &new_change,
            edit: &edit,
            squash: &squash,
            restore: &restore,
            rebase: &rebase,
            operation: &operation,
            recovery: &recovery,
            workspaces: &workspaces,
            bookmarks: &JjBookmarks::default(),
            remotes: &JjGitRemote::default(),
        };

        run(&mut sources)
    }
}
