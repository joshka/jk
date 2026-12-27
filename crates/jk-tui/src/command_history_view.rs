//! Provider-neutral command-history list view.
//!
//! Callers map retained command records into [`CommandHistorySnapshot`]. The view only owns
//! selection, scrolling, and rendering for a read-only first history surface.

use std::fmt::Write as _;
use std::time::Duration;

use jk_core::{
    CommandRecord, ExitStatusSummary, InspectionSnapshot, SafetyClass, SourceAction, SourceView,
    StreamSummary,
};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::prelude::{Color, Line, Modifier, Span, Style, Text};
use ratatui::widgets::Paragraph;

use crate::ansi_text::strip_ansi;
use crate::chrome::{ViewChrome, render_help_overlay};
use crate::keymap::{BindingContext, adaptive_hotbar, help_lines, help_title};
use crate::selected_row::{interaction_areas, paint_cursor};
use crate::surface;

const DEFAULT_TITLE: &str = "command history";
const DEFAULT_ROW_LIMIT: usize = 128;
const SUMMARY_LIMIT: usize = 96;

/// A provider-neutral snapshot of retained command history.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CommandHistorySnapshot {
    title: String,
    rows: Vec<CommandHistoryRow>,
}

impl CommandHistorySnapshot {
    /// Creates a command-history snapshot from display rows.
    #[must_use]
    pub fn new(rows: Vec<CommandHistoryRow>) -> Self {
        Self {
            title: DEFAULT_TITLE.to_owned(),
            rows,
        }
    }

    /// Creates a newest-first snapshot from retained command records.
    #[must_use]
    pub fn from_records<'a>(records: impl DoubleEndedIterator<Item = &'a CommandRecord>) -> Self {
        Self::new(
            records
                .rev()
                .take(DEFAULT_ROW_LIMIT)
                .map(CommandHistoryRow::from_record)
                .collect(),
        )
    }

    /// Sets the title shown in the view chrome.
    #[must_use]
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    /// Returns the title shown in the view chrome.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Returns rows in display order.
    #[must_use]
    pub fn rows(&self) -> &[CommandHistoryRow] {
        &self.rows
    }
}

/// One display row in the command-history list.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommandHistoryRow {
    /// Stable record id from the current in-memory history.
    pub id: u64,
    /// Stable operation id reported by `jj`, when available for this command.
    pub operation_id: Option<String>,
    /// Compact status marker.
    pub status: String,
    /// Source view and action that triggered the command.
    pub source: String,
    /// Command title or preview.
    pub command: String,
    /// Exact redacted process command line suitable for copying.
    pub command_line: String,
    /// Compact output or failure summary.
    pub summary: String,
    /// Full retained details for the command-history details view.
    pub details: CommandHistoryDetails,
    /// Whether jk ran this for itself, to draw a screen, and it worked.
    pub quiet: bool,
}

impl CommandHistoryRow {
    /// Creates a display row.
    #[must_use]
    pub fn new(
        id: u64,
        status: impl Into<String>,
        source: impl Into<String>,
        command: impl Into<String>,
        summary: impl Into<String>,
    ) -> Self {
        let command = command.into();
        let summary = summary.into();
        Self {
            id,
            operation_id: None,
            status: status.into(),
            source: source.into(),
            command: command.clone(),
            command_line: String::new(),
            summary: summary.clone(),
            details: CommandHistoryDetails::from_display_parts(id, command, String::new(), summary),
            quiet: false,
        }
    }

    /// Attaches the operation id reported by `jj`, when available.
    #[must_use]
    pub fn with_operation_id(mut self, operation_id: Option<String>) -> Self {
        self.operation_id = operation_id;
        self
    }

    /// Attaches the exact command line represented by this row.
    #[must_use]
    pub fn with_command_line(mut self, command_line: impl Into<String>) -> Self {
        self.command_line = command_line.into();
        self.details.command_line = self.command_line.clone();
        self
    }

    /// Maps a retained command record into a display row.
    #[must_use]
    pub fn from_record(record: &CommandRecord) -> Self {
        let asked_for = record.safety != SafetyClass::ReadOnly
            || matches!(
                record.source.action,
                SourceAction::UserJjCommand | SourceAction::UserExternalCommand
            );
        let mut row = Self::new(
            record.id.get(),
            status_marker(record),
            source_label(record.source.view.clone(), record.source.action.clone()),
            command_label(record),
            result_summary(record),
        )
        .with_command_line(record.command.process_preview())
        .with_details(CommandHistoryDetails::from_record(record))
        .with_operation_id(record.operation_id.clone());
        row.quiet = !asked_for && row.status == "ok";
        row
    }

    /// Attaches retained command details for the details view.
    #[must_use]
    pub fn with_details(mut self, details: CommandHistoryDetails) -> Self {
        self.details = details;
        self
    }
}

/// Retained display details for one command-history row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommandHistoryDetails {
    record_id: u64,
    title: String,
    source: String,
    status: String,
    command_line: String,
    summary: String,
    operation_id: Option<String>,
    duration: Option<Duration>,
    exit_status: Option<ExitStatusSummary>,
    spawn_error: Option<String>,
    stdout: StreamSummary,
    stderr: StreamSummary,
}

impl CommandHistoryDetails {
    fn from_display_parts(
        record_id: u64,
        title: impl Into<String>,
        command_line: impl Into<String>,
        summary: impl Into<String>,
    ) -> Self {
        Self {
            record_id,
            title: title.into(),
            source: String::new(),
            status: String::new(),
            command_line: command_line.into(),
            summary: summary.into(),
            operation_id: None,
            duration: None,
            exit_status: None,
            spawn_error: None,
            stdout: StreamSummary::empty(),
            stderr: StreamSummary::empty(),
        }
    }

    fn from_record(record: &CommandRecord) -> Self {
        Self {
            record_id: record.id.get(),
            title: command_label(record),
            source: source_label(record.source.view.clone(), record.source.action.clone()),
            status: status_marker(record).to_owned(),
            command_line: record.command.process_preview(),
            summary: result_summary(record),
            operation_id: record.operation_id.clone(),
            duration: record.timing.duration,
            exit_status: record.result.exit_status,
            spawn_error: record.result.spawn_error.clone(),
            stdout: record.result.stdout.clone(),
            stderr: record.result.stderr.clone(),
        }
    }

    /// Converts retained details into a read-only rendered snapshot.
    #[must_use]
    pub fn into_snapshot(self) -> InspectionSnapshot {
        let target = format!("command {}", self.record_id);
        InspectionSnapshot::new(target, self.rendered())
            .with_title(format!("Command {}", self.record_id))
    }

    /// The command and its output, as the shell would have shown them.
    fn rendered(&self) -> String {
        let command = command_or_title(&self.command_line, &self.title);
        let mut rendered = format!("$ {}\n", typed(command));
        if let Some(error) = &self.spawn_error {
            rendered.push_str(error);
            rendered.push('\n');
        }
        for stream in [&self.stdout, &self.stderr] {
            rendered.push_str(&stream.snippet);
            if !stream.snippet.is_empty() && !stream.snippet.ends_with('\n') {
                rendered.push('\n');
            }
            if stream.truncated {
                let _ = writeln!(rendered, "… cut short: {} lines in all", stream.line_count);
            }
            if stream.redacted {
                rendered.push_str("Secrets were removed from this output.\n");
            }
        }
        rendered.push('\n');
        let mut facts = vec![self.status_label(), duration_label(self.duration)];
        if let Some(operation) = &self.operation_id {
            facts.push(format!(
                "operation {}",
                operation.get(..12).unwrap_or(operation)
            ));
        }
        rendered.push_str(&facts.join(", "));
        rendered.push('\n');
        rendered
    }

    fn status_label(&self) -> String {
        if let Some(status) = self.exit_status {
            if status.success {
                return "success".to_owned();
            }
            if let Some(code) = status.code {
                return format!("exit {code}");
            }
            if let Some(signal) = status.signal {
                return format!("signal {signal}");
            }
            return "failed".to_owned();
        }
        if self.spawn_error.is_some() {
            return "spawn error".to_owned();
        }
        fallback(&self.status, "running").to_owned()
    }
}

/// The effect requested after applying an input action to the history view.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
#[allow(clippy::large_enum_variant)]
pub enum CommandHistoryActionResult {
    /// Continue running the application.
    Continue,
    /// Rebuild the snapshot from current in-memory history.
    Refresh,
    /// Open the recorded operation for the selected command.
    OpenOperation {
        /// Stable operation id selected for `jj op show` or an equivalent operation route.
        operation_id: String,
    },
    /// Open the operation log fallback when the selected command has no operation id.
    OpenOperationLog,
    /// Open retained details for the selected command.
    OpenDetails {
        /// Details snapshot for a selected command record.
        details: CommandHistoryDetails,
    },
    /// Copy the selected command line.
    CopyCommand {
        /// Exact redacted process command line selected for copying.
        command_line: String,
    },
    /// Return to the previous view.
    ReturnBack,
    /// Exit the application.
    Quit,
}

/// Input actions understood by the command-history view.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum CommandHistoryAction {
    /// Move to the previous command record.
    Previous,
    /// Move to the next command record.
    Next,
    /// Page toward older command records.
    PageNext,
    /// Page toward newer command records.
    PagePrevious,
    /// Move to the newest command record.
    First,
    /// Move to the oldest visible command record.
    Last,
    /// Refresh the snapshot from the current history.
    Refresh,
    /// Open the recorded operation, or the operation log fallback when no id is available.
    OpenOperation,
    /// Open retained details for the selected command.
    OpenDetails,
    /// Copy the selected command line.
    CopyCommand,
    /// Toggle mode-specific help.
    ToggleHelp,
    /// Return to the previous view.
    ReturnBack,
    /// Quit the TUI.
    Quit,
}

/// Interactive read-only command-history list.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CommandHistoryView {
    snapshot: CommandHistorySnapshot,
    selected: Option<usize>,
    scroll_offset: usize,
    help_visible: bool,
    status_message: Option<String>,
    /// Rows left out of the list: jk's own reads.
    quiet: Vec<CommandHistoryRow>,
    show_quiet: bool,
}

impl CommandHistoryView {
    /// Creates a command-history view with the initial snapshot loaded.
    #[must_use]
    pub fn new(snapshot: CommandHistorySnapshot) -> Self {
        let (snapshot, quiet) = set_aside(snapshot, false);
        let selected = (!snapshot.rows.is_empty()).then_some(0);
        Self {
            snapshot,
            selected,
            scroll_offset: 0,
            help_visible: false,
            quiet,
            show_quiet: false,
            status_message: None,
        }
    }

    /// Creates a command-history view focused on the newest row with a recorded operation id.
    ///
    /// Confirmed mutations are often followed by automatic refresh records. Focusing the newest
    /// operation row keeps the immediate recovery route on the mutation instead of the refresh.
    #[must_use]
    pub fn new_focused_on_latest_operation(snapshot: CommandHistorySnapshot) -> Self {
        let mut view = Self::new(snapshot);
        if let Some(index) = view
            .snapshot
            .rows
            .iter()
            .position(|row| row.operation_id.is_some())
        {
            view.selected = Some(index);
            view.scroll_offset = index;
        }
        view
    }

    /// Replaces rows after a refresh.
    pub fn refresh(&mut self, snapshot: CommandHistorySnapshot) {
        let previous_selected = self.selected;
        (self.snapshot, self.quiet) = set_aside(snapshot, self.show_quiet);
        self.selected = clamp_index(previous_selected.or(Some(0)), self.snapshot.rows.len());
        self.scroll_offset = clamp_scroll(self.scroll_offset, self.snapshot.rows.len());
        self.status_message = None;
    }

    /// Shows or hides the commands jk ran for itself.
    pub fn toggle_quiet(&mut self) {
        self.show_quiet = !self.show_quiet;
        let selected = self.selected_row().map(|row| row.id);
        let mut all = std::mem::take(&mut self.snapshot);
        all.rows.append(&mut self.quiet);
        all.rows.sort_by_key(|row| std::cmp::Reverse(row.id));
        (self.snapshot, self.quiet) = set_aside(all, self.show_quiet);
        let position = self
            .snapshot
            .rows
            .iter()
            .position(|row| Some(row.id) == selected);
        self.selected = position.or_else(|| clamp_index(Some(0), self.snapshot.rows.len()));
    }

    /// Returns the selected row, if any.
    #[must_use]
    pub fn selected_row(&self) -> Option<&CommandHistoryRow> {
        self.selected
            .and_then(|index| self.snapshot.rows.get(index))
    }

    /// Shows a temporary status message in the command-history footer.
    pub fn show_status(&mut self, message: impl Into<String>) {
        self.status_message = Some(message.into());
    }

    /// The space the whole list needs.
    #[must_use]
    pub fn list_size(&self) -> crate::split::ListSize {
        crate::split::ListSize {
            lines: self.snapshot.rows.len(),
            columns: self
                .snapshot
                .rows
                .iter()
                .map(|row| history_line(row).width())
                .max()
                .unwrap_or(0),
        }
    }

    /// Applies a single input action.
    #[must_use]
    pub fn apply(&mut self, action: CommandHistoryAction) -> CommandHistoryActionResult {
        match action {
            CommandHistoryAction::Previous => {
                self.select_previous();
                CommandHistoryActionResult::Continue
            }
            CommandHistoryAction::Next => {
                self.select_next();
                CommandHistoryActionResult::Continue
            }
            CommandHistoryAction::PagePrevious => {
                self.page_previous();
                CommandHistoryActionResult::Continue
            }
            CommandHistoryAction::PageNext => {
                self.page_next();
                CommandHistoryActionResult::Continue
            }
            CommandHistoryAction::First => {
                if !self.snapshot.rows.is_empty() {
                    self.selected = Some(0);
                }
                CommandHistoryActionResult::Continue
            }
            CommandHistoryAction::Last => {
                if !self.snapshot.rows.is_empty() {
                    self.selected = Some(self.snapshot.rows.len() - 1);
                }
                CommandHistoryActionResult::Continue
            }
            CommandHistoryAction::Refresh => CommandHistoryActionResult::Refresh,
            CommandHistoryAction::OpenOperation => {
                self.selected_row()
                    .map_or(CommandHistoryActionResult::Continue, |row| {
                        row.operation_id.as_ref().map_or(
                            CommandHistoryActionResult::OpenOperationLog,
                            |operation_id| CommandHistoryActionResult::OpenOperation {
                                operation_id: operation_id.clone(),
                            },
                        )
                    })
            }
            CommandHistoryAction::OpenDetails => {
                self.selected_row()
                    .map_or(CommandHistoryActionResult::Continue, |row| {
                        CommandHistoryActionResult::OpenDetails {
                            details: row.details.clone(),
                        }
                    })
            }
            CommandHistoryAction::CopyCommand => self
                .selected_row()
                .and_then(|row| {
                    if row.command_line.is_empty() {
                        None
                    } else {
                        Some(CommandHistoryActionResult::CopyCommand {
                            command_line: row.command_line.clone(),
                        })
                    }
                })
                .unwrap_or(CommandHistoryActionResult::Continue),
            CommandHistoryAction::ToggleHelp => {
                self.help_visible = !self.help_visible;
                CommandHistoryActionResult::Continue
            }
            CommandHistoryAction::ReturnBack => CommandHistoryActionResult::ReturnBack,
            CommandHistoryAction::Quit if self.help_visible => {
                self.help_visible = false;
                CommandHistoryActionResult::Continue
            }
            CommandHistoryAction::Quit => CommandHistoryActionResult::Quit,
        }
    }

    /// Renders the command-history view.
    pub fn render(&mut self, frame: &mut Frame<'_>) {
        let area = frame.area();
        self.render_area(frame, area, None);
    }

    /// Renders the command-history view with a temporary status-line override.
    pub fn render_with_status(&mut self, frame: &mut Frame<'_>, status: &str) {
        let area = frame.area();
        self.render_area(frame, area, Some(status));
    }

    const fn select_previous(&mut self) {
        let Some(selected) = self.selected else {
            return;
        };
        self.selected = Some(selected.saturating_sub(1));
    }

    fn select_next(&mut self) {
        let Some(selected) = self.selected else {
            return;
        };
        let last = self.snapshot.rows.len().saturating_sub(1);
        self.selected = Some(selected.saturating_add(1).min(last));
    }

    const fn page_previous(&mut self) {
        let Some(selected) = self.selected else {
            return;
        };
        self.selected = Some(selected.saturating_sub(10));
    }

    fn page_next(&mut self) {
        let Some(selected) = self.selected else {
            return;
        };
        let last = self.snapshot.rows.len().saturating_sub(1);
        self.selected = Some(selected.saturating_add(10).min(last));
    }

    fn keep_selected_in_view(&mut self, height: usize) {
        self.scroll_offset = clamp_scroll(self.scroll_offset, self.snapshot.rows.len());
        let Some(selected) = self.selected else {
            return;
        };
        if height == 0 {
            return;
        }
        if selected < self.scroll_offset {
            self.scroll_offset = selected;
        } else if selected >= self.scroll_offset.saturating_add(height) {
            self.scroll_offset = selected.saturating_add(1).saturating_sub(height);
        }
    }

    fn render_area(&mut self, frame: &mut Frame<'_>, area: Rect, status_override: Option<&str>) {
        let areas = ViewChrome::layout(area);
        let (gutter, content) = interaction_areas(areas.content);
        self.keep_selected_in_view(usize::from(areas.content.height));

        let fallback_status = adaptive_hotbar(BindingContext::CommandHistory, areas.status_width());
        let status = self
            .status_message
            .as_deref()
            .or(status_override)
            .unwrap_or(&fallback_status);
        let chrome = ViewChrome::new(self.snapshot.title(), status);
        chrome.render(frame, areas);

        let paragraph = Paragraph::new(self.visible_text());
        frame.render_widget(paragraph, content);

        if let Some(selected) = self.selected {
            paint_cursor(
                frame,
                gutter,
                selected,
                self.scroll_offset,
                !self.help_visible,
            );
        }

        if self.help_visible {
            render_help_overlay(
                frame,
                areas.content,
                help_title(BindingContext::CommandHistory),
                &help_lines(BindingContext::CommandHistory),
            );
        }
    }

    fn visible_text(&self) -> Text<'_> {
        if self.snapshot.rows.is_empty() {
            return Text::from(vec![
                Line::from(Span::styled(
                    "You haven't run anything yet.",
                    Style::new().add_modifier(Modifier::BOLD),
                )),
                Line::from(""),
                Line::from(format!(
                    "Commands you run appear here. a shows the {} jk ran to draw its screens.",
                    self.quiet.len()
                )),
            ]);
        }

        let rows = self
            .snapshot
            .rows
            .iter()
            .skip(self.scroll_offset)
            .map(history_line)
            .collect::<Vec<_>>();
        Text::from(rows)
    }
}

fn set_aside(
    mut snapshot: CommandHistorySnapshot,
    show_quiet: bool,
) -> (CommandHistorySnapshot, Vec<CommandHistoryRow>) {
    if show_quiet {
        return (snapshot, Vec::new());
    }
    let (quiet, rows) = std::mem::take(&mut snapshot.rows)
        .into_iter()
        .partition(|row| row.quiet);
    snapshot.rows = rows;
    (snapshot, quiet)
}

fn history_line(row: &CommandHistoryRow) -> Line<'_> {
    let command = if row.command_line.is_empty() {
        row.command.clone()
    } else {
        typed(&row.command_line)
    };
    let mut spans = vec![
        Span::styled("$ ", surface::supporting()),
        Span::styled(
            command,
            if row.quiet {
                surface::supporting()
            } else {
                Style::new()
            },
        ),
    ];
    if row.status != "ok" {
        let summary = row.summary.replacen("error: Error: ", "", 1);
        spans.push(Span::styled(
            format!("  {summary}"),
            Style::new().fg(status_color(&row.status)),
        ));
    }
    Line::from(spans)
}

/// A command as someone would type it: without jk's own flags, and with short commit IDs.
fn typed(command: &str) -> String {
    let command =
        crate::chrome::typed_command(command).replacen(" --no-pager --color never", "", 1);
    command
        .split(' ')
        .map(|word| {
            let is_id = word.len() == 40 && word.bytes().all(|byte| byte.is_ascii_hexdigit());
            if is_id { &word[..8] } else { word }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn status_color(status: &str) -> Color {
    match status {
        "ok" => Color::Green,
        "fail" | "err" => Color::Red,
        _ => Color::Yellow,
    }
}

const fn status_marker(record: &CommandRecord) -> &'static str {
    if record.result.spawn_error.is_some() {
        return "err";
    }
    match record.result.exit_status {
        Some(status) if status.success => "ok",
        Some(_) => "fail",
        None => "run",
    }
}

fn source_label(view: SourceView, action: SourceAction) -> String {
    format!("{} {}", view_label(view), action_label(action))
}

fn view_label(view: SourceView) -> String {
    match view {
        SourceView::Log => "log".to_owned(),
        SourceView::Diff => "diff".to_owned(),
        SourceView::Show => "show".to_owned(),
        SourceView::Status => "status".to_owned(),
        SourceView::Evolog => "evolog".to_owned(),
        SourceView::Workspaces => "workspaces".to_owned(),
        SourceView::Bookmarks => "bookmarks".to_owned(),
        SourceView::WorkspaceLog => "workspace log".to_owned(),
        SourceView::WorkspaceStatus => "workspace status".to_owned(),
        SourceView::WorkspaceDiff => "workspace diff".to_owned(),
        SourceView::CommandHistory => "history".to_owned(),
        SourceView::OperationLog => "operation log".to_owned(),
        SourceView::OperationShow => "operation show".to_owned(),
        SourceView::OperationDiff => "operation diff".to_owned(),
        SourceView::Other(label) => label,
        _ => "unknown".to_owned(),
    }
}

fn action_label(action: SourceAction) -> String {
    match action {
        SourceAction::InitialLoad => "load".to_owned(),
        SourceAction::Refresh => "refresh".to_owned(),
        SourceAction::OpenDiff | SourceAction::WorkspaceDiff => "diff".to_owned(),
        SourceAction::OpenShow => "show".to_owned(),
        SourceAction::OpenStatus | SourceAction::WorkspaceStatus => "status".to_owned(),
        SourceAction::OpenEvolog => "evolog".to_owned(),
        SourceAction::DescribeRevision => "describe".to_owned(),
        SourceAction::SquashRevision => "squash".to_owned(),
        SourceAction::RestoreRevision => "restore".to_owned(),
        SourceAction::RebaseRevision => "rebase".to_owned(),
        SourceAction::WorkspaceAdd => "add workspace".to_owned(),
        SourceAction::WorkspaceRename => "rename workspace".to_owned(),
        SourceAction::WorkspaceForget => "forget workspace".to_owned(),
        SourceAction::BookmarkList => "bookmark list".to_owned(),
        SourceAction::BookmarkTarget => "bookmark target".to_owned(),
        SourceAction::BookmarkCreate => "bookmark create".to_owned(),
        SourceAction::BookmarkMove => "bookmark move".to_owned(),
        SourceAction::BookmarkDelete => "bookmark delete".to_owned(),
        SourceAction::GitFetch => "git fetch".to_owned(),
        SourceAction::GitPushDryRun => "git push dry-run".to_owned(),
        SourceAction::WorkspaceList => "list".to_owned(),
        SourceAction::WorkspaceLog => "log".to_owned(),
        SourceAction::WorkspaceUpdateStale => "update-stale".to_owned(),
        SourceAction::OperationLog => "op log".to_owned(),
        SourceAction::OperationShow => "op show".to_owned(),
        SourceAction::OperationDiff => "op diff".to_owned(),
        SourceAction::Undo => "undo".to_owned(),
        SourceAction::Redo => "redo".to_owned(),
        SourceAction::UserJjCommand => "command".to_owned(),
        SourceAction::UserExternalCommand => "external command".to_owned(),
        SourceAction::Other(label) => label,
        _ => "unknown".to_owned(),
    }
}

fn command_label(record: &CommandRecord) -> String {
    if record.command.title.is_empty() {
        record.command.spec_preview.clone()
    } else {
        record.command.title.clone()
    }
}

fn result_summary(record: &CommandRecord) -> String {
    if let Some(error) = &record.result.spawn_error {
        return compact(format!("error: {error}"));
    }
    if let Some(status) = record.result.exit_status
        && !status.success
    {
        let status = exit_label(status.code, status.signal);
        if let Some(output) =
            stream_snippet(&record.result.stderr).or_else(|| stream_snippet(&record.result.stdout))
        {
            return compact(format!("{status}: {output}"));
        }
        return status;
    }
    if let Some(stderr) = stream_snippet(&record.result.stderr) {
        return compact(format!("stderr: {stderr}"));
    }
    if let Some(stdout) = stream_snippet(&record.result.stdout) {
        return compact(stdout);
    }
    String::new()
}

fn exit_label(code: Option<i32>, signal: Option<i32>) -> String {
    code.map_or_else(
        || signal.map_or_else(|| "failed".to_owned(), |signal| format!("signal {signal}")),
        |code| format!("exit {code}"),
    )
}

fn stream_snippet(stream: &StreamSummary) -> Option<String> {
    if stream.snippet.trim().is_empty() {
        return None;
    }
    let plain = strip_ansi(&stream.snippet);
    Some(plain.lines().next().unwrap_or("").trim().to_owned())
}

fn compact(text: impl AsRef<str>) -> String {
    let text = text.as_ref().trim();
    if text.chars().count() <= SUMMARY_LIMIT {
        return text.to_owned();
    }

    let mut truncated = text.chars().take(SUMMARY_LIMIT - 3).collect::<String>();
    truncated.push_str("...");
    truncated
}

const fn command_or_title<'a>(command_line: &'a str, title: &'a str) -> &'a str {
    if command_line.is_empty() {
        title
    } else {
        command_line
    }
}

const fn fallback<'a>(value: &'a str, fallback: &'a str) -> &'a str {
    if value.is_empty() { fallback } else { value }
}

fn duration_label(duration: Option<Duration>) -> String {
    duration.map_or_else(
        || "unknown".to_owned(),
        |duration| {
            let millis = duration.as_millis();
            if millis == 0 {
                format!("{} us", duration.as_micros())
            } else {
                format!("{millis} ms")
            }
        },
    )
}

fn clamp_index(index: Option<usize>, len: usize) -> Option<usize> {
    let index = index?;
    if len == 0 {
        None
    } else {
        Some(index.min(len - 1))
    }
}

fn clamp_scroll(scroll_offset: usize, len: usize) -> usize {
    if len == 0 {
        0
    } else {
        scroll_offset.min(len - 1)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::too_many_arguments)]

    use std::time::{Duration, SystemTime};

    use jk_core::{CommandRecordFinish, CommandRecordStart, JjCommandSpec};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;

    #[test]
    fn refs_and_remote_actions_have_visible_history_labels() {
        assert_eq!(
            source_label(SourceView::Bookmarks, SourceAction::BookmarkList),
            "bookmarks bookmark list"
        );
        assert_eq!(
            action_label(SourceAction::GitPushDryRun),
            "git push dry-run"
        );
    }

    #[test]
    fn snapshot_maps_records_newest_first() {
        let snapshot = CommandHistorySnapshot::from_records(history_with_records().records());

        assert_eq!(
            snapshot
                .rows()
                .iter()
                .map(|row| row.command.as_str())
                .collect::<Vec<_>>(),
            vec!["jj status", "jj log"]
        );
        assert_eq!(snapshot.rows()[0].status, "fail");
        assert_eq!(snapshot.rows()[0].source, "log status");
        assert_eq!(snapshot.rows()[0].summary, "exit 1: workspace is stale");
        assert_eq!(
            snapshot.rows()[0].command_line,
            "jj --no-pager --color always status"
        );
        assert_eq!(
            snapshot.rows()[0].operation_id.as_deref(),
            Some("op-status")
        );
        assert_eq!(snapshot.rows()[1].operation_id, None);
    }

    #[test]
    fn reads_jk_makes_for_itself_are_hidden_unless_they_failed() {
        let snapshot = CommandHistorySnapshot::from_records(history_with_records().records());
        let mut view = CommandHistoryView::new(snapshot);
        let commands = |view: &CommandHistoryView| {
            let rows = view.snapshot.rows().iter();
            rows.map(|row| row.command.clone()).collect::<Vec<_>>()
        };
        assert_eq!(commands(&view), ["jj status"]);
        view.toggle_quiet();
        assert_eq!(commands(&view), ["jj status", "jj log"]);
        assert_eq!(view.selected_row().map(|row| row.id), Some(2));
        view.toggle_quiet();
        assert_eq!(commands(&view), ["jj status"]);
    }

    #[test]
    fn output_reads_as_it_would_in_a_shell() {
        let snapshot = CommandHistorySnapshot::from_records(history_with_records().records());
        let output = snapshot.rows()[0].details.rendered();
        assert!(
            output.starts_with("$ jj status\nworkspace is stale\nmore detail\n\nexit 1, "),
            "{output}"
        );
        assert!(output.ends_with(", operation op-status\n"), "{output}");
        // An option the user chose stays.
        let chosen = "jj --no-pager --color always --ignore-working-copy rebase -r abc";
        assert_eq!(typed(chosen), "jj --ignore-working-copy rebase -r abc");
    }

    #[test]
    fn actions_move_and_request_back_refresh_or_quit() {
        let mut view = CommandHistoryView::new(CommandHistorySnapshot::new(vec![
            CommandHistoryRow::new(1, "ok", "log load", "jj log", ""),
            CommandHistoryRow::new(2, "fail", "log status", "jj status", "exit 1"),
        ]));

        assert_eq!(view.selected_row().map(|row| row.id), Some(1));
        assert_eq!(
            view.apply(CommandHistoryAction::Next),
            CommandHistoryActionResult::Continue
        );
        assert_eq!(view.selected_row().map(|row| row.id), Some(2));
        assert_eq!(
            view.apply(CommandHistoryAction::Previous),
            CommandHistoryActionResult::Continue
        );
        assert_eq!(view.selected_row().map(|row| row.id), Some(1));
        assert_eq!(
            view.apply(CommandHistoryAction::Refresh),
            CommandHistoryActionResult::Refresh
        );
        assert_eq!(
            view.apply(CommandHistoryAction::ReturnBack),
            CommandHistoryActionResult::ReturnBack
        );
        assert_eq!(
            view.apply(CommandHistoryAction::Quit),
            CommandHistoryActionResult::Quit
        );
    }

    #[test]
    fn focused_constructor_selects_newest_operation_row() {
        let view =
            CommandHistoryView::new_focused_on_latest_operation(CommandHistorySnapshot::new(vec![
                CommandHistoryRow::new(3, "ok", "log refresh", "jj log", ""),
                CommandHistoryRow::new(2, "ok", "log describe", "jj describe @", "")
                    .with_operation_id(Some("op2".to_owned())),
                CommandHistoryRow::new(1, "ok", "log load", "jj log", "")
                    .with_operation_id(Some("op1".to_owned())),
            ]));

        assert_eq!(view.selected_row().map(|row| row.id), Some(2));
    }

    #[test]
    fn focused_constructor_keeps_newest_row_without_operation_ids() {
        let view =
            CommandHistoryView::new_focused_on_latest_operation(CommandHistorySnapshot::new(vec![
                CommandHistoryRow::new(2, "ok", "log refresh", "jj log", ""),
                CommandHistoryRow::new(1, "ok", "log load", "jj log", ""),
            ]));

        assert_eq!(view.selected_row().map(|row| row.id), Some(2));
    }

    #[test]
    fn open_operation_result_carries_selected_operation_id() {
        let mut view = CommandHistoryView::new(CommandHistorySnapshot::new(vec![
            CommandHistoryRow::new(1, "ok", "log load", "jj log", "")
                .with_operation_id(Some("op-log".to_owned())),
        ]));

        assert_eq!(
            view.apply(CommandHistoryAction::OpenOperation),
            CommandHistoryActionResult::OpenOperation {
                operation_id: "op-log".to_owned()
            }
        );
    }

    #[test]
    fn open_operation_falls_back_to_operation_log_without_id() {
        let mut view =
            CommandHistoryView::new(CommandHistorySnapshot::new(vec![CommandHistoryRow::new(
                1, "ok", "log load", "jj log", "",
            )]));

        assert_eq!(
            view.apply(CommandHistoryAction::OpenOperation),
            CommandHistoryActionResult::OpenOperationLog
        );
    }

    #[test]
    fn open_operation_without_selected_row_is_noop() {
        let mut view = CommandHistoryView::new(CommandHistorySnapshot::new(Vec::new()));

        assert_eq!(
            view.apply(CommandHistoryAction::OpenOperation),
            CommandHistoryActionResult::Continue
        );
    }

    #[test]
    fn copy_command_result_carries_selected_command_line() {
        let mut view = CommandHistoryView::new(CommandHistorySnapshot::new(vec![
            CommandHistoryRow::new(1, "ok", "log load", "jj log", "")
                .with_command_line("jj --no-pager --color always log"),
        ]));

        assert_eq!(
            view.apply(CommandHistoryAction::CopyCommand),
            CommandHistoryActionResult::CopyCommand {
                command_line: "jj --no-pager --color always log".to_owned()
            }
        );
    }

    #[test]
    fn open_details_result_carries_selected_details() {
        let snapshot = CommandHistorySnapshot::from_records(history_with_records().records());
        let mut view = CommandHistoryView::new(snapshot);

        let CommandHistoryActionResult::OpenDetails { details } =
            view.apply(CommandHistoryAction::OpenDetails)
        else {
            panic!("expected details result");
        };
        let details = details.into_snapshot();

        assert_eq!(details.title(), "Command 2");
        assert_eq!(details.target(), "command 2");
        assert!(details.rendered().contains("$ jj status"));
        assert!(
            details
                .rendered()
                .contains("exit 1, 1 ms, operation op-status")
        );
        assert!(details.rendered().contains("workspace is stale"));
    }

    #[test]
    fn basic_render_contains_title_status_source_command_and_summary() {
        let mut view = CommandHistoryView::new(CommandHistorySnapshot::from_records(
            history_with_records().records(),
        ));
        let backend = TestBackend::new(96, 6);
        let mut terminal = match Terminal::new(backend) {
            Ok(terminal) => terminal,
            Err(error) => match error {},
        };

        let draw_result = terminal.draw(|frame| view.render(frame));
        assert!(draw_result.is_ok());

        let rendered = buffer_to_string(terminal.backend().buffer());
        assert!(rendered.contains("jk  command history"), "{rendered}");
        assert!(rendered.contains("$ jj status"), "{rendered}");
        assert!(rendered.contains("exit 1"), "{rendered}");
        assert!(rendered.contains("Esc back"));
    }

    #[test]
    fn render_with_status_shows_copy_feedback() {
        let mut view =
            CommandHistoryView::new(CommandHistorySnapshot::new(vec![CommandHistoryRow::new(
                1, "ok", "log load", "jj log", "",
            )]));
        view.show_status("copied command");
        let backend = TestBackend::new(72, 4);
        let mut terminal = match Terminal::new(backend) {
            Ok(terminal) => terminal,
            Err(error) => match error {},
        };

        let draw_result = terminal.draw(|frame| view.render(frame));
        assert!(draw_result.is_ok());

        let rendered = buffer_to_string(terminal.backend().buffer());
        assert!(rendered.contains("copied command"));
    }

    #[test]
    fn empty_render_explains_history_is_empty() {
        let mut view = CommandHistoryView::new(CommandHistorySnapshot::new(Vec::new()));
        let backend = TestBackend::new(72, 6);
        let mut terminal = match Terminal::new(backend) {
            Ok(terminal) => terminal,
            Err(error) => match error {},
        };

        let draw_result = terminal.draw(|frame| view.render(frame));
        assert!(draw_result.is_ok());

        let rendered = buffer_to_string(terminal.backend().buffer());
        assert!(rendered.contains("You haven't run anything yet."));
    }

    #[test]
    fn snapshot_strips_ansi_from_output_summary() {
        let mut history = jk_core::CommandHistory::new(8);
        append_record(
            &mut history,
            &JjCommandSpec::render_read_only(["log"]),
            SourceView::Log,
            SourceAction::InitialLoad,
            0,
            "\u{1b}[1m\u{1b}[38;5;2m@\u{1b}[0m current\n",
            "",
            None,
        );

        let snapshot = CommandHistorySnapshot::from_records(history.records());

        assert_eq!(snapshot.rows()[0].summary, "@ current");
    }

    fn history_with_records() -> jk_core::CommandHistory {
        let mut history = jk_core::CommandHistory::new(8);
        append_record(
            &mut history,
            &JjCommandSpec::render_read_only(["log"]),
            SourceView::Log,
            SourceAction::InitialLoad,
            0,
            "log output\n",
            "",
            None,
        );
        append_record(
            &mut history,
            &JjCommandSpec::render_read_only(["status"]),
            SourceView::Log,
            SourceAction::OpenStatus,
            1,
            "",
            "workspace is stale\nmore detail\n",
            Some("op-status"),
        );
        history
    }

    fn append_record(
        history: &mut jk_core::CommandHistory,
        spec: &JjCommandSpec,
        view: SourceView,
        action: SourceAction,
        code: i32,
        stdout: &str,
        stderr: &str,
        operation_id: Option<&str>,
    ) {
        let start = CommandRecordStart::from_spec(spec, jk_core::CommandSource::new(view, action))
            .with_started_at(SystemTime::UNIX_EPOCH);
        let mut finish = CommandRecordFinish::from_exit_code(
            code,
            stdout,
            stderr,
            SystemTime::UNIX_EPOCH + Duration::from_millis(1),
        );
        finish.operation_id = operation_id.map(str::to_owned);
        history.append(start, finish);
    }

    fn buffer_to_string(buffer: &ratatui::buffer::Buffer) -> String {
        let area = buffer.area;
        let mut text = String::new();

        for y in area.top()..area.bottom() {
            for x in area.left()..area.right() {
                text.push_str(buffer[(x, y)].symbol());
            }
            text.push('\n');
        }

        text
    }
}
