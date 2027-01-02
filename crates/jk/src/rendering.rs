use jk_tui::command_discovery::{BindingContext, help_page, overlay_line};
use jk_tui::command_preview_view::CommandPreviewView;
use jk_tui::styles::{dialog, dialog_accent};
use ratatui::layout::Rect;
use ratatui::prelude::{Line, Span};
use ratatui::widgets::{Clear, Paragraph, Wrap};

use crate::command_mode::{external_command_lines, jj_command_lines};
use crate::menus::{diff_file_list_lines, diff_format_lines, menu_lines, template_selector_lines};
use crate::state::{AppState, AppView, BookmarkMutationField, BookmarkMutationKind, InputMode};

/// The title of the list of keys.
const HELP: &str = "Help";

pub fn render_app(frame: &mut ratatui::Frame<'_>, state: &mut AppState) {
    jk_tui::split::limit_list(None);
    render_screen(frame, state);
    if let Some(row) = jk_tui::split::covered_from() {
        // An empty row keeps a selection at the end of the list apart from the panel's heading.
        jk_tui::split::limit_list(Some(row.saturating_sub(1)));
        frame.buffer_mut().reset();
        render_screen(frame, state);
        jk_tui::split::limit_list(None);
    }
}

fn render_screen(frame: &mut ratatui::Frame<'_>, state: &mut AppState) {
    let mode = state.modes.active().cloned();
    let is_log = matches!(state.views.active(), AppView::Log(_));
    jk_tui::command_discovery::set_first_screen(!state.views.has_parent());
    match &mode {
        Some(
            InputMode::RebaseDestination { .. }
            | InputMode::SquashDestination { .. }
            | InputMode::Recovery { .. }
            | InputMode::AbandonConfirmation { .. },
        ) if is_log => {
            render_in_graph(frame, state);
            render_toast(frame, state);
            return;
        }
        Some(InputMode::Search { query }) => render_view(frame, state, Some(query)),
        _ => render_view(frame, state, None),
    }
    // Everything else is drawn over the screen it was opened from, which stays as it was.
    let Some(mode) = &mode else {
        render_toast(frame, state);
        return;
    };
    if let Some(prompt) = Prompt::new(mode).filter(|_| jk_tui::surface::has_tints()) {
        prompt.render(frame);
        return;
    }
    render_over_view(frame, state, mode);
    render_toast(frame, state);
}

/// Draws the active screen, with the text being typed for a search on its bottom row.
fn render_view(frame: &mut ratatui::Frame<'_>, state: &mut AppState, search: Option<&str>) {
    let view = state.views.active_mut();
    if let Some(context) = state.reader.context(view) {
        jk_tui::split::set_list(None);
        state.reader.render_zoomed(frame, context);
        return;
    }
    jk_tui::split::set_list(state.reader.list_size(view));
    if state.reader.hides_answer(view) {
        jk_tui::split::answer_hidden();
    }
    let search = search.map(|query| format!("/{query}▏"));
    match (view, search) {
        (AppView::Log(view), Some(search)) => view.render_with_status(frame, &search),
        (AppView::Log(view), None) => view.render(frame),
        (AppView::Diff { view, .. }, Some(search)) => view.render_with_status(frame, &search),
        (AppView::Diff { view, .. }, None) => view.render(frame),
        (AppView::Bookmarks { view }, _) => view.render(frame),
        (AppView::Workspaces { view }, _) => view.render(frame),
        (AppView::CommandHistory { view }, _) => view.render(frame),
        (AppView::OperationLog { view }, _) => view.render(frame),
        (view, search) => {
            if let Some(view) = view.rendered_mut() {
                match search {
                    Some(search) => view.render_with_status(frame, &search),
                    None => view.render(frame),
                }
            }
        }
    }
    state.reader.render(frame);
}

/// Draws a choice that is made in the graph, or that the graph shows the outcome of.
fn render_in_graph(frame: &mut ratatui::Frame<'_>, state: &mut AppState) {
    jk_tui::split::set_list(state.reader.list_size(state.views.active()));
    if state.reader.hides_answer(state.views.active()) {
        jk_tui::split::answer_hidden();
    }
    let AppView::Log(log) = state.views.active_mut() else {
        return;
    };
    match state.modes.active_mut() {
        Some(InputMode::RebaseDestination { pending }) => {
            if jk_tui::surface::has_tints() {
                pending.render_in_graph(frame, log, &state.forecaster);
            } else {
                log.render(frame);
                clear_overlay_status_row(frame);
                pending.render(frame);
            }
        }
        Some(InputMode::SquashDestination { pending }) => {
            pending.render(frame, log, &state.forecaster);
        }
        Some(InputMode::Recovery { pending }) => {
            pending.render(frame, log, &state.forecaster);
        }
        Some(InputMode::AbandonConfirmation { dialog, .. }) => {
            let mut notes = Vec::new();
            match state.forecaster.any() {
                Some(Ok(forecast)) => {
                    notes.extend(
                        forecast
                            .said
                            .iter()
                            .filter(|line| line.starts_with("Deleted bookmarks"))
                            .chain(&forecast.conflicts)
                            .cloned(),
                    );
                    forecast.log.render_choosing(frame, &forecast.parts, None);
                }
                _ => log.render(frame),
            }
            clear_overlay_status_row(frame);
            dialog.set_notes(notes);
            dialog.render(frame);
        }
        _ => {}
    }
}

/// Draws a menu, a prompt, or a question over the active screen.
fn render_over_view(frame: &mut ratatui::Frame<'_>, state: &mut AppState, mode: &InputMode) {
    let (title, lines) = match mode {
        InputMode::Menu {
            menu,
            context,
            selected,
        } => (
            menu.title().to_owned(),
            menu_lines(*menu, *context, *selected),
        ),
        InputMode::DiffFormats { selected } => {
            let AppView::Diff { query, .. } = state.views.active() else {
                return;
            };
            let lines = diff_format_lines(*selected, query.format());
            ("Diff format".to_owned(), lines)
        }
        InputMode::DiffFileList { selected } => {
            let AppView::Diff { view, .. } = state.views.active() else {
                return;
            };
            let lines = diff_file_list_lines(view, *selected);
            ("Diff files".to_owned(), lines)
        }
        InputMode::LogTemplate { options, selected } => {
            let lines = template_selector_lines(options, *selected);
            ("Log template".to_owned(), lines)
        }
        InputMode::JjCommand { input, error } => {
            let lines = jj_command_lines(input, error.as_deref());
            ("jj command".to_owned(), lines)
        }
        InputMode::ExternalCommand { input, error } => {
            let lines = external_command_lines(input, error.as_deref());
            ("external command".to_owned(), lines)
        }
        InputMode::RemotePicker {
            names,
            selected,
            bookmark,
        } => {
            let title = bookmark.as_ref().map_or_else(
                || "Fetch from remote".to_owned(),
                |name| format!("Push dry-run: {name}"),
            );
            let lines = remote_picker_lines(names, *selected, frame.area().height);
            (title, lines)
        }
        InputMode::BookmarkMutation {
            kind,
            name,
            revision,
            field,
            error,
        } => (
            "Bookmark mutation".to_owned(),
            bookmark_mutation_lines(*kind, name, revision, *field, error.as_deref()),
        ),
        _ => {
            render_dialog(frame, state);
            return;
        }
    };
    render_mode_overlay(frame, &title, &lines);
}

/// Draws the modes that keep something about how they were drawn.
fn render_dialog(frame: &mut ratatui::Frame<'_>, state: &mut AppState) {
    match state.modes.active_mut() {
        Some(InputMode::Help { context, offset }) => render_help(frame, *context, offset),
        Some(InputMode::RunOptions { dialog }) => {
            clear_overlay_status_row(frame);
            dialog.render(frame);
        }
        Some(InputMode::DescribeMessage { rev, message }) => {
            clear_overlay_status_row(frame);
            message.render(frame, rev);
        }
        Some(InputMode::WorkspaceLifecycle { dialog }) => {
            clear_overlay_status_row(frame);
            dialog.render(frame);
        }
        Some(InputMode::CommandPreview { pending }) => {
            clear_overlay_status_row(frame);
            let preview = CommandPreviewView::new(pending.preview.clone())
                .with_status(pending.copy_status.clone())
                .with_details(pending.details.clone())
                .with_run_options(crate::run_options::available(&pending.preview.spec));
            pending.can_confirm = preview.can_confirm(frame.area());
            pending.max_scroll = preview.max_scroll(frame.area());
            pending.scroll = pending.scroll.min(pending.max_scroll);
            preview.with_scroll(pending.scroll).render(frame);
        }
        _ => {}
    }
}

/// A command being typed at `:` or `!`.
struct Prompt {
    sign: char,
    input: String,
    /// What to type, until something is.
    placeholder: &'static str,
    error: Option<String>,
}

impl Prompt {
    fn new(mode: &InputMode) -> Option<Self> {
        let (sign, input, error, placeholder) = match mode {
            InputMode::JjCommand { input, error } => (':', input, error, "a jj command"),
            InputMode::ExternalCommand { input, error } => (
                '!',
                input,
                error,
                "a program and its arguments, without a shell",
            ),
            _ => return None,
        };
        Some(Self {
            sign,
            input: input.clone(),
            placeholder,
            error: error.clone(),
        })
    }

    /// Takes only the rows that the text needs, above the keys.
    fn render(&self, frame: &mut ratatui::Frame<'_>) {
        let mut typed = vec![
            Span::styled(format!("{} ", self.sign), dialog_accent()),
            Span::raw(format!("{}▏", self.input)),
        ];
        if self.input.is_empty() {
            let hint = Span::styled(self.placeholder, jk_tui::surface::supporting());
            typed.push(hint);
        }
        let mut lines = vec![Line::from(typed)];
        if let Some(error) = &self.error {
            lines.push(Line::from(format!("error: {error}")));
        }
        let text = Paragraph::new(lines).wrap(Wrap { trim: false });
        let width = frame.area().width.saturating_sub(6).max(1);
        let height = u16::try_from(text.line_count(width)).unwrap_or(u16::MAX);
        let area = jk_tui::surface::open_prompt(frame, height);
        frame.render_widget(text, area);
        let keys = "enter run   Ctrl-u clear   backspace edit   esc cancel";
        jk_tui::surface::show_hints(frame, jk_tui::chrome::overlay_hints(keys));
    }
}

fn render_toast(frame: &mut ratatui::Frame<'_>, state: &mut AppState) {
    let Some(message) = state.toast_message() else {
        return;
    };
    let area = frame.area();
    if area.width < 12 || area.height < 3 {
        return;
    }
    let label = format!("✓ {message}");
    let width = u16::try_from(Span::raw(&label).width().saturating_add(2))
        .unwrap_or(u16::MAX)
        .min(area.width);
    let toast = Rect::new(
        area.right().saturating_sub(width),
        area.bottom() - 2,
        width,
        1,
    );
    frame.render_widget(Clear, toast);
    frame.render_widget(Paragraph::new(label).style(dialog()), toast);
}

fn remote_picker_lines(names: &[String], selected: usize, height: u16) -> Vec<String> {
    let visible = usize::from(height.saturating_sub(8)).max(1);
    let start = selected.saturating_sub(visible.saturating_sub(1));
    let end = start.saturating_add(visible).min(names.len());
    let mut lines = names
        .iter()
        .enumerate()
        .take(end)
        .skip(start)
        .map(|(index, name)| format!("{} {name}", if index == selected { ">" } else { " " }))
        .collect::<Vec<_>>();
    if names.len() > visible {
        lines.push(format!("{}–{} of {} remotes", start + 1, end, names.len()));
    } else {
        lines.push(String::new());
    }
    lines.push("j/k move   enter preview   esc cancel".to_owned());
    lines
}

fn bookmark_mutation_lines(
    kind: BookmarkMutationKind,
    name: &str,
    revision: &str,
    field: BookmarkMutationField,
    error: Option<&str>,
) -> Vec<String> {
    let operation = match kind {
        BookmarkMutationKind::Create => "create",
        BookmarkMutationKind::Move => "move",
    };
    let mut lines = vec![
        format!("Operation: bookmark {operation}"),
        format!(
            "{} Name: {name}",
            if field == BookmarkMutationField::Name {
                ">"
            } else {
                " "
            }
        ),
        format!(
            "{} Revision: {revision}",
            if field == BookmarkMutationField::Revision {
                ">"
            } else {
                " "
            }
        ),
        String::new(),
    ];
    if let Some(error) = error {
        lines.push(error.to_owned());
    }
    lines.push(
        match kind {
            BookmarkMutationKind::Create => "tab field   enter preview   esc cancel",
            BookmarkMutationKind::Move => "enter preview   esc cancel",
        }
        .to_owned(),
    );
    lines
}

/// Draws the keys of a screen, and keeps the first row shown in range.
fn render_help(frame: &mut ratatui::Frame<'_>, context: BindingContext, offset: &mut usize) {
    let width = help_width(frame);
    // A heading and the rows around it, and the title and bottom rows of the screen.
    let height = usize::from(frame.area().height.saturating_sub(5)).max(1);
    let (lines, first) = help_page(context, *offset, width, height);
    *offset = first;
    // Sized from all of it, so that it stays put while different rows scroll into view.
    let (all, _) = help_page(context, 0, width, usize::MAX);
    let overlay = render_mode_overlay_with_sizing(frame, HELP, &lines, &all);
    if let Some(overlay) = overlay
        && lines.len() < all.len()
    {
        // The title and a gap come before the keys, and the count of rows after them.
        let shown = u16::try_from(lines.len() - 1).unwrap_or(u16::MAX);
        let body = Rect {
            y: overlay.y + 2,
            width: overlay.width.saturating_sub(2),
            height: shown.min(overlay.height.saturating_sub(2)),
            ..overlay
        };
        jk_tui::scrollbar::in_panel(frame, body, all.len(), first);
    }
}

fn clear_overlay_status_row(frame: &mut ratatui::Frame<'_>) {
    // A docked panel has already put its keys there.
    if jk_tui::surface::has_tints() {
        return;
    }
    use ratatui::layout::Rect;
    use ratatui::widgets::Clear;

    let area = frame.area();
    if area.is_empty() {
        return;
    }

    let status_row = Rect {
        x: area.x,
        y: area.y.saturating_add(area.height.saturating_sub(1)),
        width: area.width,
        height: 1,
    };
    frame.render_widget(Clear, status_row);
    frame
        .buffer_mut()
        .set_style(status_row, jk_tui::surface::bar());
}

fn help_width(frame: &ratatui::Frame<'_>) -> usize {
    let area_width = usize::from(frame.area().width);
    if area_width < 120 {
        return area_width.saturating_sub(4);
    }

    area_width
        .saturating_mul(9)
        .saturating_div(10)
        .min(132)
        .saturating_sub(4)
}

fn render_mode_overlay(
    frame: &mut ratatui::Frame<'_>,
    title: &str,
    lines: &[String],
) -> Option<Rect> {
    render_mode_overlay_with_sizing(frame, title, lines, lines)
}

fn render_mode_overlay_with_sizing(
    frame: &mut ratatui::Frame<'_>,
    title: &str,
    lines: &[String],
    sizing_lines: &[String],
) -> Option<Rect> {
    use ratatui::layout::Rect;
    use ratatui::prelude::Text;
    use ratatui::widgets::{Paragraph, Wrap};

    let area = frame.area();
    if area.is_empty() {
        return None;
    }

    clear_overlay_status_row(frame);

    let content = Rect {
        x: area.x,
        y: area.y.saturating_add(1),
        width: area.width,
        height: area.height.saturating_sub(2),
    };
    let width = u16::try_from(overlay_width(title, sizing_lines, content.width))
        .unwrap_or(u16::MAX)
        .min(content.width);
    let text = Text::from(
        lines
            .iter()
            .map(|line| overlay_line(line))
            .collect::<Vec<_>>(),
    );
    let paragraph = Paragraph::new(text)
        .style(dialog())
        .wrap(Wrap { trim: false });
    let height = u16::try_from(paragraph.line_count(width.saturating_sub(4).max(1)) + 3)
        .unwrap_or(u16::MAX)
        .min(content.height);
    let overlay = Rect {
        x: content.x + content.width.saturating_sub(width) / 2,
        y: content.y + content.height.saturating_sub(height) / 2,
        width,
        height,
    };
    let overlay = jk_tui::surface::open_panel(frame, overlay);
    let hints = lines
        .last()
        .filter(|line| line.to_lowercase().contains("esc ") || line.contains("close"));
    let docked = hints.is_some_and(|line| {
        jk_tui::surface::show_hints(frame, jk_tui::chrome::overlay_hints(line))
    });
    if title == HELP && !docked {
        let keys = "j/k scroll   esc close";
        jk_tui::surface::show_hints(frame, jk_tui::chrome::overlay_hints(keys));
    }
    let header = Rect::new(
        overlay.x.saturating_add(2),
        overlay.y,
        overlay.width.saturating_sub(4),
        overlay.height.min(1),
    );
    frame.render_widget(Paragraph::new(title).style(dialog_accent()), header);
    let body = Rect::new(
        overlay.x.saturating_add(2),
        overlay.y.saturating_add(2),
        overlay.width.saturating_sub(4),
        overlay.height.saturating_sub(3),
    );
    frame.render_widget(paragraph, body);
    if docked {
        let row = Rect::new(body.x, body.bottom().saturating_sub(1), body.width, 1);
        frame.render_widget(ratatui::widgets::Clear, row);
        frame.buffer_mut().set_style(row, dialog());
    }
    jk_tui::surface::fill_candidate(frame, overlay);
    Some(overlay)
}

fn overlay_width(title: &str, lines: &[String], area_width: u16) -> usize {
    let display_title = if title == "Command discovery" {
        "Help"
    } else {
        title
    };
    lines
        .iter()
        .map(|line| Span::raw(line).width())
        .chain(std::iter::once(Span::raw(display_title).width()))
        .max()
        .unwrap_or(0)
        .saturating_add(4)
        .min(132)
        .min(usize::from(area_width))
}

#[cfg(test)]
mod tests {
    #[test]
    fn remote_picker_scrolls_selection_without_hiding_controls() {
        let names = (0..40)
            .map(|index| format!("remote-{index}"))
            .collect::<Vec<_>>();
        for height in [16, 24, 40, 50] {
            for selected in [0, 20, 39] {
                let lines = super::remote_picker_lines(&names, selected, height);
                assert!(
                    lines
                        .iter()
                        .any(|line| line == &format!("> remote-{selected}"))
                );
                assert_eq!(
                    lines.last().map(String::as_str),
                    Some("j/k move   enter preview   esc cancel")
                );
                assert!(lines.len() + 6 <= usize::from(height));
            }
        }
    }
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;

    #[test]
    fn a_prompt_takes_only_the_rows_it_needs() {
        let rows = |input: &str, error: Option<&str>| {
            let mode = InputMode::JjCommand {
                input: input.to_owned(),
                error: error.map(str::to_owned),
            };
            let prompt = Prompt::new(&mode).expect("a prompt");
            let mut terminal = Terminal::new(TestBackend::new(40, 10)).expect("a terminal");
            let mut above = 0;
            terminal
                .draw(|frame| {
                    let area = frame.area();
                    let screen = vec![Line::from("x".repeat(40)); 10];
                    frame.render_widget(Paragraph::new(screen), area);
                    prompt.render(frame);
                    let buffer = frame.buffer_mut();
                    above = (0..10)
                        .take_while(|y| buffer[(0, *y)].symbol() == "x")
                        .count();
                })
                .expect("a frame");
            // The last row is for the keys.
            (9 - above, terminal.backend().to_string())
        };
        let (height, screen) = rows("bookmark list", None);
        assert_eq!(height, 1);
        assert!(screen.contains(": bookmark list▏"));
        assert!(rows("", None).1.contains("a jj command"));
        assert_eq!(rows("nope", Some("unclosed quote")).0, 2);
        assert_eq!(rows(&"log ".repeat(12), None).0, 2);
    }

    #[test]
    fn preview_owns_controls_until_closed_in_log_and_bookmarks() {
        use jk_core::{JjCommandSpec, SafetyClass};
        use jk_tui::bookmark_view::{BookmarkView, BookmarkViewSnapshot};

        use crate::mutation_preview::PendingCommandPreview;
        use crate::test_support::{buffer_line, log_app_view};

        for app_view in [
            log_app_view("change"),
            AppView::Bookmarks {
                view: BookmarkView::new(BookmarkViewSnapshot::new(Vec::new())),
            },
        ] {
            let mut state = AppState::new(app_view);
            let preview = JjCommandSpec::confirm_mutation(
                [
                    "describe",
                    "--message",
                    "review before changing the description",
                ],
                SafetyClass::LocalRewrite,
            )
            .command_preview();
            state.modes.push(InputMode::CommandPreview {
                pending: PendingCommandPreview::describe(preview),
            });
            let mut terminal = Terminal::new(TestBackend::new(80, 24)).expect("terminal");
            terminal
                .draw(|frame| render_app(frame, &mut state))
                .expect("preview");
            assert!(
                buffer_line(terminal.backend().buffer(), 23)
                    .trim()
                    .is_empty()
            );

            let mut narrow = Terminal::new(TestBackend::new(40, 8)).expect("narrow terminal");
            narrow
                .draw(|frame| render_app(frame, &mut state))
                .expect("narrow preview");
            let text = narrow
                .backend()
                .buffer()
                .content()
                .iter()
                .map(ratatui::buffer::Cell::symbol)
                .collect::<String>();
            assert!(text.contains("enter run  y copy  esc cancel"));
            assert!(!text.contains("? help"));

            state.modes.pop();
            terminal
                .draw(|frame| render_app(frame, &mut state))
                .expect("restored view");
            assert!(buffer_line(terminal.backend().buffer(), 23).contains("? help"));
        }
    }

    #[test]
    fn bookmark_preview_requires_visible_controls_and_fresh_enter() {
        use jk_cli::{BookmarkMutation, JjBookmarks, JjLog};
        use jk_tui::bookmark_view::{BookmarkView, BookmarkViewSnapshot};

        use crate::test_support::key;

        let mut state = AppState::new(AppView::Bookmarks {
            view: BookmarkView::new(BookmarkViewSnapshot::new(Vec::new())),
        });
        let bookmarks = JjBookmarks::default();
        let workspaces = jk_cli::JjWorkspaces::default();
        let mut log = JjLog::default();
        crate::bookmark_routes::open_bookmark_preview(
            &mut state,
            &bookmarks,
            BookmarkMutation::Delete {
                name: "topic".into(),
            },
        );

        let enter = &key("enter");
        crate::handle_command_preview_mode(&mut state, &mut log, &bookmarks, &workspaces, enter);
        assert!(matches!(
            state.modes.active(),
            Some(InputMode::CommandPreview { .. })
        ));
        assert_eq!(state.history.records().count(), 0);

        let mut terminal = Terminal::new(TestBackend::new(30, 6)).expect("small terminal");
        terminal
            .draw(|frame| render_app(frame, &mut state))
            .expect("small preview");
        assert!(
            matches!(state.modes.active(), Some(InputMode::CommandPreview { pending })
            if !pending.can_confirm)
        );
        crate::handle_command_preview_mode(&mut state, &mut log, &bookmarks, &workspaces, enter);
        assert_eq!(state.history.records().count(), 0);

        let mut terminal = Terminal::new(TestBackend::new(90, 24)).expect("wide terminal");
        terminal
            .draw(|frame| render_app(frame, &mut state))
            .expect("wide preview");
        assert!(
            matches!(state.modes.active(), Some(InputMode::CommandPreview { pending })
            if pending.can_confirm)
        );
        #[cfg(unix)]
        let repeated_enter = {
            use std::io::Write as _;
            use std::time::Duration;

            use uncurses::event::EventSource;

            let (reader, mut writer) = std::io::pipe().expect("pipe");
            writer.write_all(b"\x1b[13;1:2u").expect("write");
            let event = EventSource::new(reader)
                .expect("event source")
                .read_timeout(Duration::from_millis(200))
                .expect("read")
                .expect("Enter repeat event");
            crate::terminal_session::screen_key(event).expect("Enter repeat key")
        };
        #[cfg(not(unix))]
        let repeated_enter = uncurses::event::Key {
            repeat: true,
            ..enter.clone()
        };
        assert!(repeated_enter.matches("enter") && repeated_enter.repeat);
        crate::handle_command_preview_mode(
            &mut state,
            &mut log,
            &bookmarks,
            &workspaces,
            &repeated_enter,
        );
        assert!(matches!(
            state.modes.active(),
            Some(InputMode::CommandPreview { .. })
        ));
        assert_eq!(state.history.records().count(), 0);
        crate::handle_command_preview_mode(
            &mut state,
            &mut log,
            &bookmarks,
            &workspaces,
            &key("esc"),
        );
        assert!(state.modes.active().is_none());
    }

    #[test]
    fn overlay_width_uses_terminal_cells_for_wide_and_combining_characters() {
        let wide = format!("> {}", "界".repeat(29));
        assert_eq!(overlay_width("Actions", &[wide], 80), 64);

        let combining = "e\u{301}".repeat(55);
        assert_eq!(overlay_width("Actions", &[combining], 80), 59);
    }

    #[test]
    fn toast_handles_tiny_terminals_without_panicking() {
        for width in 0..=14 {
            for height in 0..=8 {
                let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
                let mut state = AppState::new(crate::test_support::log_app_view("aaa"));
                state.show_toast("Created new change");
                terminal
                    .draw(|frame| render_toast(frame, &mut state))
                    .unwrap();
            }
        }
    }

    #[test]
    fn command_overlay_has_opaque_surface_and_semantic_prompt() {
        let lines = vec![
            "! printf hello".to_owned(),
            "error: fixture".to_owned(),
            String::new(),
            "enter run   esc cancel".to_owned(),
        ];
        let mut terminal = Terminal::new(TestBackend::new(80, 20)).unwrap();
        let mut overlay = None;
        terminal
            .draw(|frame| overlay = render_mode_overlay(frame, "external command", &lines))
            .unwrap();
        let overlay = overlay.expect("overlay");
        let buffer = terminal.backend().buffer();
        assert_eq!(Some(buffer[(overlay.x, overlay.y)].bg), dialog().bg);
        assert_eq!(
            Some(buffer[(overlay.x + 2, overlay.y + 2)].fg),
            dialog_accent().fg
        );
        assert!(
            buffer[(overlay.x + 2, overlay.y + 2)]
                .modifier
                .contains(ratatui::prelude::Modifier::BOLD)
        );
        assert_eq!(
            Some(buffer[(overlay.x + 2, overlay.y + 3)].fg),
            jk_tui::styles::dialog_error().fg
        );
        assert!(
            !buffer
                .content
                .iter()
                .any(|cell| matches!(cell.symbol(), "┌" | "┐" | "│"))
        );
    }

    #[test]
    fn mode_overlay_marks_only_the_active_control() {
        let mut terminal = Terminal::new(TestBackend::new(80, 20)).expect("terminal");
        let mut overlay = None;
        terminal
            .draw(|frame| {
                overlay = render_mode_overlay(
                    frame,
                    "Actions",
                    &["> new change".into(), "  describe".into()],
                )
            })
            .expect("draw mode overlay");
        let overlay = overlay.expect("overlay area");
        let buffer = terminal.backend().buffer();
        assert_eq!(
            Some(buffer[(overlay.x + 2, overlay.y + 2)].fg),
            dialog_accent().fg
        );
        assert!(
            buffer[(overlay.x + 2, overlay.y + 2)]
                .modifier
                .contains(ratatui::prelude::Modifier::BOLD)
        );
        for x in overlay.x..overlay.right() {
            assert_eq!(Some(buffer[(x, overlay.y + 2)].bg), dialog().bg);
        }
    }
}
