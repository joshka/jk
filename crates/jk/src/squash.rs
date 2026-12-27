use std::collections::{HashMap, HashSet};
use std::fmt;

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind};
use jk_cli::{JjSquash, SquashMessage, SquashQuery};
use jk_tui::log_view::{LogView, Part};
use jk_tui::surface::Hue;
use ratatui::Frame;
use ratatui::prelude::Line;

use crate::choosing::{
    Picker, change_of, choices_line, command_line, label, named_line, nothing_matches, render_panel,
};
use crate::forecast::{Forecaster, Kind, Question, result_lines};
use crate::mutation_preview::PendingCommandPreview;
use crate::state::{AppState, AppView, InputMode};

/// Resolves the current log selection and opens a squash confirmation preview.
pub fn open_squash_preview(state: &mut AppState, squash_source: &JjSquash) {
    let AppView::Log(log) = state.views.active_mut() else {
        return;
    };
    if jk_tui::surface::has_tints() {
        match PendingSquash::from_log(log, squash_source.clone()) {
            Ok(pending) => state.modes.push(InputMode::SquashDestination {
                pending: Box::new(pending),
            }),
            Err(error) => log.show_error(error),
        }
        return;
    }
    let selection = match SquashSelection::from_log(log) {
        Ok(selection) => selection,
        Err(error) => {
            log.show_error(error.to_string());
            return;
        }
    };
    let preview = squash_source.spec_for(&selection.query()).command_preview();
    state.modes.push(InputMode::CommandPreview {
        pending: PendingCommandPreview::squash(preview, &selection),
    });
}

/// A squash whose destination is being chosen in the graph.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PendingSquash {
    command_source: JjSquash,
    sources: Vec<SquashRevision>,
    /// The description of every visible change, by commit.
    descriptions: HashMap<String, String>,
    combine: bool,
    picker: Picker,
}

impl PendingSquash {
    /// Whether keys are text for a search.
    pub const fn is_typing(&self) -> bool {
        self.picker.searching
    }

    /// The marked changes are the sources, or else the selected one. The destination starts at the
    /// first source's parent, which is where a plain `jj squash` puts it.
    fn from_log(log: &LogView, command_source: JjSquash) -> Result<Self, String> {
        let selected = log
            .selected_change_id()
            .ok_or("Select a change to squash.")?
            .to_owned();
        let marked = log.marked_change_ids().to_vec();
        let changes = if marked.is_empty() {
            vec![selected.clone()]
        } else {
            marked.clone()
        };
        let sources = changes
            .iter()
            .map(|change| {
                log.commit_id_for_change_id(change)
                    .map(|commit| SquashRevision::new(change, commit))
                    .ok_or_else(|| format!("{change} is no longer visible; refresh and reselect."))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let commits = sources
            .iter()
            .map(|source| source.commit_id.clone())
            .collect::<Vec<_>>();
        let parent = log
            .entries()
            .iter()
            .filter(|entry| commits.iter().any(|commit| commit == entry.commit_id()))
            .flat_map(|entry| entry.parents())
            .find(|parent| !commits.contains(parent))
            .cloned();
        let start = if changes.contains(&selected) {
            parent
        } else {
            log.selected_commit_id().map(ToOwned::to_owned)
        };
        let picker = Picker::new(log, &commits, start.as_deref());
        if picker.choices.is_empty() {
            return Err("There is no other visible change to squash into.".to_owned());
        }
        Ok(Self {
            command_source,
            sources,
            descriptions: log
                .entries()
                .iter()
                .map(|entry| {
                    let text = entry.description().trim_end().to_owned();
                    (entry.commit_id().to_owned(), text)
                })
                .collect(),
            combine: false,
            picker,
        })
    }

    /// Every description involved, with the destination's first.
    fn messages(&self, destination: &str) -> Vec<&str> {
        std::iter::once(destination)
            .chain(self.sources.iter().map(|source| source.commit_id.as_str()))
            .filter_map(|commit| self.descriptions.get(commit))
            .map(String::as_str)
            .filter(|text| !text.is_empty())
            .collect()
    }

    /// Whether there is a choice of description. If only one change has any, jj uses that.
    fn has_message_choice(&self, destination: &str) -> bool {
        self.messages(destination).len() > 1
    }

    fn query(&self) -> Option<SquashQuery> {
        let destination = self.picker.chosen()?;
        let message = if !self.has_message_choice(&destination) {
            SquashMessage::Only
        } else if self.combine {
            SquashMessage::Text(self.messages(&destination).join("\n\n"))
        } else {
            SquashMessage::Destination
        };
        let sources = self.sources.iter().map(|source| source.commit_id.clone());
        Some(SquashQuery::new(sources, destination).with_message(message))
    }

    pub fn question(&self) -> Option<Question> {
        Some(Question {
            spec: self.command_source.spec_for(&self.query()?),
            sources: self
                .sources
                .iter()
                .map(|source| source.change_id.clone())
                .collect(),
            kind: Kind::Fold,
        })
    }

    pub fn render(&self, frame: &mut Frame<'_>, log: &LogView, forecaster: &Forecaster) {
        let destination = self.picker.chosen();
        let target = destination
            .as_deref()
            .and_then(|commit| change_of(log, commit));
        let candidate = target.as_deref().map(|change| (change, "into this"));
        let latest = forecaster.latest(self.question().as_ref());
        if let Some((Ok(forecast), true)) = latest {
            forecast
                .log
                .render_choosing(frame, &forecast.parts, candidate);
        } else {
            let parts = self
                .sources
                .iter()
                .map(|source| Part::new(&source.change_id, "squash", Hue::Magenta))
                .collect::<Vec<_>>();
            log.render_choosing(frame, &parts, candidate);
        }

        let mut lines = self
            .sources
            .iter()
            .map(|source| named_line(log, "Squash", &source.commit_id))
            .collect::<Vec<_>>();
        if let Some(destination) = &destination {
            lines.push(named_line(log, "into", destination));
            lines.push(Line::default());
            let choice = self.has_message_choice(destination);
            if choice {
                lines.push(choices_line(
                    "Message",
                    &[("u", "keep the destination's"), ("b", "combine them")],
                    usize::from(self.combine),
                ));
                lines.push(Line::default());
            }
            let mut command = String::from("jj squash");
            for source in &self.sources {
                command.push_str(&format!(" --from {}", label(log, &source.commit_id).0));
            }
            command.push_str(&format!(" --into {}", label(log, destination).0));
            command.push_str(match (choice, self.combine) {
                (false, _) => "",
                (true, false) => " -u",
                (true, true) => " -m …",
            });
            lines.push(command_line(command));
        } else {
            lines.push(nothing_matches());
        }
        lines.extend(result_lines(latest));
        lines.extend(self.picker.search_line());
        render_panel(
            frame,
            "Squash",
            lines,
            &[
                ("j/k", "destination"),
                ("/", "find"),
                ("f", "flags"),
                ("enter", "squash"),
                ("esc", "cancel"),
            ],
        );
    }
}

/// Handles a key. `Enter` turns the question into a command that is ready to run.
pub fn handle_input(state: &mut AppState, key: KeyEvent) {
    let Some(InputMode::SquashDestination { pending }) = state.modes.active_mut() else {
        return;
    };
    if pending.picker.input(key) {
        return;
    }
    match key.code {
        // The search was opened last, so it closes first.
        KeyCode::Esc if pending.picker.clear_search() => {}
        KeyCode::Esc | KeyCode::Char('q') => {
            state.modes.pop();
        }
        KeyCode::Char('u') => pending.combine = false,
        KeyCode::Char('b') => pending.combine = true,
        // `f` reviews the command instead, which is where its flags are.
        KeyCode::Enter | KeyCode::Char('f') if key.kind == KeyEventKind::Press => {
            let question = pending.question();
            // jj already refused this one, and the panel says why.
            if key.code == KeyCode::Enter
                && let Some((Err(_), true)) = state.forecaster.latest(question.as_ref())
            {
                return;
            }
            let pending = pending.clone();
            let (Some(query), Some(log)) = (pending.query(), state.views.current_log_mut()) else {
                return;
            };
            let Some(change) = change_of(log, query.destination()) else {
                return;
            };
            let destination = SquashRevision::new(change, query.destination());
            let Ok(selection) = SquashSelection::resolve(pending.sources.clone(), destination)
            else {
                return;
            };
            let preview = pending.command_source.spec_for(&query).command_preview();
            state.modes.pop();
            state.modes.push(InputMode::CommandPreview {
                pending: PendingCommandPreview::squash(preview, &selection),
            });
        }
        _ => {}
    }
}

/// One exact revision participating in a squash selection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SquashRevision {
    pub(crate) change_id: String,
    pub(crate) commit_id: String,
}

impl SquashRevision {
    fn new(change_id: impl Into<String>, commit_id: impl Into<String>) -> Self {
        Self {
            change_id: change_id.into(),
            commit_id: commit_id.into(),
        }
    }
}

/// Resolved, unambiguous source and destination roles for a whole-change squash.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SquashSelection {
    sources: Vec<SquashRevision>,
    destination: SquashRevision,
}

impl SquashSelection {
    /// Resolves the cursor as destination and ordered marks as sources.
    pub fn from_log(log: &LogView) -> Result<Self, SquashSelectionError> {
        let destination_change_id = log
            .selected_change_id()
            .ok_or(SquashSelectionError::NoDestination)?;
        let destination_commit_id = log
            .selected_commit_id()
            .ok_or(SquashSelectionError::NoDestination)?;
        let destination = SquashRevision::new(destination_change_id, destination_commit_id);

        if log.marked_change_ids().is_empty() {
            return Err(SquashSelectionError::NoSources);
        }

        let mut sources = Vec::with_capacity(log.marked_change_ids().len());
        for change_id in log.marked_change_ids() {
            let commit_id = log.commit_id_for_change_id(change_id).ok_or_else(|| {
                SquashSelectionError::StaleSource {
                    change_id: change_id.clone(),
                }
            })?;
            sources.push(SquashRevision::new(change_id, commit_id));
        }

        Self::resolve(sources, destination)
    }

    fn resolve(
        sources: Vec<SquashRevision>,
        destination: SquashRevision,
    ) -> Result<Self, SquashSelectionError> {
        if sources.is_empty() {
            return Err(SquashSelectionError::NoSources);
        }

        let mut seen = HashSet::with_capacity(sources.len());
        for source in &sources {
            if source.commit_id == destination.commit_id
                || source.change_id == destination.change_id
            {
                return Err(SquashSelectionError::DestinationIsSource);
            }
            if !seen.insert(source.commit_id.as_str()) {
                return Err(SquashSelectionError::DuplicateSource);
            }
        }

        Ok(Self {
            sources,
            destination,
        })
    }

    /// Builds the exact whole-change command query.
    pub fn query(&self) -> SquashQuery {
        SquashQuery::new(
            self.sources.iter().map(|source| source.commit_id.clone()),
            self.destination.commit_id.clone(),
        )
    }

    /// Returns stable context to restore after the source changes disappear.
    pub fn destination_change_id(&self) -> &str {
        &self.destination.change_id
    }

    /// Returns explicit role and scope lines for the confirmation preview.
    pub fn preview_details(&self) -> Vec<String> {
        let mut details = self
            .sources
            .iter()
            .enumerate()
            .map(|(index, source)| format!("Source {}: {}", index + 1, source.commit_id))
            .collect::<Vec<_>>();
        details.push(format!("Destination: {}", self.destination.commit_id));
        details.push("Scope: whole changes".to_owned());
        details.push("Message: keep destination description".to_owned());
        details
    }
}

/// Why the current log selection cannot produce a safe squash command.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SquashSelectionError {
    NoDestination,
    NoSources,
    StaleSource { change_id: String },
    DestinationIsSource,
    DuplicateSource,
}

impl fmt::Display for SquashSelectionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoDestination => formatter.write_str("Select a destination revision"),
            Self::NoSources => formatter.write_str(
                "Mark at least one source revision; the cursor is the squash destination",
            ),
            Self::StaleSource { change_id } => {
                write!(
                    formatter,
                    "Marked source {change_id} is no longer visible; refresh and reselect"
                )
            }
            Self::DestinationIsSource => formatter.write_str(
                "The destination is also marked as a source; move the cursor or clear that mark",
            ),
            Self::DuplicateSource => {
                formatter.write_str("A squash source is selected more than once")
            }
        }
    }
}

impl std::error::Error for SquashSelectionError {}

#[cfg(test)]
mod tests {
    use crossterm::event::KeyModifiers;
    use jk_core::{LogEntry, LogSnapshot, SourceAction};
    use jk_tui::log_view::LogAction;

    use super::*;
    use crate::test_support::{SequencedRunner, output};

    fn revision(change: &str, commit: &str) -> SquashRevision {
        SquashRevision::new(change, commit)
    }

    #[test]
    fn ordered_sources_and_cursor_destination_resolve_to_full_commit_ids() {
        let selection = SquashSelection::resolve(
            vec![
                revision("source-a", "aaaaaaaaaaaaaaaa"),
                revision("source-b", "bbbbbbbbbbbbbbbb"),
            ],
            revision("destination", "dddddddddddddddd"),
        )
        .expect("distinct sources and destination should resolve");

        assert_eq!(
            selection.query().sources(),
            ["aaaaaaaaaaaaaaaa", "bbbbbbbbbbbbbbbb"]
        );
        assert_eq!(selection.query().destination(), "dddddddddddddddd");
        assert_eq!(selection.destination_change_id(), "destination");
    }

    #[test]
    fn missing_sources_are_rejected() {
        assert_eq!(
            SquashSelection::resolve(vec![], revision("destination", "dddd")),
            Err(SquashSelectionError::NoSources)
        );
    }

    #[test]
    fn marked_destination_is_rejected() {
        assert_eq!(
            SquashSelection::resolve(
                vec![revision("destination", "dddd")],
                revision("destination", "dddd"),
            ),
            Err(SquashSelectionError::DestinationIsSource)
        );
    }

    #[test]
    fn duplicate_source_commits_are_rejected() {
        assert_eq!(
            SquashSelection::resolve(
                vec![revision("a", "same"), revision("b", "same")],
                revision("destination", "dest"),
            ),
            Err(SquashSelectionError::DuplicateSource)
        );
    }

    #[test]
    fn preview_details_name_roles_and_scope() {
        let selection = SquashSelection::resolve(
            vec![revision("source", "aaaaaaaa")],
            revision("destination", "dddddddd"),
        )
        .expect("distinct source and destination should resolve");

        assert_eq!(
            selection.preview_details(),
            [
                "Source 1: aaaaaaaa",
                "Destination: dddddddd",
                "Scope: whole changes",
                "Message: keep destination description",
            ]
        );
    }

    /// Three changes in a line. The middle one has no description.
    fn stack() -> LogView {
        let entry = |line, change: &str, commit: &str, text: &str, parent: &str| {
            LogEntry::new(change, commit, text)
                .with_parents(vec![parent.to_owned()])
                .with_rendered_line(line)
        };
        LogView::new(LogSnapshot::new(
            "@  top\n○  middle\n○  bottom\n",
            vec![
                entry(0, "top", "aaaa", "Add retries", "bbbb"),
                entry(1, "middle", "bbbb", "", "cccc"),
                entry(2, "bottom", "cccc", "Add a queue", "0000"),
            ],
        ))
    }

    fn command(pending: &PendingSquash) -> String {
        let question = pending.question().expect("a destination");
        let argv = question.spec.argv().iter();
        argv.map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn the_selected_change_goes_into_its_parent_unless_told_otherwise() {
        let mut pending = PendingSquash::from_log(&stack(), JjSquash::default()).expect("a squash");
        // Only one of them has a description, so jj has nothing to ask.
        assert_eq!(command(&pending), "squash --from aaaa --into bbbb");

        pending
            .picker
            .input(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE));
        assert_eq!(
            command(&pending),
            "squash --from aaaa --into cccc --use-destination-message"
        );
        pending.combine = true;
        assert_eq!(
            command(&pending),
            "squash --from aaaa --into cccc --message Add a queue\n\nAdd retries"
        );
    }

    #[test]
    fn marked_changes_go_into_the_selected_one() {
        let mut log = stack();
        let _ = log.apply(LogAction::ToggleMark);
        let _ = log.apply(LogAction::Next);
        let _ = log.apply(LogAction::ToggleMark);
        let _ = log.apply(LogAction::Next);
        let pending = PendingSquash::from_log(&log, JjSquash::default()).expect("a squash");
        assert_eq!(
            command(&pending),
            "squash --from aaaa --from bbbb --into cccc --use-destination-message"
        );
    }

    #[test]
    fn enter_runs_a_squash_unless_jj_refused_it() {
        let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        let mut state = AppState::new(AppView::Log(stack()));
        let pending = PendingSquash::from_log(&stack(), JjSquash::default()).expect("a squash");
        let question = pending.question().expect("a destination");
        state.modes.push(InputMode::SquashDestination {
            pending: Box::new(pending),
        });

        let refused = Err("Commit cccc is immutable".to_owned());
        state.forecaster.answer(question, refused);
        handle_input(&mut state, enter);
        assert!(matches!(
            state.modes.active(),
            Some(InputMode::SquashDestination { .. })
        ));

        state.forecaster.clear();
        handle_input(&mut state, enter);
        let Some(InputMode::CommandPreview { pending }) = state.modes.active() else {
            panic!("expected the command");
        };
        assert_eq!(pending.source_action, SourceAction::SquashRevision);
    }

    #[test]
    fn log_selection_opens_role_labeled_confirmation_with_exact_command() {
        let mut state = marked_source_and_destination_state();

        open_squash_preview(&mut state, &JjSquash::default());

        let Some(InputMode::CommandPreview { pending }) = state.modes.active() else {
            panic!("expected squash confirmation");
        };
        assert_eq!(pending.source_action, SourceAction::SquashRevision);
        assert_eq!(pending.source_key, "a s");
        assert_eq!(
            pending.preview.command_line,
            "jj --no-pager --color always squash --from aaaaaaaaaaaaaaaa --into dddddddddddddddd --use-destination-message"
        );
        assert_eq!(
            pending.details,
            [
                "Source 1: aaaaaaaaaaaaaaaa",
                "Destination: dddddddddddddddd",
                "Scope: whole changes",
                "Message: keep destination description",
            ]
        );
        assert_eq!(state.command_history().records().count(), 0);
    }

    #[test]
    fn confirmation_cancellation_preserves_log_selection_and_marks() {
        let mut state = marked_source_and_destination_state();
        open_squash_preview(&mut state, &JjSquash::default());
        let mut source = jk_cli::JjLog::default();

        crate::handle_command_preview_mode(
            &mut state,
            &mut source,
            &jk_cli::JjBookmarks::default(),
            &jk_cli::JjWorkspaces::default(),
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
        );

        assert_eq!(state.modes.active(), None);
        let AppView::Log(log) = state.views.active() else {
            panic!("expected log");
        };
        assert_eq!(log.selected_change_id(), Some("destination"));
        assert_eq!(log.marked_change_ids(), ["source"]);
        assert_eq!(state.command_history().records().count(), 0);
    }

    #[test]
    fn confirmed_squash_records_operation_refreshes_and_reselects_destination() {
        let mut state = marked_source_and_destination_state();
        open_squash_preview(&mut state, &JjSquash::default());
        let Some(InputMode::CommandPreview { pending }) = state.modes.pop() else {
            panic!("expected squash confirmation");
        };
        let mut source = jk_cli::JjLog::default();
        let runner = SequencedRunner::successes(vec![
            output(0, "111111111111\n", ""),
            output(0, "Squashed 1 commits.\n", ""),
            output(0, "222222222222\n", ""),
            output(0, "@  destination destination summary\n", ""),
            output(
                0,
                "{\"change_id\":\"destination\",\"commit_id\":\"eeeeeeeeeeeeeeee\",\"description\":\"destination summary\"}\t\"\"\n",
                "",
            ),
        ]);

        crate::execute_pending_command_with_runner(&mut state, &mut source, pending, runner);

        let records = state.command_history().records().collect::<Vec<_>>();
        assert_eq!(records.len(), 3);
        assert_eq!(records[0].source.action, SourceAction::SquashRevision);
        assert_eq!(records[0].source.key.as_deref(), Some("a s"));
        assert_eq!(records[0].operation_id.as_deref(), Some("222222222222"));
        let AppView::Log(log) = state.views.active() else {
            panic!("expected log");
        };
        assert_eq!(log.selected_change_id(), Some("destination"));
        assert!(log.marked_change_ids().is_empty());
    }

    #[test]
    fn failed_squash_stays_in_log_and_preserves_useful_selection() {
        let mut state = marked_source_and_destination_state();
        open_squash_preview(&mut state, &JjSquash::default());
        let Some(InputMode::CommandPreview { pending }) = state.modes.pop() else {
            panic!("expected squash confirmation");
        };
        let runner = SequencedRunner::successes(vec![
            output(0, "111111111111\n", ""),
            output(1, "", "source and destination are unrelated\n"),
        ]);

        crate::execute_pending_command_with_runner(
            &mut state,
            &mut jk_cli::JjLog::default(),
            pending,
            runner,
        );

        let records = state.command_history().records().collect::<Vec<_>>();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].source.action, SourceAction::SquashRevision);
        assert_eq!(
            records[0]
                .result
                .exit_status
                .as_ref()
                .map(|status| status.success),
            Some(false)
        );
        let AppView::Log(log) = state.views.active() else {
            panic!("expected log");
        };
        assert_eq!(log.selected_change_id(), Some("destination"));
        assert_eq!(log.marked_change_ids(), ["source"]);
    }

    fn marked_source_and_destination_state() -> AppState {
        let snapshot = LogSnapshot::new(
            "@  source source summary\n○  destination destination summary\n",
            vec![
                LogEntry::new("source", "aaaaaaaaaaaaaaaa", "source summary").with_rendered_line(0),
                LogEntry::new("destination", "dddddddddddddddd", "destination summary")
                    .with_rendered_line(1),
            ],
        );
        let mut log = LogView::new(snapshot);
        let _ = log.apply(LogAction::ToggleMark);
        let _ = log.apply(LogAction::Next);
        AppState::new(AppView::Log(log))
    }
}
