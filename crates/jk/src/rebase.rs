//! Rebase role selection and preview preparation.
//!
//! This module freezes revision identity before opening its selector. The selector only creates a
//! confirmation preview; command execution remains owned by the shared mutation boundary.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind};
use jk_cli::{JjRebase, RebaseDestinationRole, RebaseQuery, RebaseSourceRole};
use jk_tui::log_view::{LogView, Part};
use jk_tui::styles::{dialog, dialog_accent, dialog_error, dialog_supporting, dialog_warning};
use jk_tui::surface::Hue;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::prelude::{Line, Span};
use ratatui::widgets::{Clear, Paragraph};

use crate::choosing::{
    Picker, change_of, choices_line, command_line, label, lead_span, named_line, nothing_matches,
    render_panel,
};
use crate::forecast::{Forecast, Forecaster, Kind, Question, result_lines};
use crate::mutation_preview::PendingCommandPreview;
use crate::state::{AppState, AppView, InputMode, InputModeResult};

/// Frozen source revisions plus transient destination-selection state.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PendingRebase {
    command_source: JjRebase,
    sources: Vec<String>,
    source_changes: Vec<String>,
    source_role: RebaseSourceRole,
    destination_role: RebaseDestinationRole,
    picker: Picker,
    /// Destinations kept with `space`, besides the current one.
    kept: Vec<String>,
    error: Option<String>,
}

impl PendingRebase {
    /// Whether keys are text for a search.
    pub const fn is_typing(&self) -> bool {
        self.picker.searching
    }

    fn from_log(log: &LogView, command_source: JjRebase) -> Result<Self, String> {
        let sources = resolve_sources(
            log.marked_change_ids(),
            log.selected_commit_id(),
            |change_id| {
                log.commit_id_for_change_id(change_id)
                    .map(ToOwned::to_owned)
            },
        )?;

        let picker = Picker::new(log, &sources, log.selected_commit_id());
        if picker.choices.is_empty() {
            return Err("No distinct visible destination is available.".to_owned());
        }

        let source_changes = sources
            .iter()
            .filter_map(|commit| change_of(log, commit))
            .collect();
        Ok(Self {
            command_source,
            source_changes,
            sources,
            // Revision-only is the smallest, least surprising default. Branch and source modes
            // deliberately require an explicit role choice because they can move descendants.
            source_role: RebaseSourceRole::Revision,
            destination_role: RebaseDestinationRole::Onto,
            picker,
            kept: Vec::new(),
            error: None,
        })
    }

    /// Renders the selector as a borderless, content-sized prompt.
    pub fn render(&self, frame: &mut Frame<'_>) {
        let area = frame.area();
        let width = area.width.saturating_sub(4).min(86);
        let desired_height = (self.picker.filtered().len().min(14) as u16 + 8).clamp(10, 22);
        let height = area.height.saturating_sub(2).min(desired_height);
        if width < 36 || height < 10 {
            frame.render_widget(Clear, area);
            frame.render_widget(
                Paragraph::new("Enlarge terminal to choose a rebase destination.\nEsc cancels")
                    .style(dialog()),
                area,
            );
            return;
        }

        let panel = Rect::new(
            area.x + (area.width - width) / 2,
            area.y + (area.height - height) / 2,
            width,
            height,
        );
        let panel = jk_tui::surface::open_panel(frame, panel);
        frame.render_widget(
            Paragraph::new("  Choose rebase destination").style(dialog_accent()),
            Rect::new(panel.x, panel.y, panel.width, 1),
        );

        let mut controls = if width < 74 {
            vec![
                Line::from(format!("Source: {}", short_ids(&self.sources))),
                Line::from(format!("Scope: {} [r/b/s]", self.source_role.label())),
                Line::from(format!("Place: {} [o/A/B]", self.destination_role.label())),
                Line::from(format!("/ Search: {}", self.picker.query)),
            ]
        } else {
            self.control_lines()
        };
        if self.picker.searching
            && let Some(search) = controls.last_mut()
        {
            search.style = dialog_accent();
        }
        let content = Rect::new(
            panel.x + 2,
            panel.y + 2,
            panel.width.saturating_sub(4),
            panel.height.saturating_sub(4),
        );
        let controls_height = controls.len() as u16;
        frame.render_widget(
            Paragraph::new(controls),
            Rect::new(content.x, content.y, content.width, controls_height),
        );
        let candidates = Rect::new(
            content.x,
            content.y + controls_height,
            content.width,
            content.height.saturating_sub(controls_height),
        );
        frame.render_widget(
            Paragraph::new(self.candidate_lines(usize::from(candidates.height))),
            candidates,
        );
        let bindings = if width < 60 {
            [
                ("/", " find  "),
                ("j/k", " move  "),
                ("enter", " preview  "),
                ("esc", ""),
            ]
        } else {
            [
                ("/", " find  "),
                ("j/k", " move  "),
                ("enter", " preview  "),
                ("esc", " cancel"),
            ]
        };
        let footer = Line::from(
            bindings
                .into_iter()
                .flat_map(|(key, label)| [Span::styled(key, dialog_accent()), Span::raw(label)])
                .collect::<Vec<_>>(),
        );
        frame.render_widget(
            Paragraph::new(footer).style(dialog_supporting()),
            Rect::new(
                panel.x + 2,
                panel.y + panel.height.saturating_sub(2),
                panel.width.saturating_sub(4),
                1,
            ),
        );
    }

    /// Asks for the destination in the graph: moving the cursor moves it, and the command follows.
    ///
    /// Once jj has worked out the result, the graph is the one the command would leave.
    pub fn render_in_graph(&self, frame: &mut Frame<'_>, log: &LogView, forecaster: &Forecaster) {
        let destination = self.selected_destination();
        let place = match self.destination_role {
            RebaseDestinationRole::Onto => "onto this",
            RebaseDestinationRole::InsertAfter => "after this",
            RebaseDestinationRole::InsertBefore => "before this",
        };
        let target = destination
            .as_deref()
            .and_then(|commit| change_of(log, commit));
        let candidate = target.as_deref().map(|change| (change, place));
        let latest = forecaster.latest(self.question().as_ref());
        let mut parts = self
            .kept
            .iter()
            .filter(|commit| destination.as_ref() != Some(commit))
            .filter_map(|commit| change_of(log, commit))
            .map(|change| Part::new(change, place, Hue::Blue))
            .collect::<Vec<_>>();
        if let Some((Ok(forecast), current)) = latest {
            // While the next forecast is on its way, the moved change is still in its last place.
            parts.extend(
                forecast
                    .parts
                    .iter()
                    .filter(|part| current || part.hue == Hue::Magenta)
                    .map(|part| {
                        let mut part = part.clone();
                        if !current {
                            part.text = "moves".to_owned();
                        }
                        part
                    }),
            );
            forecast.log.render_choosing(frame, &parts, candidate);
        } else {
            let sources = self.source_changes.iter();
            parts.extend(sources.map(|change| Part::new(change, "moves", Hue::Magenta)));
            log.render_choosing(frame, &parts, candidate);
        }

        let mut lines = self
            .sources
            .iter()
            .map(|source| named_line(log, "Move", source))
            .collect::<Vec<_>>();
        let lead = self.destination_role.label();
        let lead = lead.split(' ').next_back().unwrap_or("");
        let destinations = self.destinations();
        if destinations.is_empty() {
            lines.push(nothing_matches());
        }
        for (index, commit) in destinations.iter().enumerate() {
            lines.push(named_line(
                log,
                if index == 0 { lead } else { "and" },
                commit,
            ));
        }
        lines.push(Line::default());
        lines.push(choices_line(
            "What",
            &[
                ("r", "this change"),
                ("b", "its branch"),
                ("s", "with descendants"),
            ],
            match self.source_role {
                RebaseSourceRole::Revision => 0,
                RebaseSourceRole::Branch => 1,
                RebaseSourceRole::Source => 2,
            },
        ));
        lines.push(choices_line(
            "Where",
            &[("o", "onto"), ("A", "after"), ("B", "before")],
            match self.destination_role {
                RebaseDestinationRole::Onto => 0,
                RebaseDestinationRole::InsertAfter => 1,
                RebaseDestinationRole::InsertBefore => 2,
            },
        ));
        lines.push(Line::default());
        if !destinations.is_empty() {
            let mut command = String::from("jj rebase");
            for source in &self.sources {
                command.push_str(&format!(
                    " {} {}",
                    self.source_role.flag(),
                    label(log, source).0
                ));
            }
            for destination in &destinations {
                command.push_str(&format!(
                    " {} {}",
                    self.destination_role.flag(),
                    label(log, destination).0
                ));
            }
            lines.push(command_line(command));
        }
        if let Some((Ok(forecast), true)) = latest {
            lines.push(forecast_line(forecast));
        } else {
            lines.extend(result_lines(latest));
        }
        lines.extend(self.picker.search_line());
        if let Some(error) = &self.error {
            lines.push(Line::from(Span::styled(error.clone(), dialog_error())));
        }
        render_panel(
            frame,
            "Rebase",
            lines,
            &[
                ("j/k", "destination"),
                ("space", "add another"),
                ("/", "find"),
                ("f", "flags"),
                ("enter", "rebase"),
                ("esc", "cancel"),
            ],
        );
    }

    fn control_lines(&self) -> Vec<Line<'static>> {
        vec![
            Line::from(format!("Source: {}", short_ids(&self.sources))),
            Line::from(format!(
                "Scope: {} ({})   r revision  b branch  s descendants",
                self.source_role.label(),
                self.source_role.flag()
            )),
            Line::from(format!(
                "Place: {} ({})   o onto  A after  B before",
                self.destination_role.label(),
                self.destination_role.flag()
            )),
            Line::from(format!(
                "Search: {}{}",
                if self.picker.searching { "/" } else { "" },
                self.picker.query
            )),
        ]
    }

    fn candidate_lines(&self, visible_rows: usize) -> Vec<Line<'static>> {
        let filtered = self.picker.filtered();
        if filtered.is_empty() {
            return vec![Line::from("  No visible destinations match.")];
        }
        if visible_rows == 0 {
            return Vec::new();
        }

        let selected = self.picker.selected.min(filtered.len().saturating_sub(1));
        let start = selected
            .saturating_sub(visible_rows / 2)
            .min(filtered.len().saturating_sub(visible_rows));
        let mut lines = filtered
            .iter()
            .enumerate()
            .skip(start)
            .take(visible_rows)
            .map(|(index, choice)| {
                let focused = index == selected && !self.picker.searching;
                let marker = if index == selected { "› " } else { "  " };
                let marker_style = if focused {
                    dialog_accent()
                } else {
                    dialog_supporting()
                };
                Line::from(vec![
                    Span::styled(marker, marker_style),
                    Span::raw(format!(
                        "{}  {}",
                        short_id(&choice.revision),
                        choice.summary
                    )),
                ])
            })
            .collect::<Vec<_>>();

        if let Some(error) = &self.error {
            lines.push(Line::from(Span::styled(
                format!("Error: {error}"),
                dialog_error(),
            )));
        }
        lines
    }

    /// The command as it stands, to ask jj what it would do.
    pub fn question(&self) -> Option<Question> {
        let mut destinations = self.destinations().into_iter();
        let query = RebaseQuery::new(
            self.source_role,
            self.sources.clone(),
            self.destination_role,
            destinations.next()?,
        )
        .ok()?
        .with_more_destinations(destinations.collect());
        Some(Question {
            spec: self.command_source.spec_for(&query),
            sources: self.source_changes.clone(),
            kind: Kind::Move,
        })
    }

    fn preview(&mut self) -> Option<PendingCommandPreview> {
        let mut destinations = self.destinations().into_iter();
        let Some(destination) = destinations.next() else {
            self.error = Some("Choose a destination before previewing.".to_owned());
            return None;
        };
        let query = match RebaseQuery::new(
            self.source_role,
            self.sources.clone(),
            self.destination_role,
            destination.clone(),
        ) {
            Ok(query) => query.with_more_destinations(destinations.collect()),
            Err(error) => {
                self.error = Some(error.to_string());
                return None;
            }
        };
        let details = vec![
            format!("Source: {}", self.sources.join(", ")),
            format!("Source role: {}", self.source_role.label()),
            source_role_explanation(self.source_role).to_owned(),
            format!("Destination: {}", self.destinations().join(", ")),
            format!("Placement: {}", self.destination_role.label()),
            destination_role_explanation(self.destination_role).to_owned(),
        ];
        Some(PendingCommandPreview::rebase(
            self.command_source.spec_for(&query).command_preview(),
            details,
        ))
    }

    fn selected_destination(&self) -> Option<String> {
        self.picker.chosen()
    }

    /// Every destination in the order it was chosen, which is the order of a merge's parents.
    fn destinations(&self) -> Vec<String> {
        let current = self.selected_destination();
        let current = current.filter(|current| !self.kept.contains(current));
        self.kept.iter().cloned().chain(current).collect()
    }

    fn keep_destination(&mut self) {
        if let Some(current) = self.selected_destination() {
            if let Some(index) = self.kept.iter().position(|commit| *commit == current) {
                self.kept.remove(index);
            } else {
                self.kept.push(current);
            }
        }
    }
}

fn resolve_sources(
    marked_change_ids: &[String],
    selected_commit_id: Option<&str>,
    commit_id_for_change_id: impl Fn(&str) -> Option<String>,
) -> Result<Vec<String>, String> {
    match marked_change_ids {
        [] => selected_commit_id
            .map(|commit_id| vec![commit_id.to_owned()])
            .ok_or_else(|| "Select a source revision before rebasing.".to_owned()),
        marked => marked
            .iter()
            .map(|change_id| {
                commit_id_for_change_id(change_id).ok_or_else(|| {
                    format!(
                        "Marked source {change_id} is missing or divergent; refresh and reselect."
                    )
                })
            })
            .collect(),
    }
}

/// Opens the contextual rebase selector without running `jj`.
pub fn open_rebase_destination(state: &mut AppState, command_source: &JjRebase) {
    let AppView::Log(log) = state.views.active_mut() else {
        return;
    };

    match PendingRebase::from_log(log, command_source.clone()) {
        Ok(pending) => state.modes.push(InputMode::RebaseDestination { pending }),
        Err(error) => log.show_error(error),
    }
}

/// Handles selector input. Confirming creates a preview and never executes a command.
pub fn handle_input(state: &mut AppState, key: KeyEvent) -> InputModeResult {
    let Some(InputMode::RebaseDestination { pending }) = state.modes.active_mut() else {
        return InputModeResult::Unhandled;
    };

    if pending.picker.input(key) {
        pending.error = None;
        return InputModeResult::Handled;
    }
    match key.code {
        // The search was opened last, so it closes first.
        KeyCode::Esc if pending.picker.clear_search() => {}
        KeyCode::Esc | KeyCode::Char('q') => {
            state.modes.pop();
        }
        KeyCode::Char(' ') => pending.keep_destination(),
        KeyCode::Char('r') => pending.source_role = RebaseSourceRole::Revision,
        KeyCode::Char('b') => pending.source_role = RebaseSourceRole::Branch,
        KeyCode::Char('s') => pending.source_role = RebaseSourceRole::Source,
        KeyCode::Char('o') => pending.destination_role = RebaseDestinationRole::Onto,
        KeyCode::Char('A') => pending.destination_role = RebaseDestinationRole::InsertAfter,
        KeyCode::Char('B') => pending.destination_role = RebaseDestinationRole::InsertBefore,
        // `f` reviews the command instead, which is where its flags are. One of them may be what a
        // refused command needs, such as rewriting an immutable change.
        KeyCode::Enter | KeyCode::Char('f') if key.kind != KeyEventKind::Repeat => {
            // jj already refused this one, and the panel says why.
            let question = pending.question();
            if key.code == KeyCode::Enter
                && let Some((Err(_), true)) = state.forecaster.latest(question.as_ref())
            {
                return InputModeResult::Handled;
            }
            let preview = pending.preview();
            if let Some(pending) = preview {
                state.modes.pop();
                state.modes.push(InputMode::CommandPreview { pending });
            }
        }
        _ => {}
    }
    InputModeResult::Handled
}

fn forecast_line(forecast: &Forecast) -> Line<'static> {
    let mut spans = vec![lead_span("Result")];
    if forecast.reparented == 0 {
        spans.push(Span::raw("No change: it is already there."));
    } else {
        let commits = if forecast.reparented == 1 {
            "1 commit gets a new parent".to_owned()
        } else {
            format!("{} commits get new parents", forecast.reparented)
        };
        spans.push(Span::raw(commits));
        spans.push(match &forecast.conflicts {
            Some(conflicts) => Span::styled(format!(". {conflicts}."), dialog_warning()),
            None => Span::styled(", no new conflicts", dialog_supporting()),
        });
    }
    Line::from(spans)
}

fn source_role_explanation(role: RebaseSourceRole) -> &'static str {
    match role {
        RebaseSourceRole::Revision => {
            "Moves the selected revision (-r); reconnects descendants to its old parents."
        }
        RebaseSourceRole::Branch => {
            "Moves the destination-relative branch (-b), including applicable ancestors and descendants."
        }
        RebaseSourceRole::Source => "Moves the source and all descendants (-s).",
    }
}

fn destination_role_explanation(role: RebaseDestinationRole) -> &'static str {
    match role {
        RebaseDestinationRole::Onto => "Makes this revision the new parent (-o).",
        RebaseDestinationRole::InsertAfter => {
            "Inserts after (-A), rewriting existing descendants, including other workspaces."
        }
        RebaseDestinationRole::InsertBefore => {
            "Inserts before (-B), rewriting the destination and descendants, including other workspaces."
        }
    }
}

fn short_ids(ids: &[String]) -> String {
    ids.iter()
        .map(|id| short_id(id))
        .collect::<Vec<_>>()
        .join(", ")
}

fn short_id(id: &str) -> &str {
    const DISPLAY_ID_LEN: usize = 12;

    id.get(..DISPLAY_ID_LEN).unwrap_or(id)
}

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyEventState, KeyModifiers};
    use jk_core::{LogEntry, LogSnapshot, SourceAction};
    use jk_tui::log_view::LogAction;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::prelude::{Color, Style};

    use super::*;
    use crate::state::AppView;
    use crate::test_support::{SequencedRunner, output};

    const SOURCE_CHANGE: &str = "source-change";
    const SOURCE_COMMIT: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const TARGET_CHANGE: &str = "target-change";
    const TARGET_COMMIT: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const OTHER_COMMIT: &str = "cccccccccccccccccccccccccccccccccccccccc";

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn repeated_key(code: KeyCode) -> KeyEvent {
        KeyEvent {
            code,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Repeat,
            state: KeyEventState::NONE,
        }
    }

    fn log() -> LogView {
        LogView::new(LogSnapshot::new(
            "@  source source summary\n○  target target summary\n○  other other summary\n",
            vec![
                LogEntry::new(SOURCE_CHANGE, SOURCE_COMMIT, "source summary").with_rendered_line(0),
                LogEntry::new(TARGET_CHANGE, TARGET_COMMIT, "target summary").with_rendered_line(1),
                LogEntry::new("other-change", OTHER_COMMIT, "other summary").with_rendered_line(2),
            ],
        ))
    }

    fn marked_source_state() -> AppState {
        let mut state = AppState::new(AppView::Log(log()));
        let AppView::Log(log) = state.views.active_mut() else {
            panic!("expected log");
        };
        let _ = log.apply(LogAction::ToggleMark);
        let _ = log.apply(LogAction::Next);
        state
    }

    #[test]
    fn marked_sources_all_move_unless_one_is_stale() {
        let marked = vec!["first".to_owned(), "second".to_owned()];
        assert_eq!(
            resolve_sources(&marked, Some(SOURCE_COMMIT), |change| Some(format!(
                "{change}-id"
            ))),
            Ok(vec!["first-id".to_owned(), "second-id".to_owned()])
        );

        let marked = vec![SOURCE_CHANGE.to_owned()];
        assert_eq!(
            resolve_sources(&marked, Some(SOURCE_COMMIT), |_| None),
            Err(
                "Marked source source-change is missing or divergent; refresh and reselect."
                    .to_owned()
            )
        );
    }

    #[test]
    fn selector_uses_full_commit_ids_and_revision_only_by_default() {
        let pending = PendingRebase::from_log(&log(), JjRebase::default())
            .unwrap_or_else(|error| panic!("selector opens: {error}"));

        assert_eq!(pending.sources, [SOURCE_COMMIT]);
        assert_eq!(pending.source_role, RebaseSourceRole::Revision);
        assert_eq!(
            pending.selected_destination().as_deref(),
            Some(TARGET_COMMIT)
        );
    }

    #[test]
    fn search_and_roles_create_an_exact_full_id_preview() {
        let mut pending = PendingRebase::from_log(&log(), JjRebase::default())
            .unwrap_or_else(|error| panic!("selector opens: {error}"));
        pending.picker.searching = true;
        pending.picker.query = "other".to_owned();
        pending.picker.searching = false;
        pending.source_role = RebaseSourceRole::Source;
        pending.destination_role = RebaseDestinationRole::InsertBefore;

        let preview = pending.preview().expect("matching destination previews");
        let argv = preview
            .preview
            .spec
            .argv()
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect::<Vec<_>>();

        assert_eq!(argv, ["rebase", "-s", SOURCE_COMMIT, "-B", OTHER_COMMIT]);
        assert!(
            preview
                .details
                .iter()
                .any(|detail| detail.contains("all descendants"))
        );
        assert!(
            preview
                .details
                .iter()
                .any(|detail| detail.contains("other workspaces"))
        );
    }

    #[test]
    fn escape_cancels_without_creating_a_history_record() {
        let mut state = AppState::new(AppView::Log(log()));
        open_rebase_destination(&mut state, &JjRebase::default());

        assert_eq!(
            handle_input(&mut state, key(KeyCode::Esc)),
            InputModeResult::Handled
        );
        assert!(state.modes.active().is_none());
        assert_eq!(state.command_history().records().count(), 0);
    }

    #[test]
    fn search_enter_opens_preview_without_executing() {
        let mut state = AppState::new(AppView::Log(log()));
        open_rebase_destination(&mut state, &JjRebase::default());
        let _ = handle_input(&mut state, key(KeyCode::Char('/')));
        for character in "other".chars() {
            let _ = handle_input(&mut state, key(KeyCode::Char(character)));
        }

        let _ = handle_input(&mut state, repeated_key(KeyCode::Enter));
        assert!(matches!(
            state.modes.active(),
            Some(InputMode::RebaseDestination { .. })
        ));
        let _ = handle_input(&mut state, key(KeyCode::Enter));
        let Some(InputMode::CommandPreview { pending }) = state.modes.active() else {
            panic!("search selection opens a separate preview");
        };
        assert!(
            pending
                .preview
                .spec
                .argv()
                .iter()
                .any(|arg| arg == OTHER_COMMIT)
        );
        assert!(!pending.can_confirm);
        assert_eq!(state.command_history().records().count(), 0);
    }

    #[test]
    fn a_second_search_adds_to_the_kept_destination() {
        let mut state = AppState::new(AppView::Log(log()));
        open_rebase_destination(&mut state, &JjRebase::default());
        for search in ["/target", "/other"] {
            for character in search.chars() {
                let _ = handle_input(&mut state, key(KeyCode::Char(character)));
            }
            let _ = handle_input(&mut state, key(KeyCode::Enter));
            if search == "/target" {
                let _ = handle_input(&mut state, key(KeyCode::Char(' ')));
            }
        }

        let _ = handle_input(&mut state, key(KeyCode::Enter));
        let Some(InputMode::CommandPreview { pending }) = state.modes.active() else {
            panic!("the second match opens a preview");
        };
        let argv = pending
            .preview
            .spec
            .argv()
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert_eq!(
            argv,
            [
                "rebase",
                "-r",
                SOURCE_COMMIT,
                "-o",
                TARGET_COMMIT,
                "-o",
                OTHER_COMMIT
            ]
        );
    }

    #[test]
    fn selector_repeat_enter_does_not_open_or_confirm_a_preview() {
        let mut state = AppState::new(AppView::Log(log()));
        open_rebase_destination(&mut state, &JjRebase::default());

        assert_eq!(
            handle_input(&mut state, repeated_key(KeyCode::Enter)),
            InputModeResult::Handled
        );
        assert!(matches!(
            state.modes.active(),
            Some(InputMode::RebaseDestination { .. })
        ));
        assert_eq!(state.command_history().records().count(), 0);
    }

    #[test]
    fn preview_cancel_and_repeat_enter_preserve_log_and_marks() {
        let mut state = marked_source_state();
        open_rebase_destination(&mut state, &JjRebase::default());
        let _ = handle_input(&mut state, key(KeyCode::Enter));
        assert!(matches!(
            state.modes.active(),
            Some(InputMode::CommandPreview { .. })
        ));

        let mut source = jk_cli::JjLog::default();
        assert_eq!(
            crate::handle_command_preview_mode(
                &mut state,
                &mut source,
                &jk_cli::JjBookmarks::default(),
                &jk_cli::JjWorkspaces::default(),
                repeated_key(KeyCode::Enter),
            ),
            InputModeResult::Handled
        );
        assert!(matches!(
            state.modes.active(),
            Some(InputMode::CommandPreview { .. })
        ));
        assert_eq!(
            crate::handle_command_preview_mode(
                &mut state,
                &mut source,
                &jk_cli::JjBookmarks::default(),
                &jk_cli::JjWorkspaces::default(),
                key(KeyCode::Esc)
            ),
            InputModeResult::Handled
        );
        assert!(state.modes.active().is_none());
        assert_eq!(state.command_history().records().count(), 0);
        let AppView::Log(log) = state.views.active() else {
            panic!("expected log");
        };
        assert_eq!(log.selected_change_id(), Some(TARGET_CHANGE));
        assert_eq!(log.marked_change_ids(), [SOURCE_CHANGE]);
    }

    #[test]
    fn confirmed_rebase_records_operation_and_refreshes() {
        let mut state = marked_source_state();
        open_rebase_destination(&mut state, &JjRebase::default());
        let _ = handle_input(&mut state, key(KeyCode::Enter));
        let Some(InputMode::CommandPreview { pending }) = state.modes.pop() else {
            panic!("expected rebase preview");
        };
        let runner = SequencedRunner::successes(vec![
            output(0, "111111111111\n", ""),
            output(0, "", ""),
            output(0, "222222222222\n", ""),
            output(0, "@  target-change Rebase destination\n", ""),
            output(
                0,
                "{\"change_id\":\"target-change\",\"commit_id\":\"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\",\"description\":\"Rebase destination\"}\t\"\"\n",
                "",
            ),
        ]);

        crate::mutations::execute_pending_command_with_runner(
            &mut state,
            &mut jk_cli::JjLog::default(),
            pending,
            runner,
        );

        let records = state.command_history().records().collect::<Vec<_>>();
        assert_eq!(records.len(), 3);
        assert_eq!(records[0].source.action, SourceAction::RebaseRevision);
        assert_eq!(records[0].source.key.as_deref(), Some("a r"));
        assert_eq!(records[0].operation_id.as_deref(), Some("222222222222"));
        assert_eq!(records[1].source.action, SourceAction::Refresh);
        assert_eq!(records[2].source.action, SourceAction::Refresh);

        assert!(!state.toast_redraw_due());
        let mut terminal = Terminal::new(TestBackend::new(104, 39)).expect("terminal");
        terminal
            .draw(|frame| {
                crate::rendering::render_app(frame, &mut state);
            })
            .expect("draw successful rebase");
        let toast = crate::test_support::buffer_line(terminal.backend().buffer(), 37);
        assert!(toast.contains("Rebased revisions"));
        assert!(toast.contains("u undo"));
        assert!(
            crate::test_support::buffer_line(terminal.backend().buffer(), 38).contains("? help")
        );
    }

    #[test]
    fn immutable_or_spawn_failure_keeps_selection_without_refresh() {
        let mut immutable_state = marked_source_state();
        open_rebase_destination(&mut immutable_state, &JjRebase::default());
        let _ = handle_input(&mut immutable_state, key(KeyCode::Enter));
        let Some(InputMode::CommandPreview { pending }) = immutable_state.modes.pop() else {
            panic!("expected rebase preview");
        };
        let immutable_runner = SequencedRunner::successes(vec![
            output(0, "111111111111\n", ""),
            output(1, "", "Commit source is immutable\n"),
        ]);
        crate::mutations::execute_pending_command_with_runner(
            &mut immutable_state,
            &mut jk_cli::JjLog::default(),
            pending,
            immutable_runner,
        );
        let records = immutable_state
            .command_history()
            .records()
            .collect::<Vec<_>>();
        assert_eq!(records.len(), 1);
        assert_eq!(
            records[0].result.stderr.snippet,
            "Commit source is immutable\n"
        );
        assert_eq!(records[0].operation_id, None);

        let mut spawn_state = marked_source_state();
        open_rebase_destination(&mut spawn_state, &JjRebase::default());
        let _ = handle_input(&mut spawn_state, key(KeyCode::Enter));
        let Some(InputMode::CommandPreview { pending }) = spawn_state.modes.pop() else {
            panic!("expected rebase preview");
        };
        let spawn_runner = SequencedRunner::results(vec![
            Ok(output(0, "111111111111\n", "")),
            Err(std::io::Error::other("jj missing")),
        ]);
        crate::mutations::execute_pending_command_with_runner(
            &mut spawn_state,
            &mut jk_cli::JjLog::default(),
            pending,
            spawn_runner,
        );
        let records = spawn_state.command_history().records().collect::<Vec<_>>();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].result.spawn_error.as_deref(), Some("jj missing"));
        assert_eq!(records[0].operation_id, None);

        for state in [&immutable_state, &spawn_state] {
            let AppView::Log(log) = state.views.active() else {
                panic!("expected log");
            };
            assert_eq!(log.selected_change_id(), Some(TARGET_CHANGE));
            assert_eq!(log.marked_change_ids(), [SOURCE_CHANGE]);
        }
    }

    #[test]
    fn rebase_candidate_focus_does_not_recolor_destination_text() {
        let mut pending = PendingRebase::from_log(&log(), JjRebase::default())
            .unwrap_or_else(|error| panic!("selector opens: {error}"));
        let lines = pending.candidate_lines(2);
        assert_eq!(lines[0].spans[0].content, "› ");
        assert_eq!(lines[0].spans[0].style, dialog_accent());
        assert_eq!(lines[0].spans[1].style, Style::default());
        pending.picker.searching = true;
        let lines = pending.candidate_lines(2);
        assert_eq!(lines[0].spans[0].style, dialog_supporting());
    }

    #[test]
    fn narrow_render_is_borderless_and_stays_in_bounds() {
        let pending = PendingRebase::from_log(&log(), JjRebase::default())
            .unwrap_or_else(|error| panic!("selector opens: {error}"));
        let backend = TestBackend::new(40, 16);
        let mut terminal = Terminal::new(backend).expect("test terminal");

        terminal
            .draw(|frame| pending.render(frame))
            .expect("selector renders in a narrow terminal");
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();

        assert!(rendered.contains("Choose rebase"));
        assert!(rendered.contains("Scope:"));
        assert!(rendered.contains("Place:"));
        assert!(rendered.contains("target summary"));
        assert!(rendered.contains("enter preview"));
        assert!(!rendered.contains('┌'));
        assert!(!rendered.contains('╭'));

        let backdrop = Style::new().fg(Color::Cyan).bg(Color::Magenta);
        let mut terminal = Terminal::new(TestBackend::new(120, 50)).expect("large test terminal");
        terminal
            .draw(|frame| {
                frame.render_widget(
                    Paragraph::new(vec![Line::from("▒".repeat(120)); 50]).style(backdrop),
                    frame.area(),
                );
                pending.render(frame);
            })
            .expect("selector renders");
        let panel_rows = terminal
            .backend()
            .buffer()
            .content()
            .chunks(120)
            .filter(|row| Some(row[60].bg) == dialog().bg)
            .count();
        assert_eq!(
            panel_rows, 10,
            "short destination lists have content-sized panels"
        );
        let panel = Rect::new(17, 20, 86, 10);
        let buffer = terminal.backend().buffer();
        for y in 0..50 {
            for x in 0..120 {
                let cell = &buffer[(x, y)];
                if panel.contains((x, y).into()) {
                    assert_eq!(Some(cell.bg), dialog().bg, "{x},{y}");
                    assert!(
                        [dialog().fg, dialog_accent().fg, dialog_supporting().fg]
                            .contains(&Some(cell.fg)),
                        "{x},{y}"
                    );
                    assert_ne!(cell.symbol(), "▒", "{x},{y}");
                } else {
                    assert_eq!(cell.symbol(), "▒", "{x},{y}");
                    assert_eq!(cell.fg, Color::Cyan, "{x},{y}");
                    assert_eq!(cell.bg, Color::Magenta, "{x},{y}");
                }
            }
        }
        assert_eq!(Some(buffer[(19, 20)].fg), dialog_accent().fg);
        assert_eq!(Some(buffer[(19, 26)].fg), dialog_accent().fg);
        assert_eq!(Some(buffer[(21, 26)].fg), dialog().fg);
        assert_eq!(Some(buffer[(19, 28)].fg), dialog_accent().fg);
        assert_eq!(Some(buffer[(21, 28)].fg), dialog_supporting().fg);
    }
}
