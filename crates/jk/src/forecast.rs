//! What a command would leave behind, worked out by jj itself.
//!
//! jj can run a command without integrating its operation. The repository keeps its state, and the
//! new operation's ID lets `jj log --at-op` show the result. So the forecast is jj's own graph,
//! with jj's own conflicts, and jk doesn't have to imitate a rebase.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};

use jk_cli::{JjCommandRunner, JjLog, SystemJjCommandRunner};
use jk_core::{
    GlobalOptions, JjCommandSpec, LogEntry, LogSnapshot, OperationIntegrationPolicy,
    WorkingCopyPolicy,
};
use jk_tui::ansi_text::strip_ansi;
use jk_tui::graph::{self, Grid};
use jk_tui::log_view::{LogView, Part};
use jk_tui::styles::{dialog_error, dialog_supporting, dialog_warning};
use jk_tui::surface::Hue;
use ratatui::prelude::{Line, Span};

use crate::choosing::lead_span;

/// What kind of command a forecast is for, which decides how its changes are labeled.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    /// The sources get new parents.
    Move,
    /// The sources go away.
    Remove,
    /// The sources go into another change.
    Fold,
    /// Anything may come back, go, or change.
    Restore,
}

/// A command to try, and the changes it is about.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Question {
    pub spec: JjCommandSpec,
    pub sources: Vec<String>,
    pub kind: Kind,
}

/// The log after a command.
#[derive(Clone, Debug)]
pub struct Forecast {
    pub log: LogView,
    /// What happens to each change.
    pub parts: Vec<Part>,
    /// What jj said it did, without what the graph already shows.
    pub said: Vec<String>,
    /// How many commits get different parents.
    pub reparented: usize,
    /// What jj said about new conflicts.
    pub conflicts: Option<String>,
}

pub type Answer = Result<Forecast, String>;

/// Works out forecasts in the background, and keeps the latest.
#[derive(Debug)]
pub struct Forecaster {
    asked: Option<Question>,
    shown: Option<(Question, Answer)>,
    sender: Sender<(Question, Answer)>,
    answers: Receiver<(Question, Answer)>,
}

impl Default for Forecaster {
    fn default() -> Self {
        let (sender, answers) = channel();
        Self {
            asked: None,
            shown: None,
            sender,
            answers,
        }
    }
}

impl Forecaster {
    pub fn clear(&mut self) {
        self.asked = None;
        self.shown = None;
    }

    pub fn ask(&mut self, question: Question, log: &LogView, source: &JjLog) {
        if self.asked.as_ref() == Some(&question) {
            return;
        }
        self.asked = Some(question.clone());
        let sender = self.sender.clone();
        let before = Before {
            entries: log.entries().to_vec(),
            lines: log.rendered().lines().map(ToOwned::to_owned).collect(),
        };
        let source = source.clone();
        std::thread::spawn(move || {
            let answer = forecast(&question, &before, &source);
            let _ = sender.send((question, answer));
        });
    }

    /// Takes in forecasts that have arrived; one for an earlier question is dropped.
    pub fn receive(&mut self) -> bool {
        let mut changed = false;
        while let Ok((question, answer)) = self.answers.try_recv() {
            if self.asked.as_ref() == Some(&question) {
                self.shown = Some((question, answer));
                changed = true;
            }
        }
        changed
    }

    /// Puts an answer in place, as if jj had given it.
    #[cfg(test)]
    pub fn answer(&mut self, question: Question, answer: Answer) {
        self.shown = Some((question, answer));
    }

    /// The latest answer, for a question that can't change while it is open.
    pub fn any(&self) -> Option<&Answer> {
        self.shown.as_ref().map(|(_, answer)| answer)
    }

    /// The latest forecast, and whether it is for the command as it stands.
    ///
    /// The last one stays until the next arrives, so the graph doesn't jump back in between.
    pub fn latest(&self, question: Option<&Question>) -> Option<(&Answer, bool)> {
        let (shown, answer) = self.shown.as_ref()?;
        Some((answer, Some(shown) == question))
    }
}

fn forecast(question: &Question, before: &Before, source: &JjLog) -> Answer {
    let mut runner = SystemJjCommandRunner;
    let mut options = GlobalOptions::default()
        .with_working_copy(WorkingCopyPolicy::Ignore)
        .with_operation_integration(OperationIntegrationPolicy::DoNotIntegrate);
    if let Some(repository) = question.spec.repository() {
        options = options.with_repository(repository);
    }
    let output = runner
        .run(&question.spec.clone().with_global_options(options))
        .map_err(|error| error.to_string())?;
    let said = strip_ansi(&String::from_utf8_lossy(&output.stderr));
    if !output.status.success() {
        let error = said.lines().find(|line| line.starts_with("Error:"));
        return Err(error
            .unwrap_or("jj can't run this command.")
            .trim_start_matches("Error: ")
            .to_owned());
    }
    let Some(operation) = said
        .lines()
        .find_map(|line| line.split_once("--no-integrate-operation was requested: "))
        .map(|(_, id)| id.trim())
    else {
        return Err("Nothing would change.".to_owned());
    };
    let after = source
        .clone()
        .at_operation(operation)
        .load_with_runner(&mut runner)
        .map_err(|error| error.to_string())?;
    let conflicts = said
        .lines()
        .find(|line| line.starts_with("New conflicts appeared"))
        .map(|line| line.trim_end_matches(':').to_owned());
    let mut forecast = compare(question, before, after, conflicts);
    forecast.said = consequences(&said);
    Ok(forecast)
}

/// The log as it is.
#[derive(Clone, Debug)]
struct Before {
    entries: Vec<LogEntry>,
    lines: Vec<String>,
}

/// The lines of jj's report that say more than the graph does.
fn consequences(said: &str) -> Vec<String> {
    const SHOWN: [&str; 7] = [
        "Warning:",
        "Hint:",
        "Operation left",
        "Working copy",
        "Parent commit",
        "Added ",
        "Rebased 1 commits to destination",
    ];
    let mut lines = said.lines().peekable();
    let mut kept = Vec::new();
    while let Some(line) = lines.next() {
        // A heading's indented lines name changes, and those are labeled in the graph.
        if lines.peek().is_some_and(|next| next.starts_with(' ')) {
            continue;
        }
        if line.is_empty()
            || line.starts_with(' ')
            || line.starts_with("New conflicts")
            || SHOWN.iter().any(|shown| line.starts_with(shown))
        {
            continue;
        }
        kept.push(line.trim_end_matches('.').to_owned());
    }
    kept
}

/// Finds what differs. Changes that go keep a struck-out row, and moved ones leave a note.
fn compare(
    question: &Question,
    before: &Before,
    after: LogSnapshot,
    conflicts: Option<String>,
) -> Forecast {
    let old = parents_by_change(&before.entries);
    let new = parents_by_change(after.entries());
    let reparented = new
        .iter()
        .filter(|(change, parents)| old.get(*change).is_some_and(|before| before != *parents))
        .map(|(change, _)| (*change).to_owned())
        .collect::<HashSet<_>>();
    let is_source = |change: &str| question.sources.iter().any(|source| source == change);
    let gone = before
        .entries
        .iter()
        .filter(|entry| !new.contains_key(entry.change_id()))
        // A log can drop changes from view that still exist. Only undo removes any others.
        .filter(|entry| question.kind == Kind::Restore || is_source(entry.change_id()))
        .map(|entry| entry.change_id().to_owned())
        .collect::<Vec<_>>();
    let added = after
        .entries()
        .iter()
        .map(LogEntry::change_id)
        .filter(|change| !old.contains_key(change))
        .map(ToOwned::to_owned)
        .collect::<HashSet<_>>();

    let mut parts = Vec::new();
    let mut part = |change: &str, text: &str, hue| parts.push(Part::new(change, text, hue));
    for change in &gone {
        match question.kind {
            Kind::Fold => part(change, "goes into it", Hue::Magenta),
            _ => part(change, "goes", Hue::Red),
        }
    }
    let commits = before
        .entries
        .iter()
        .map(|entry| (entry.change_id(), entry.commit_id()))
        .collect::<HashMap<_, _>>();
    let kept_commits = commits.values().copied().collect::<HashSet<_>>();
    let before_grid = Grid::new(&before.lines.join("\n"));
    let was_conflicted = before
        .entries
        .iter()
        .filter(|entry| before_grid.conflicted(entry.rendered_line()))
        .map(LogEntry::change_id)
        .collect::<HashSet<_>>();
    let after_grid = Grid::new(after.rendered());
    for entry in after.entries() {
        let change = entry.change_id();
        match question.kind {
            Kind::Move if is_source(change) => part(change, "moves here", Hue::Magenta),
            Kind::Remove | Kind::Fold if added.contains(change) => {
                part(change, "new", Hue::Magenta);
            }
            Kind::Restore if added.contains(change) => part(change, "comes back", Hue::Magenta),
            Kind::Restore if reparented.contains(change) => {
                part(change, "moves", Hue::Magenta);
            }
            // A change whose parents stay as they are was itself rewritten.
            Kind::Restore
                if commits.get(change) != Some(&entry.commit_id())
                    && entry
                        .parents()
                        .iter()
                        .all(|parent| kept_commits.contains(parent.as_str())) =>
            {
                part(change, "changes", Hue::Magenta);
            }
            _ => {}
        }
        if after_grid.conflicted(entry.rendered_line()) && !was_conflicted.contains(change) {
            part(change, "conflict", Hue::Red);
        }
    }

    let title = after.title().to_owned();
    let mut graph = Drawing {
        lines: after.rendered().lines().map(ToOwned::to_owned).collect(),
        entries: after.entries().to_vec(),
    };
    for change in &gone {
        graph.strike(change, before);
    }
    if question.kind == Kind::Move {
        for source in question
            .sources
            .iter()
            .filter(|source| reparented.contains(*source))
        {
            graph.leave_note(source, before);
        }
    }
    let mut rendered = graph.lines.join("\n");
    rendered.push('\n');

    let grid = Grid::new(&rendered);
    let tentative = graph
        .entries
        .iter()
        .filter(|entry| reparented.contains(entry.change_id()) || added.contains(entry.change_id()))
        .flat_map(|entry| grid.edge_down(entry.rendered_line()))
        .collect();
    Forecast {
        log: LogView::new(LogSnapshot::new(rendered, graph.entries).with_title(title))
            .with_tentative(tentative),
        parts,
        said: Vec::new(),
        reparented: reparented.len(),
        conflicts,
    }
}

/// The result as panel lines: what jj said, or that it is still working.
pub fn result_lines(latest: Option<(&Answer, bool)>) -> Vec<Line<'static>> {
    let mut result = match latest {
        Some((Ok(forecast), true)) => forecast
            .said
            .iter()
            .filter(|line| !line.contains(" operation: "))
            .map(|line| Span::raw(line.clone()))
            .chain(
                forecast
                    .conflicts
                    .iter()
                    .map(|line| Span::styled(line.clone(), dialog_warning())),
            )
            .collect::<Vec<_>>(),
        Some((Err(error), true)) => vec![Span::styled(error.clone(), dialog_error())],
        _ => vec![Span::styled("…", dialog_supporting())],
    };
    if result.is_empty() {
        result.push(Span::styled("No conflicts", dialog_supporting()));
    }
    result
        .into_iter()
        .enumerate()
        .map(|(index, span)| {
            Line::from(vec![
                lead_span(if index == 0 { "Result" } else { "" }),
                span,
            ])
        })
        .collect()
}

/// Parents by change ID, which a rewrite keeps. Parents outside the log keep their commit ID.
fn parents_by_change(entries: &[LogEntry]) -> HashMap<&str, Vec<&str>> {
    let changes = entries
        .iter()
        .map(|entry| (entry.commit_id(), entry.change_id()))
        .collect::<HashMap<_, _>>();
    entries
        .iter()
        .map(|entry| {
            let parents = entry.parents().iter().map(|parent| {
                changes
                    .get(parent.as_str())
                    .copied()
                    .unwrap_or(parent.as_str())
            });
            (entry.change_id(), parents.collect())
        })
        .collect()
}

/// The graph after a command, with rows added for what it takes away.
struct Drawing {
    lines: Vec<String>,
    entries: Vec<LogEntry>,
}

impl Drawing {
    fn line_of(&self, change: &str) -> Option<usize> {
        self.entries
            .iter()
            .find(|entry| entry.change_id() == change)
            .map(LogEntry::rendered_line)
    }

    /// Where a change's old place is now: above the next one down that is still there.
    fn old_place(&self, change: &str, before: &Before) -> Option<usize> {
        let position = before
            .entries
            .iter()
            .position(|entry| entry.change_id() == change)?;
        let next = before.entries[position + 1..]
            .iter()
            .find_map(|entry| self.line_of(entry.change_id()));
        Some(next.unwrap_or(self.lines.len()).min(self.lines.len()))
    }

    /// Inserts rows beside the lanes that pass through that place.
    fn insert(&mut self, line: usize, rows: &[String]) {
        let lanes = line
            .checked_sub(1)
            .map(|above| Grid::new(&self.lines.join("\n")).lanes_after(above))
            .unwrap_or_default();
        let gap = if lanes.is_empty() { "" } else { " " };
        let rows_added = rows.len();
        let rows = rows.iter().map(|row| format!("{lanes}{gap}{row}"));
        self.lines.splice(line..line, rows);
        for entry in &mut self.entries {
            if entry.rendered_line() >= line {
                let moved = entry.rendered_line() + rows_added;
                *entry = entry.clone().with_rendered_line(moved);
            }
        }
    }

    /// Keeps the rows of a change that goes, struck out, where they were.
    fn strike(&mut self, change: &str, before: &Before) {
        let Some(line) = self.old_place(change, before) else {
            return;
        };
        let Some(entry) = before
            .entries
            .iter()
            .find(|entry| entry.change_id() == change)
        else {
            return;
        };
        let end = before
            .entries
            .iter()
            .map(LogEntry::rendered_line)
            .filter(|line| *line > entry.rendered_line())
            .min()
            .unwrap_or(before.lines.len());
        let rows = before.lines[entry.rendered_line().min(end)..end]
            .iter()
            .map(|line| graph::text(line))
            .filter(|text| !text.is_empty())
            .enumerate()
            .map(|(index, text)| {
                let node = if index == 0 { "◌" } else { " " };
                format!("\x1b[31m{node}\x1b[39m  \x1b[9;2m{text}\x1b[0m")
            })
            .collect::<Vec<_>>();
        self.insert(line, &rows);
        self.entries.push(entry.clone().with_rendered_line(line));
        self.entries.sort_by_key(LogEntry::rendered_line);
    }

    /// Notes where a change was before it moved.
    fn leave_note(&mut self, change: &str, before: &Before) {
        let Some(line) = self.old_place(change, before) else {
            return;
        };
        // Directly below its new place the note would say nothing.
        let lands = self.line_of(change);
        if lands.is_some_and(|lands| lands < line && line - lands <= 2) {
            return;
        }
        let short = change.get(..8).unwrap_or(change);
        self.insert(line, &[format!("\x1b[35m◌  {short} was here\x1b[39m")]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A straight line of changes, newest first, as jj draws it.
    fn line(changes: &[(&str, &str)]) -> (Vec<LogEntry>, String) {
        let mut rendered = String::new();
        let mut entries = Vec::new();
        for (index, (change, commit)) in changes.iter().enumerate() {
            let parents = changes
                .get(index + 1)
                .map(|(_, parent)| (*parent).to_owned());
            entries.push(
                LogEntry::new(*change, *commit, format!("Do {change}"))
                    .with_parents(parents.into_iter().collect::<Vec<_>>())
                    .with_rendered_line(index),
            );
            rendered.push_str(&format!("○  {change}\n"));
        }
        (entries, rendered)
    }

    fn forecast_of(
        kind: Kind,
        sources: &[&str],
        before: &[(&str, &str)],
        after: &[(&str, &str)],
    ) -> Forecast {
        let question = Question {
            spec: JjCommandSpec::render_read_only(["log"]),
            sources: sources.iter().map(|source| (*source).to_owned()).collect(),
            kind,
        };
        let (entries, rendered) = line(before);
        let before = Before {
            entries,
            lines: rendered.lines().map(ToOwned::to_owned).collect(),
        };
        let (entries, rendered) = line(after);
        compare(
            &question,
            &before,
            LogSnapshot::new(rendered, entries),
            None,
        )
    }

    fn parts(forecast: &Forecast) -> Vec<(&str, &str)> {
        forecast
            .parts
            .iter()
            .map(|part| (part.change.as_str(), part.text.as_str()))
            .collect()
    }

    const BEFORE: &[(&str, &str)] = &[("ccc", "3"), ("bbb", "2"), ("aaa", "1")];

    #[test]
    fn a_moved_change_leaves_a_note_where_it_was() {
        let after = &[("bbb", "4"), ("ccc", "5"), ("aaa", "1")];
        let forecast = forecast_of(Kind::Move, &["ccc"], BEFORE, after);
        assert_eq!(parts(&forecast), [("ccc", "moves here")]);
        assert_eq!(forecast.reparented, 2);
        let rows = forecast.log.rendered().lines().collect::<Vec<_>>();
        assert!(rows[0].contains("ccc was here"), "{rows:?}");
        // The rows below the note moved down by one.
        let lines = forecast.log.entries().iter().map(LogEntry::rendered_line);
        assert_eq!(lines.collect::<Vec<_>>(), [1, 2, 3]);
    }

    #[test]
    fn an_abandoned_change_keeps_its_row_struck_out() {
        let after = &[("ccc", "4"), ("aaa", "1")];
        let forecast = forecast_of(Kind::Remove, &["bbb"], BEFORE, after);
        assert_eq!(parts(&forecast), [("bbb", "goes")]);
        let rows = forecast.log.rendered().lines().collect::<Vec<_>>();
        assert_eq!(rows.len(), 3);
        assert!(rows[1].contains("\x1b[9;2mbbb"), "{rows:?}");
        // The rows below it moved down by one.
        let lines = forecast.log.entries().iter().map(LogEntry::rendered_line);
        assert_eq!(lines.collect::<Vec<_>>(), [0, 1, 2]);
        assert_eq!(forecast.reparented, 1);
    }

    #[test]
    fn a_squashed_change_goes_into_another() {
        let after = &[("ccc", "4"), ("aaa", "5")];
        let forecast = forecast_of(Kind::Fold, &["bbb"], BEFORE, after);
        assert_eq!(parts(&forecast), [("bbb", "goes into it")]);
    }

    #[test]
    fn undo_shows_what_comes_back() {
        let before = &[("ccc", "4"), ("aaa", "1")];
        let forecast = forecast_of(Kind::Restore, &[], before, BEFORE);
        assert_eq!(parts(&forecast), [("ccc", "moves"), ("bbb", "comes back")]);
    }

    #[test]
    fn a_change_outside_the_log_is_not_reported_as_abandoned() {
        let after = &[("ccc", "4")];
        let forecast = forecast_of(Kind::Move, &["ccc"], BEFORE, after);
        assert_eq!(parts(&forecast), [("ccc", "moves here")]);
    }

    #[test]
    fn only_consequences_the_graph_does_not_show_are_repeated() {
        let said = "Abandoned 1 commits:\n  bbb Do bbb\nDeleted bookmarks: topic\n\
            Rebased 2 descendant commits onto parents of abandoned commits.\n\
            Working copy  (@) now at: ccc\nHint: Try something.\n\
            Operation left uncommitted because --no-integrate-operation was requested: 1\n";
        assert_eq!(
            consequences(said),
            [
                "Deleted bookmarks: topic",
                "Rebased 2 descendant commits onto parents of abandoned commits",
            ]
        );
    }
}
