use std::time::{Duration, Instant};

use jk_cli::{
    DiffQuery, EvologQuery, JjLog, LogTemplateSelection, OperationQuery, ShowQuery, StatusQuery,
    WorkspaceInspectionQuery,
};
use jk_core::CommandHistory;
use jk_tui::bookmark_view::BookmarkView;
use jk_tui::command_discovery::{BindingContext, Menu, MenuAction};
use jk_tui::command_history_view::CommandHistoryView;
use jk_tui::diff_view::DiffView;
use jk_tui::log_view::LogView;
use jk_tui::operation_log_view::OperationLogView;
use jk_tui::rendered_view::RenderedView;
use jk_tui::workspaces_view::WorkspacesView;

use crate::mutation_preview::PendingCommandPreview;
use crate::refresh_runner::LogRefreshRunner;

const TOAST_DURATION: Duration = Duration::from_secs(3);

#[derive(Debug)]
struct Toast {
    message: String,
    expires_at: Instant,
}

/// Active top-level application view.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AppView {
    Bookmarks {
        view: BookmarkView,
    },
    Log(LogView),
    Diff {
        view: DiffView,
        query: DiffQuery,
    },
    Show {
        view: RenderedView,
        query: ShowQuery,
    },
    Evolog {
        view: RenderedView,
        query: EvologQuery,
    },
    Status {
        view: RenderedView,
        query: StatusQuery,
    },
    Workspaces {
        view: WorkspacesView,
    },
    CommandHistory {
        view: CommandHistoryView,
    },
    CommandHistoryDetails {
        view: RenderedView,
    },
    CommandOutput {
        view: RenderedView,
        input: String,
        kind: CommandInputKind,
    },
    OperationLog {
        view: OperationLogView,
    },
    OperationShow {
        view: RenderedView,
        query: OperationQuery,
    },
    OperationDiff {
        view: RenderedView,
        query: OperationQuery,
    },
    WorkspaceStatus {
        view: RenderedView,
        query: WorkspaceInspectionQuery,
    },
    WorkspaceLog {
        view: RenderedView,
        query: WorkspaceInspectionQuery,
    },
    WorkspaceDiff {
        view: RenderedView,
        query: WorkspaceInspectionQuery,
    },
}

impl AppView {
    /// The view of rendered text, for the screens that are one.
    pub(crate) fn rendered_mut(&mut self) -> Option<&mut RenderedView> {
        match self {
            Self::Show { view, .. }
            | Self::Evolog { view, .. }
            | Self::Status { view, .. }
            | Self::CommandHistoryDetails { view }
            | Self::CommandOutput { view, .. }
            | Self::OperationShow { view, .. }
            | Self::OperationDiff { view, .. }
            | Self::WorkspaceStatus { view, .. }
            | Self::WorkspaceLog { view, .. }
            | Self::WorkspaceDiff { view, .. } => Some(view),
            Self::Bookmarks { .. }
            | Self::Log(_)
            | Self::Diff { .. }
            | Self::Workspaces { .. }
            | Self::CommandHistory { .. }
            | Self::OperationLog { .. } => None,
        }
    }
}

/// Application state owned by the terminal loop.
#[derive(Debug)]
pub struct AppState {
    pub(crate) views: ViewStack,
    pub(crate) modes: ModeStack,
    pub(crate) history: CommandHistory,
    pub(crate) refreshes: LogRefreshRunner,
    pub(crate) reader: crate::reader::Reader,
    pub(crate) forecaster: crate::forecast::Forecaster,
    /// The source of each log that another covers, with how many views were open under the other.
    covered_log_sources: Vec<(usize, JjLog)>,
    toast: Option<Toast>,
}

impl AppState {
    #[cfg(test)]
    pub(crate) fn new(root: AppView) -> Self {
        Self::with_history(root, CommandHistory::default())
    }

    pub(crate) fn with_history(root: AppView, history: CommandHistory) -> Self {
        Self {
            views: ViewStack::new(root),
            modes: ModeStack::default(),
            history,
            refreshes: LogRefreshRunner::default(),
            reader: crate::reader::Reader::default(),
            forecaster: crate::forecast::Forecaster::default(),
            covered_log_sources: Vec::new(),
            toast: None,
        }
    }

    #[cfg(test)]
    pub(crate) const fn command_history(&self) -> &CommandHistory {
        &self.history
    }

    /// Asks what the command being composed would do. Call when input rests.
    pub(crate) fn ask_forecast(&mut self, source: &JjLog) {
        // Without tints a review follows instead, and it shows no forecast.
        if !jk_tui::surface::has_tints() {
            return;
        }
        let question = match self.modes.active() {
            Some(InputMode::RebaseDestination { pending }) => pending.question(),
            Some(InputMode::SquashDestination { pending }) => pending.question(),
            Some(InputMode::Recovery { pending }) => Some(pending.question()),
            Some(InputMode::AbandonConfirmation { pending, dialog }) => {
                self.views.current_log_mut().and_then(|log| {
                    Some(crate::forecast::Question {
                        spec: pending.preview.spec.clone(),
                        sources: vec![
                            crate::choosing::change_of(log, dialog.revision())
                                .or_else(|| log.selected_change_id().map(ToOwned::to_owned))?,
                        ],
                        kind: crate::forecast::Kind::Remove,
                    })
                })
            }
            _ => {
                self.forecaster.clear();
                return;
            }
        };
        if let (Some(log), Some(question)) = (self.views.current_log_mut(), question) {
            self.forecaster.ask(question, &*log, source);
        }
    }

    /// Keeps the source of the log so far. Call before pushing a log that has its own; closing that
    /// log gives this one back.
    pub(crate) fn push_log_source(&mut self, source: JjLog) {
        self.covered_log_sources.push((self.views.len(), source));
    }

    /// Closes the active view, and gives back the log source it replaced if it had its own. Returns
    /// whether there was another view to go back to.
    pub(crate) fn close_view(&mut self, source: &mut JjLog) -> bool {
        if !self.views.pop() {
            return false;
        }
        if let Some((_, covered)) = self
            .covered_log_sources
            .pop_if(|(depth, _)| *depth == self.views.len())
        {
            *source = covered;
        }
        true
    }

    /// Retires background work before an arbitrary command may change repository state.
    pub(crate) fn cancel_log_refresh(&mut self) {
        self.refreshes.cancel_active();
        if let Some(log) = self.views.current_log_mut() {
            log.clear_loading();
        }
    }

    /// Closes a log that was opened from another, such as from a `~` in it.
    pub(crate) fn pop_log_drill(&mut self, source: &mut JjLog) -> bool {
        self.views.active_is_log_with_log_parent() && self.close_view(source)
    }

    /// Shows a short-lived completion notice without changing the active view's persistent chrome.
    pub(crate) fn show_toast(&mut self, message: impl Into<String>) {
        self.show_toast_until(message, Instant::now() + TOAST_DURATION);
    }

    /// Returns the active completion notice, removing it when it has expired.
    pub(crate) fn toast_message(&mut self) -> Option<&str> {
        self.toast_message_at(Instant::now())
    }

    /// Returns how long the terminal loop should wait before redrawing to remove the toast.
    pub(crate) fn toast_timeout(&self) -> Option<Duration> {
        self.toast
            .as_ref()
            .map(|toast| toast.expires_at.saturating_duration_since(Instant::now()))
    }

    /// Requests one redraw when a toast expires, not on every background-refresh poll.
    pub(crate) fn toast_redraw_due(&self) -> bool {
        self.toast_redraw_due_at(Instant::now())
    }

    fn show_toast_until(&mut self, message: impl Into<String>, expires_at: Instant) {
        self.toast = Some(Toast {
            message: message.into(),
            expires_at,
        });
    }

    fn toast_message_at(&mut self, now: Instant) -> Option<&str> {
        if self.toast_redraw_due_at(now) {
            self.toast = None;
        }
        self.toast.as_ref().map(|toast| toast.message.as_str())
    }

    fn toast_redraw_due_at(&self, now: Instant) -> bool {
        self.toast
            .as_ref()
            .is_some_and(|toast| toast.expires_at <= now)
    }
}

/// Non-empty stack of top-level views.
#[derive(Debug)]
pub struct ViewStack {
    views: Vec<AppView>,
}

impl ViewStack {
    pub(crate) fn new(root: AppView) -> Self {
        Self { views: vec![root] }
    }

    pub(crate) fn active(&self) -> &AppView {
        match self.views.last() {
            Some(view) => view,
            None => panic!("view stack always keeps one root view"),
        }
    }

    pub(crate) fn active_mut(&mut self) -> &mut AppView {
        match self.views.last_mut() {
            Some(view) => view,
            None => panic!("view stack always keeps one root view"),
        }
    }

    pub(crate) fn push(&mut self, view: AppView) {
        self.views.push(view);
    }

    /// Returns the latest log even while an inspection view is above it.
    pub(crate) fn current_log_mut(&mut self) -> Option<&mut LogView> {
        self.views.iter_mut().rev().find_map(|view| match view {
            AppView::Log(log) => Some(log),
            _ => None,
        })
    }

    /// Whether the active view was opened from another.
    pub(crate) const fn has_parent(&self) -> bool {
        self.views.len() > 1
    }

    pub(crate) fn pop(&mut self) -> bool {
        if self.views.len() == 1 {
            return false;
        }

        self.views.pop();
        true
    }

    fn active_is_log_with_log_parent(&self) -> bool {
        if self.views.len() < 2 {
            return false;
        }
        matches!(self.views.last(), Some(AppView::Log(_)))
            && matches!(
                self.views.get(self.views.len().saturating_sub(2)),
                Some(AppView::Log(_))
            )
    }

    pub(crate) const fn len(&self) -> usize {
        self.views.len()
    }
}

/// Stack of transient prompt-like modes.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ModeStack {
    modes: Vec<InputMode>,
}

impl ModeStack {
    pub(crate) fn active(&self) -> Option<&InputMode> {
        self.modes.last()
    }

    pub(crate) fn active_mut(&mut self) -> Option<&mut InputMode> {
        self.modes.last_mut()
    }

    pub(crate) fn push(&mut self, mode: InputMode) {
        self.modes.push(mode);
    }

    /// Whether keys are text for the active mode.
    pub(crate) fn is_typing(&self) -> bool {
        match self.active() {
            Some(
                InputMode::JjCommand { .. }
                | InputMode::ExternalCommand { .. }
                | InputMode::Search { .. }
                | InputMode::BookmarkMutation { .. }
                | InputMode::DescribeMessage { .. },
            ) => true,
            Some(InputMode::RebaseDestination { pending }) => pending.is_typing(),
            Some(InputMode::SquashDestination { pending }) => pending.is_typing(),
            Some(InputMode::WorkspaceLifecycle { dialog }) => dialog.is_typing(),
            Some(InputMode::RunOptions { dialog }) => dialog.is_typing(),
            _ => false,
        }
    }

    pub(crate) fn pop(&mut self) -> Option<InputMode> {
        self.modes.pop()
    }
}

/// Transient input modes owned by the terminal loop.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum InputMode {
    RebaseDestination {
        pending: crate::rebase::PendingRebase,
    },
    SquashDestination {
        pending: Box<crate::squash::PendingSquash>,
    },
    Recovery {
        pending: Box<crate::recovery::PendingRecovery>,
    },
    /// A menu whose rows do something.
    Menu {
        menu: Menu,
        context: BindingContext,
        selected: usize,
    },
    /// The formats of jj's own diff.
    DiffFormats {
        selected: usize,
    },
    DiffFileList {
        selected: usize,
    },
    /// Text to find on the active screen.
    Search {
        query: String,
    },
    Help {
        context: BindingContext,
        /// The first row shown. Drawing keeps it in range.
        offset: usize,
    },
    DescribeMessage {
        rev: String,
        message: crate::description_editor::DescriptionEditor,
    },
    BookmarkMutation {
        kind: BookmarkMutationKind,
        name: String,
        revision: String,
        field: BookmarkMutationField,
        error: Option<String>,
    },
    RemotePicker {
        names: Vec<String>,
        selected: usize,
        bookmark: Option<String>,
    },
    AbandonConfirmation {
        pending: PendingCommandPreview,
        dialog: Box<crate::abandon_confirmation::AbandonConfirmation>,
    },
    CommandPreview {
        pending: PendingCommandPreview,
    },
    RunOptions {
        dialog: Box<crate::run_options::RunOptionsDialog>,
    },
    WorkspaceLifecycle {
        dialog: Box<crate::workspace_lifecycle::WorkspaceLifecycleDialog>,
    },
    JjCommand {
        input: String,
        error: Option<String>,
    },
    ExternalCommand {
        input: String,
        error: Option<String>,
    },
    LogTemplate {
        options: Vec<LogTemplateSelection>,
        selected: usize,
    },
}

/// Which direct-command prompt owns a captured command output view.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommandInputKind {
    Jj,
    External,
}

/// Bookmark mutation prompt kind.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BookmarkMutationKind {
    Create,
    Move,
}

/// Field edited by the bookmark mutation prompt.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BookmarkMutationField {
    Name,
    Revision,
}

/// Whether an input-mode handler consumed a key event.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InputModeResult {
    Handled,
    Unhandled,
    Action(MenuAction),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{diff_app_view, log_app_view};

    #[test]
    fn closing_a_log_gives_back_the_source_of_the_one_it_covered() {
        let first = JjLog::default();
        let mut state = AppState::new(log_app_view("aaa"));
        state.views.push(diff_app_view("aaa"));
        // A log over the diff, and another diff over that.
        state.push_log_source(first.clone());
        state.views.push(log_app_view("bbb"));
        state.views.push(diff_app_view("bbb"));
        let typed = JjLog::default().with_revset("bbb");
        let mut source = typed.clone();

        assert!(state.close_view(&mut source));
        assert_eq!(source, typed);

        assert!(state.close_view(&mut source));
        assert_eq!(source, first);
        assert_eq!(state.views.active(), &diff_app_view("aaa"));

        assert!(state.close_view(&mut source));
        assert!(!state.close_view(&mut source));
        assert_eq!(source, first);
    }

    #[test]
    fn toast_expires_at_its_deadline() {
        let mut state = AppState::new(AppView::Log(LogView::default()));
        let now = Instant::now();
        state.show_toast_until("Created new change", now + TOAST_DURATION);

        assert_eq!(state.toast_message_at(now), Some("Created new change"));
        assert_eq!(state.toast_message_at(now + TOAST_DURATION), None);
    }

    #[test]
    fn refresh_polling_redraws_a_toast_only_when_it_expires() {
        let mut state = AppState::new(AppView::Log(LogView::default()));
        let now = Instant::now();
        state.show_toast_until("Rebased revisions · a u undo", now + TOAST_DURATION);

        // Frequent refresh polling must leave the terminal idle between the first toast draw and
        // its removal. Otherwise terminal recorders cannot observe the message between redraws.
        let mut redraws = Vec::new();
        for tick in 1..=80 {
            let elapsed = Duration::from_millis(tick * 50);
            if state.toast_redraw_due_at(now + elapsed) {
                redraws.push(elapsed);
                assert_eq!(state.toast_message_at(now + elapsed), None);
            } else if elapsed < TOAST_DURATION {
                assert_eq!(
                    state.toast_message_at(now + elapsed),
                    Some("Rebased revisions · a u undo")
                );
            }
        }

        assert_eq!(redraws, [TOAST_DURATION]);
        assert!(state.toast_timeout().is_none());
    }
}
