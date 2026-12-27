//! Generic rendered-output inspection view.

use jk_core::InspectionSnapshot;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::prelude::{Color, Style};
use ratatui::widgets::{Block, Paragraph};

use crate::chrome::{ViewChrome, render_help_overlay};
use crate::keymap::{BindingContext, adaptive_hotbar, help_lines, help_title};
use crate::rendered_log::rendered_text;
use crate::rendered_state::RenderedState;

const COMMAND_OUTPUT_BACKGROUND: Color = Color::Rgb(30, 35, 47);
const COMMAND_METADATA_BACKGROUND: Color = Color::Rgb(58, 72, 90);
const COMMAND_SECTION_BACKGROUND: Color = Color::Rgb(40, 45, 55);
const COMMAND_SUCCESS_BACKGROUND: Color = Color::Rgb(33, 91, 83);
const COMMAND_FAILURE_BACKGROUND: Color = Color::Rgb(120, 45, 50);
const COMMAND_ACTION_BACKGROUND: Color = Color::LightCyan;

/// The effect requested after applying an input action to a rendered inspection view.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum RenderedActionResult {
    /// Continue running the application.
    Continue,

    /// Refresh the rendered output from the data source.
    Refresh,

    /// Return to the previous view.
    ReturnToLog,

    /// Exit the application.
    Quit,
}

/// Input actions understood by a rendered inspection view.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum RenderedAction {
    /// Leave the view unchanged.
    Ignore,

    /// Scroll one line earlier.
    ScrollPrevious,

    /// Scroll one line later.
    ScrollNext,

    /// Scroll one visible page earlier.
    PagePrevious,

    /// Scroll one visible page later.
    PageNext,

    /// Move to the first rendered line.
    First,

    /// Move to the last visible page.
    Last,

    /// Search rendered lines for text.
    Search(String),

    /// Jump to the next search match.
    SearchNext,

    /// Jump to the previous search match.
    SearchPrevious,

    /// Toggle mode-specific help.
    ToggleHelp,

    /// Refresh the rendered output.
    Refresh,

    /// Return to the previous view.
    ReturnToLog,

    /// Quit the TUI.
    Quit,
}

/// Interactive view for read-only `jj` output such as `show` and `status`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RenderedView {
    state: RenderedState,
    status_message: Option<String>,
    help_visible: bool,
    body_style: RenderedBodyStyle,
    literal_title: bool,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum RenderedBodyStyle {
    #[default]
    Plain,
    CommandOutput,
}

impl RenderedView {
    /// Creates a view with the initial snapshot loaded.
    #[must_use]
    pub fn new(snapshot: InspectionSnapshot) -> Self {
        Self {
            state: RenderedState::new(snapshot),
            status_message: None,
            help_visible: false,
            body_style: RenderedBodyStyle::Plain,
            literal_title: false,
        }
    }

    /// Creates a borderless command-result view with color-backed semantic regions.
    #[must_use]
    pub fn command_output(snapshot: InspectionSnapshot) -> Self {
        Self {
            body_style: RenderedBodyStyle::CommandOutput,
            ..Self::new(snapshot)
        }
    }

    /// Creates a command-result view for an external command, keeping its program name in the
    /// title.
    #[must_use]
    pub fn external_command_output(snapshot: InspectionSnapshot) -> Self {
        Self {
            literal_title: true,
            ..Self::command_output(snapshot)
        }
    }

    /// Creates a view that starts in an error state for an unloaded target.
    #[must_use]
    pub fn from_error(target: impl Into<String>, title: impl Into<String>, error: String) -> Self {
        let snapshot = InspectionSnapshot::new(target, "").with_title(title);
        let mut view = Self::new(snapshot);
        view.show_error(error);
        view
    }

    /// Replaces rendered output after a successful refresh.
    pub fn refresh(&mut self, snapshot: InspectionSnapshot) {
        self.state.refresh(snapshot);
        self.status_message = None;
    }

    /// Shows an integration error without replacing the current body.
    pub fn show_error(&mut self, error: impl Into<String>) {
        self.status_message = Some(error.into());
    }

    /// Applies a single input action.
    #[must_use]
    pub fn apply(&mut self, action: RenderedAction) -> RenderedActionResult {
        match action {
            RenderedAction::Ignore => {}
            RenderedAction::ScrollPrevious => {
                self.state.scroll_previous_line();
            }
            RenderedAction::ScrollNext => {
                self.state.scroll_next_line();
            }
            RenderedAction::PagePrevious => {
                self.state.select_page_previous();
            }
            RenderedAction::PageNext => {
                self.state.select_page_next();
            }
            RenderedAction::First => {
                self.state.select_first();
            }
            RenderedAction::Last => {
                self.state.select_last();
            }
            RenderedAction::Search(query) => {
                self.state.search(&query, self.status_message.as_deref());
            }
            RenderedAction::SearchNext => {
                self.state.search_next();
            }
            RenderedAction::SearchPrevious => {
                self.state.search_previous();
            }
            RenderedAction::ToggleHelp => {
                self.help_visible = !self.help_visible;
            }
            RenderedAction::Refresh => return RenderedActionResult::Refresh,
            RenderedAction::ReturnToLog => return RenderedActionResult::ReturnToLog,
            RenderedAction::Quit if self.help_visible => {
                self.help_visible = false;
            }
            RenderedAction::Quit => return RenderedActionResult::Quit,
        }
        RenderedActionResult::Continue
    }

    /// Renders the inspection view.
    pub fn render(&mut self, frame: &mut Frame<'_>) {
        let area = frame.area();
        self.render_area(frame, area, None);
    }

    /// Renders the inspection view with a temporary status-line override.
    pub fn render_with_status(&mut self, frame: &mut Frame<'_>, status: &str) {
        let area = frame.area();
        self.render_area(frame, area, Some(status));
    }

    /// Renders the inspection view with a caller-owned centered overlay.
    pub fn render_with_overlay(&mut self, frame: &mut Frame<'_>, title: &str, lines: &[String]) {
        let area = frame.area();
        self.render_area(frame, area, None);
        let areas = ViewChrome::layout(area);
        render_help_overlay(frame, areas.content, title, lines);
    }

    fn render_area(&mut self, frame: &mut Frame<'_>, area: Rect, status_override: Option<&str>) {
        let mut areas = ViewChrome::layout(area);
        let whole = areas.content;
        if crate::surface::has_tints() {
            // Text starts in the same column on every screen.
            areas.content = crate::selected_row::interaction_areas(whole).1;
        }
        self.state
            .set_viewport_height(usize::from(areas.content.height));

        let search_status = self.state.search_status();
        let mut fallback_status = adaptive_hotbar(BindingContext::Inspection, areas.status_width());
        if self.body_style == RenderedBodyStyle::CommandOutput {
            fallback_status = format!("e edit  : command  {fallback_status}");
        }
        let status = status_override
            .or(self.status_message.as_deref())
            .or(search_status.as_deref())
            .unwrap_or(&fallback_status);
        let chrome =
            ViewChrome::new(self.state.title(), status).with_literal_title(self.literal_title);
        chrome.render(frame, areas);

        let body = self.state.visible_body(self.status_message.as_deref());
        if self.body_style == RenderedBodyStyle::CommandOutput {
            render_command_output_regions(frame, whole, &body, self.state.scroll_offset());
        }
        let paragraph = Paragraph::new(rendered_text(&body)).scroll((
            u16::try_from(self.state.scroll_offset()).unwrap_or(u16::MAX),
            0,
        ));
        frame.render_widget(paragraph, areas.content);
        crate::surface::band_file_headings(frame, areas.content);

        if self.help_visible {
            render_help_overlay(
                frame,
                areas.content,
                help_title(BindingContext::Inspection),
                &help_lines(BindingContext::Inspection),
            );
        }
    }
}

fn render_command_output_regions(
    frame: &mut Frame<'_>,
    area: Rect,
    body: &str,
    scroll_offset: usize,
) {
    frame.render_widget(
        Block::default().style(if crate::surface::has_tints() {
            Style::new()
        } else {
            Style::new().fg(Color::White).bg(COMMAND_OUTPUT_BACKGROUND)
        }),
        area,
    );

    for (row, line) in body
        .lines()
        .skip(scroll_offset)
        .take(usize::from(area.height))
        .enumerate()
    {
        let index = scroll_offset + row;
        let style = if index == 0 && line.starts_with("$ ") {
            Some(crate::surface::band())
        } else if index == 1 && (line.starts_with("exit ") || line.starts_with("signal ")) {
            Some(Style::new().fg(Color::White).bg(COMMAND_FAILURE_BACKGROUND))
        } else {
            command_output_region_style(line)
        };
        let Some(style) = style else {
            continue;
        };
        let y = area
            .y
            .saturating_add(u16::try_from(row).unwrap_or(u16::MAX));
        frame.render_widget(
            Block::default().style(style),
            Rect::new(area.x, y, area.width, 1),
        );
    }
}

fn command_output_region_style(line: &str) -> Option<Style> {
    if line.starts_with("Command:") {
        return Some(
            Style::new()
                .fg(Color::White)
                .bg(COMMAND_METADATA_BACKGROUND),
        );
    }
    if line == "Status: success" {
        return Some(Style::new().fg(Color::White).bg(COMMAND_SUCCESS_BACKGROUND));
    }
    if line.starts_with("Status:") {
        return Some(Style::new().fg(Color::White).bg(COMMAND_FAILURE_BACKGROUND));
    }
    if matches!(line, "Stdout:" | "Stderr:" | "Spawn error:") {
        return Some(Style::new().fg(Color::White).bg(COMMAND_SECTION_BACKGROUND));
    }
    if line.starts_with("Actions:") {
        return Some(Style::new().fg(Color::Black).bg(COMMAND_ACTION_BACKGROUND));
    }
    None
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;

    #[test]
    fn refresh_and_return_actions_request_outer_loop_effects() {
        let mut view = RenderedView::new(snapshot("aaa", "first\n"));

        assert_eq!(
            view.apply(RenderedAction::Refresh),
            RenderedActionResult::Refresh
        );
        assert_eq!(
            view.apply(RenderedAction::ReturnToLog),
            RenderedActionResult::ReturnToLog
        );
        assert_eq!(view.apply(RenderedAction::Quit), RenderedActionResult::Quit);
    }

    #[test]
    fn refresh_errors_replace_status_without_replacing_body() {
        let mut view = RenderedView::new(snapshot("aaa", "first line\n"));
        view.show_error("jj failed");
        let backend = TestBackend::new(48, 4);
        let mut terminal = match Terminal::new(backend) {
            Ok(terminal) => terminal,
            Err(error) => match error {},
        };

        let draw_result = terminal.draw(|frame| view.render(frame));
        assert!(draw_result.is_ok());

        let rendered = buffer_to_string(terminal.backend().buffer());
        assert!(rendered.contains("first line"));
        assert!(buffer_line(terminal.backend().buffer(), 3).contains("jj failed"));

        view.refresh(snapshot("aaa", "second line\n"));
        let draw_result = terminal.draw(|frame| view.render(frame));
        assert!(draw_result.is_ok());

        let rendered = buffer_to_string(terminal.backend().buffer());
        assert!(rendered.contains("second line"));
        assert!(buffer_line(terminal.backend().buffer(), 3).contains("r refresh"));
    }

    #[test]
    fn initial_error_renders_retryable_message() {
        let mut view = RenderedView::from_error(
            "missing",
            "jj show missing",
            "Revision missing doesn't exist".to_owned(),
        );
        let backend = TestBackend::new(72, 8);
        let mut terminal = match Terminal::new(backend) {
            Ok(terminal) => terminal,
            Err(error) => match error {},
        };

        let draw_result = terminal.draw(|frame| view.render(frame));
        assert!(draw_result.is_ok());

        let rendered = buffer_to_string(terminal.backend().buffer());
        assert!(rendered.contains("Unable to load inspection for missing."));
        assert!(rendered.contains("Revision missing doesn't exist"));
        assert!(rendered.contains("Press r to retry"));
    }

    #[test]
    fn search_status_replaces_default_status_after_search() {
        let mut view = RenderedView::new(snapshot("aaa", "alpha\nbeta\nalpha\n"));
        let _ = view.apply(RenderedAction::Search("alpha".to_owned()));
        let backend = TestBackend::new(64, 5);
        let mut terminal = match Terminal::new(backend) {
            Ok(terminal) => terminal,
            Err(error) => match error {},
        };

        let draw_result = terminal.draw(|frame| view.render(frame));
        assert!(draw_result.is_ok());

        assert!(buffer_line(terminal.backend().buffer(), 4).contains("/alpha  1/2"));
    }

    #[test]
    fn help_action_shows_inspection_specific_keys() {
        let mut view = RenderedView::new(snapshot("aaa", "alpha\n"));
        let _ = view.apply(RenderedAction::ToggleHelp);
        let backend = TestBackend::new(72, 18);
        let mut terminal = match Terminal::new(backend) {
            Ok(terminal) => terminal,
            Err(error) => match error {},
        };

        let draw_result = terminal.draw(|frame| view.render(frame));
        assert!(draw_result.is_ok());

        let rendered = buffer_to_string(terminal.backend().buffer());
        assert!(rendered.contains("Inspection keys"));
        assert!(rendered.contains("Move and find:"));
        assert!(rendered.contains("search, next, previous"));
        assert!(!rendered.contains('│'));
        assert!(!rendered.contains('┌'));
    }

    #[test]
    fn command_output_uses_borderless_color_regions() {
        let snapshot = InspectionSnapshot::new(
            "printf",
            "Command: printf hello\nStatus: success\n\nStdout:\nhello\n\nStderr:\n<empty>\n\nActions: e edit/retry command\n",
        )
        .with_title("printf hello");
        let mut view = RenderedView::command_output(snapshot);
        let backend = TestBackend::new(48, 13);
        let mut terminal = match Terminal::new(backend) {
            Ok(terminal) => terminal,
            Err(error) => match error {},
        };

        let draw_result = terminal.draw(|frame| view.render(frame));
        assert!(draw_result.is_ok());

        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(47, 1)].bg, COMMAND_METADATA_BACKGROUND);
        assert_eq!(buffer[(47, 2)].bg, COMMAND_SUCCESS_BACKGROUND);
        assert_eq!(buffer[(47, 4)].bg, COMMAND_SECTION_BACKGROUND);
        assert_eq!(buffer[(47, 10)].bg, COMMAND_ACTION_BACKGROUND);
        assert!(!buffer_to_string(buffer).contains('│'));
    }

    #[test]
    fn only_external_command_output_keeps_jj_in_the_title() {
        let snapshot = InspectionSnapshot::new("jj log", "").with_title("jj log");
        for (mut view, expected) in [
            (RenderedView::command_output(snapshot.clone()), " jk  log "),
            (
                RenderedView::external_command_output(snapshot),
                " jk  jj log ",
            ),
        ] {
            let mut terminal = Terminal::new(TestBackend::new(32, 8)).expect("terminal");
            terminal.draw(|frame| view.render(frame)).expect("draw");
            assert!(buffer_line(terminal.backend().buffer(), 0).starts_with(expected));
        }
    }

    #[test]
    fn colored_command_output_keeps_panel_colors_after_ansi_resets() {
        let snapshot = InspectionSnapshot::new(
            "jj log",
            "Command: jj log\nStatus: success\n\nStdout:\n\u{1b}[31mred\u{1b}[0m plain \u{1b}[44mblue\u{1b}[49m end\n",
        )
        .with_title("jj log");
        let mut view = RenderedView::command_output(snapshot);
        let mut terminal = Terminal::new(TestBackend::new(32, 8)).expect("terminal");

        terminal.draw(|frame| view.render(frame)).expect("draw");

        let buffer = terminal.backend().buffer();
        assert!(buffer_line(buffer, 5).starts_with("red plain blue end"));
        assert_eq!(buffer[(0, 5)].fg, Color::Red);
        assert_eq!(buffer[(0, 5)].bg, COMMAND_OUTPUT_BACKGROUND);
        assert_eq!(buffer[(4, 5)].fg, Color::White);
        assert_eq!(buffer[(4, 5)].bg, COMMAND_OUTPUT_BACKGROUND);
        assert_eq!(buffer[(10, 5)].bg, Color::Blue);
        assert_eq!(buffer[(15, 5)].bg, COMMAND_OUTPUT_BACKGROUND);
    }

    #[test]
    fn failed_command_status_uses_destructive_region_color() {
        let snapshot = InspectionSnapshot::new(
            "false",
            "Command: false\nStatus: exit 1\n\nStdout:\n<empty>\n",
        )
        .with_title("false");
        let mut view = RenderedView::command_output(snapshot);
        let backend = TestBackend::new(32, 8);
        let mut terminal = match Terminal::new(backend) {
            Ok(terminal) => terminal,
            Err(error) => match error {},
        };

        let draw_result = terminal.draw(|frame| view.render(frame));
        assert!(draw_result.is_ok());

        assert_eq!(
            terminal.backend().buffer()[(31, 2)].bg,
            COMMAND_FAILURE_BACKGROUND
        );
    }

    fn snapshot(target: &str, rendered: &str) -> InspectionSnapshot {
        InspectionSnapshot::new(target, rendered).with_title(format!("jj show {target}"))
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

    fn buffer_line(buffer: &ratatui::buffer::Buffer, y: u16) -> String {
        let area = buffer.area;
        let mut text = String::new();

        for x in area.left()..area.right() {
            text.push_str(buffer[(x, y)].symbol());
        }

        text
    }
}
