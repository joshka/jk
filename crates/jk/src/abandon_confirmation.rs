//! The decision to abandon a change: inspect its contents, cancel, or explicitly confirm.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use jk_cli::{AbandonDetails, JjCommandRunner, JjLog};
use jk_tui::styles;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::prelude::{Color, Line, Span, Style, Stylize};
use ratatui::widgets::{Clear, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState};

use crate::mutations::confirm_command_preview_with_runner;
use crate::state::{AppState, InputMode};

/// Retains the decision and scroll position while the user inspects the patch.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AbandonConfirmation {
    notes: Vec<String>,
    revision: String,
    details: Result<AbandonDetails, String>,
    probe_failed: bool,
    page: Page,
    summary_scroll: usize,
    diff_scroll: usize,
    max_scroll: usize,
    page_size: usize,
    can_review: bool,
    /// What copying the command came to, until the next key.
    copy_status: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Page {
    Summary,
    Diff,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Decision {
    Stay,
    Cancel,
    Abandon,
    Copy,
}

impl AbandonConfirmation {
    pub fn new(
        revision: String,
        details: Result<AbandonDetails, String>,
        probe_failed: bool,
    ) -> Self {
        Self {
            revision,
            details,
            probe_failed,
            notes: Vec::new(),
            page: Page::Summary,
            summary_scroll: 0,
            diff_scroll: 0,
            max_scroll: 0,
            page_size: 1,
            can_review: false,
            copy_status: None,
        }
    }

    /// Consequences that only jj's forecast knows, such as bookmarks that go with the change.
    pub fn set_notes(&mut self, notes: Vec<String>) {
        self.notes = notes;
    }

    pub fn revision(&self) -> &str {
        &self.revision
    }

    fn input(&mut self, key: KeyEvent) -> Decision {
        if key.kind == KeyEventKind::Release
            || (key.kind == KeyEventKind::Repeat
                && !matches!(
                    key.code,
                    KeyCode::Up
                        | KeyCode::Down
                        | KeyCode::PageUp
                        | KeyCode::PageDown
                        | KeyCode::Home
                        | KeyCode::End
                ))
        {
            return Decision::Stay;
        }
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return Decision::Stay;
        }
        self.copy_status = None;
        let closes = matches!(key.code, KeyCode::Esc | KeyCode::Char('q'));
        if !self.can_review {
            return if closes {
                Decision::Cancel
            } else {
                Decision::Stay
            };
        }
        match (self.page, key.code) {
            (Page::Diff, _) if closes || key.code == KeyCode::Char('d') => {
                self.page = Page::Summary;
            }
            (Page::Summary, _) if closes => return Decision::Cancel,
            (Page::Summary, KeyCode::Enter) => return Decision::Abandon,
            (Page::Summary, KeyCode::Char('y')) => return Decision::Copy,
            (Page::Summary, KeyCode::Char('d')) if self.details.is_ok() => self.page = Page::Diff,
            (_, code) => self.scroll(code),
        }
        Decision::Stay
    }

    fn scroll(&mut self, key: KeyCode) {
        let offset = match self.page {
            Page::Summary => &mut self.summary_scroll,
            Page::Diff => &mut self.diff_scroll,
        };
        *offset = match key {
            KeyCode::Up => offset.saturating_sub(1),
            KeyCode::Down => offset.saturating_add(1),
            KeyCode::PageUp => offset.saturating_sub(self.page_size),
            KeyCode::PageDown => offset.saturating_add(self.page_size),
            KeyCode::Home => 0,
            KeyCode::End => self.max_scroll,
            _ => *offset,
        }
        .min(self.max_scroll);
    }

    /// Draws a content-sized panel. Only the middle scrolls; the decision controls stay in place.
    pub fn render(&mut self, frame: &mut Frame<'_>) {
        let area = frame.area();
        let preferred_width = self.details.as_ref().map_or(72, |details| {
            let file_width = details
                .files
                .iter()
                .map(|file| {
                    Span::raw(&file.path).width()
                        + format!("+{} -{}", file.added, file.removed).len()
                        + 5
                })
                .max()
                .unwrap_or(0);
            (file_width.max(68) + 6).min(86) as u16
        });
        let width = area.width.saturating_sub(4).min(preferred_width);
        self.can_review = width >= 34 && area.height >= 14;
        if !self.can_review {
            frame.render_widget(Clear, area);
            frame.render_widget(
                Paragraph::new("Enlarge terminal to review this change.\nesc cancel")
                    .style(styles::dialog()),
                area,
            );
            return;
        }
        let content_width = width.saturating_sub(6);
        let header = self.header(content_width);
        let consequences = self.consequences(content_width);
        let body = self.body(content_width);
        // Docked, the keys are in the hint row, so the panel needs no rows for them.
        let docked = jk_tui::surface::has_tints();
        let margin = if docked { 3 } else { 4 };
        let hints = self.hints(docked || content_width >= 46);
        let footer_height = if docked { 1 } else { hints.len() + 1 };
        let fixed_height = header.len() + consequences.len() + footer_height + margin;
        if usize::from(area.height.saturating_sub(2)) <= fixed_height {
            self.can_review = false;
            frame.render_widget(Clear, area);
            frame.render_widget(
                Paragraph::new("Enlarge terminal to review this change.\nesc cancel")
                    .style(styles::dialog()),
                area,
            );
            return;
        }
        let height = fixed_height
            .saturating_add(body.len().max(1))
            .min(usize::from(area.height.saturating_sub(2)));
        let panel = Rect::new(
            area.x + (area.width - width) / 2,
            area.y + (area.height - height as u16) / 2,
            width,
            height as u16,
        );
        let title = if self.page == Page::Diff {
            " Changes to abandon "
        } else {
            " Abandon this change? "
        };
        let panel = jk_tui::surface::open_panel(frame, panel);
        let left = panel.x + if docked { 2 } else { 3 };
        frame.render_widget(
            Paragraph::new(title.trim()).style(styles::dialog_accent()),
            Rect::new(left, panel.y, content_width, 1),
        );
        jk_tui::surface::danger_heading(frame, panel);
        let inner = Rect::new(
            left,
            panel.y + 2,
            content_width,
            panel.height.saturating_sub(margin as u16),
        );
        let body_height = inner
            .height
            .saturating_sub((header.len() + consequences.len() + footer_height) as u16);
        let body_area = Rect::new(
            inner.x,
            inner.y + header.len() as u16,
            inner.width,
            body_height,
        );
        frame.render_widget(
            Paragraph::new(header),
            Rect::new(inner.x, inner.y, inner.width, body_area.y - inner.y),
        );
        self.page_size = usize::from(body_height).max(1);
        self.max_scroll = body.len().saturating_sub(self.page_size);
        let offset = match self.page {
            Page::Summary => &mut self.summary_scroll,
            Page::Diff => &mut self.diff_scroll,
        };
        *offset = (*offset).min(self.max_scroll);
        let visible: Vec<_> = body
            .iter()
            .skip(*offset)
            .take(self.page_size)
            .cloned()
            .collect();
        frame.render_widget(Paragraph::new(visible), body_area);
        if self.max_scroll > 0 {
            let mut scrollbar = ScrollbarState::new(body.len())
                .position(*offset)
                .viewport_content_length(self.page_size);
            frame.render_stateful_widget(
                Scrollbar::new(ScrollbarOrientation::VerticalRight),
                Rect::new(panel.x + 1, body_area.y, panel.width - 2, body_area.height),
                &mut scrollbar,
            );
        }
        let consequence_area = Rect::new(
            inner.x,
            body_area.bottom(),
            inner.width,
            consequences.len() as u16,
        );
        frame.render_widget(Paragraph::new(consequences), consequence_area);
        let shown = self
            .copy_status
            .as_ref()
            .map(|status| Line::from(status.clone()));
        let shown = shown.map_or(hints, |status| vec![status]);
        if jk_tui::surface::show_hints(frame, shown.first().cloned().unwrap_or_default()) {
            return;
        }
        let rows = Rect::new(
            inner.x,
            consequence_area.bottom() + 1,
            inner.width,
            footer_height as u16 - 1,
        );
        frame.render_widget(Paragraph::new(shown), rows);
    }

    /// The keys, on one row where they fit.
    fn hints(&self, fits: bool) -> Vec<Line<'static>> {
        let mut keys = match (self.page, self.details.is_ok()) {
            (Page::Diff, _) => vec!["esc back"],
            (Page::Summary, true) => {
                vec!["enter abandon", "d diff", "y copy", "esc cancel"]
            }
            (Page::Summary, false) => vec!["enter abandon", "y copy", "esc cancel"],
        };
        if self.max_scroll > 0 {
            keys.insert(keys.len() - 1, "↑/↓ scroll");
        }
        let row = |keys: &[&str]| {
            let spans = keys.iter().enumerate().flat_map(|(index, hint)| {
                let (key, label) = hint.split_once(' ').unwrap_or((hint, ""));
                [
                    Span::raw(if index == 0 { "" } else { "   " }),
                    Span::styled(key.to_owned(), styles::dialog_accent()),
                    Span::raw(format!(" {label}")),
                ]
            });
            Line::from(spans.collect::<Vec<_>>())
        };
        if fits {
            vec![row(&keys)]
        } else {
            keys.chunks(2).map(row).collect()
        }
    }

    fn header(&self, width: u16) -> Vec<Line<'static>> {
        let label = match &self.details {
            Ok(details) => format!(
                "{}{}  {}",
                if details.is_working_copy { "@ " } else { "" },
                details.change_id.chars().take(8).collect::<String>(),
                details
                    .description
                    .lines()
                    .next()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("(no description)")
            ),
            Err(_) => self.revision.clone(),
        };
        vec![
            Line::from(middle_truncate(&label, width as usize)).bold(),
            Line::from(""),
        ]
    }

    fn body(&self, width: u16) -> Vec<Line<'static>> {
        match &self.details {
            Ok(details) if self.page == Page::Diff => {
                details.diff.lines().flat_map(|line| {
                    let style = if line.starts_with('+') { Style::new().fg(Color::Green) } else if line.starts_with('-') { Style::new().fg(Color::Red) } else { Style::new() };
                    wrap_cells(line, width).into_iter().map(move |s| Line::from(s).style(style))
                }).collect()
            }
            Ok(details) => {
                let mut lines = Vec::new();
                if details.description.lines().count() > 1 {
                    lines.extend(details.description.lines().skip(2).flat_map(|s| wrap(s, width)).map(Line::from));
                    lines.push(Line::from(""));
                }
                if self.probe_failed {
                    lines.extend(wrap("Couldn't check whether this change is empty. Review its contents before abandoning.", width).into_iter().map(|s| Line::from(s).style(styles::dialog_warning())));
                } else if details.files.is_empty() {
                    lines.push(Line::from("It changes no files, but it has a description."));
                } else {
                    lines.push(Line::from(format!("Changes to abandon ({} file{}):", details.files.len(), if details.files.len() == 1 { "" } else { "s" })).bold());
                }
                let count_width = details.files.iter().map(|file| format!("+{} −{}", file.added, file.removed).len()).max().unwrap_or(0);
                let path_width = usize::from(width).saturating_sub(count_width + 5);
                for file in &details.files {
                    let style = match file.status.as_str() { "A" => Style::new().fg(Color::Green), "D" => Style::new().fg(Color::Red), "M" => styles::dialog_warning(), _ => Style::new() };
                    let path = middle_truncate(&file.path.escape_debug().to_string(), path_width);
                    let padding = " ".repeat(path_width.saturating_sub(Span::raw(&path).width()));
                    lines.push(Line::from(vec![Span::styled(format!("{}  ", file.status), style),
                        Span::raw(format!("{path}{padding}  ")), Span::styled(format!("+{}", file.added), Style::new().fg(Color::Green)),
                        Span::styled(format!(" −{}", file.removed), Style::new().fg(Color::Red))]));
                }
                lines
            }
            Err(error) => wrap(&format!("Couldn't load the change details.\n{error}\n\nCancel to inspect first, or press Enter to abandon it without a preview."), width)
                .into_iter().map(|s| Line::from(s).style(styles::dialog_warning())).collect(),
        }
    }

    fn consequences(&self, width: u16) -> Vec<Line<'static>> {
        if self.page == Page::Diff {
            return vec![Line::from("")];
        }
        let mut lines = vec![Line::from("")];
        for note in &self.notes {
            lines.push(Line::styled(note.clone(), styles::dialog_warning()));
        }
        let impact = match &self.details {
            Ok(details) if details.descendant_count == 0 => {
                "No descendant changes will be rebased.".to_owned()
            }
            Ok(details) => format!(
                "{} descendant change{} will be rebased onto its parents.",
                details.descendant_count,
                if details.descendant_count == 1 {
                    ""
                } else {
                    "s"
                }
            ),
            Err(_) => "Descendant changes may be rebased onto its parents.".to_owned(),
        };
        lines.extend(
            wrap(
                "Abandon removes this change and its edits from history.",
                width,
            )
            .into_iter()
            .map(Line::from),
        );
        lines.extend(wrap(&impact, width).into_iter().map(Line::from));
        lines.extend(
            wrap("To get it back, press a u.", width)
                .into_iter()
                .map(|line| Line::from(line).style(styles::dialog_supporting())),
        );
        lines
    }
}

/// Routes only explicit confirmation through the existing recorded mutation gateway.
pub fn handle_input(state: &mut AppState, source: &mut JjLog, key: KeyEvent) {
    handle_input_with_runner(state, source, key, crate::runner::system_runner());
}

fn handle_input_with_runner(
    state: &mut AppState,
    source: &mut JjLog,
    key: KeyEvent,
    runner: impl JjCommandRunner,
) {
    let Some(InputMode::AbandonConfirmation { dialog, .. }) = state.modes.active_mut() else {
        return;
    };
    let decision = dialog.input(key);
    match decision {
        Decision::Stay => {}
        Decision::Copy => {
            if let Some(InputMode::AbandonConfirmation { dialog, pending }) =
                state.modes.active_mut()
            {
                let command = &pending.preview.command_line;
                dialog.copy_status = Some(crate::clipboard::copy_command_line(command));
            }
        }
        Decision::Cancel => {
            state.modes.pop();
        }
        Decision::Abandon => {
            if let Some(InputMode::AbandonConfirmation { pending, .. }) = state.modes.pop() {
                confirm_command_preview_with_runner(state, source, pending, runner);
            }
        }
    }
}

/// Hard-wrap by terminal cells so Unicode and long patch lines remain inspectable.
fn wrap_cells(text: &str, width: u16) -> Vec<String> {
    let mut lines = Vec::new();
    for logical in text.lines() {
        let span = Span::raw(logical);
        let mut line = String::new();
        let mut used = 0;
        for grapheme in span.styled_graphemes(Style::default()) {
            let size = Span::raw(grapheme.symbol).width();
            if used + size > usize::from(width.max(1)) && !line.is_empty() {
                lines.push(std::mem::take(&mut line));
                used = 0;
            }
            line.push_str(grapheme.symbol);
            used += size;
        }
        lines.push(line);
    }
    lines
}

fn wrap(text: &str, width: u16) -> Vec<String> {
    let mut lines = Vec::new();
    for logical in text.lines() {
        let mut line = String::new();
        for word in logical.split_whitespace() {
            if !line.is_empty()
                && Span::raw(&line).width() + 1 + Span::raw(word).width() > usize::from(width)
            {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        lines.extend(wrap_cells(&line, width));
        if line.is_empty() {
            lines.push(String::new());
        }
    }
    lines
}

fn middle_truncate(text: &str, width: usize) -> String {
    let span = Span::raw(text);
    if span.width() <= width {
        return text.to_owned();
    }
    let graphemes: Vec<_> = span
        .styled_graphemes(Style::default())
        .map(|g| g.symbol)
        .collect();
    let half = width.saturating_sub(1) / 2;
    fn take(symbols: Vec<&str>, budget: usize) -> Vec<&str> {
        let mut used = 0;
        symbols
            .into_iter()
            .take_while(|s| {
                used += Span::raw(*s).width();
                used <= budget
            })
            .collect::<Vec<_>>()
    }
    let prefix = take(graphemes.clone(), half).concat();
    let mut suffix = take(
        graphemes.into_iter().rev().collect(),
        width.saturating_sub(1 + half),
    );
    suffix.reverse();
    format!("{prefix}…{}", suffix.concat())
}

#[cfg(test)]
mod tests {
    use jk_cli::{AbandonFile, AbandonQuery, JjAbandon};
    use jk_core::SourceAction;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Position;

    use super::*;
    use crate::mutation_preview::PendingCommandPreview;
    use crate::test_support::{SequencedRunner, buffer_line, log_app_view, output};

    fn dialog(file_count: usize) -> AbandonConfirmation {
        let details = AbandonDetails {
            change_id: "tnsrxtnmabcdefgh".to_owned(),
            description: "Add request caching\n".to_owned(),
            is_working_copy: true,
            files: (0..file_count)
                .map(|i| AbandonFile {
                    path: format!("src/cache_{i:02}.rs"),
                    status: "M".to_owned(),
                    added: 84,
                    removed: 3,
                })
                .collect(),
            descendant_count: 2,
            diff: (0..100).map(|i| format!("+cache entry {i}\n")).collect(),
        };
        AbandonConfirmation::new("tnsrxtnm".to_owned(), Ok(details), false)
    }

    fn draw(dialog: &mut AbandonConfirmation, width: u16, height: u16) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("terminal");
        terminal.draw(|frame| dialog.render(frame)).expect("render");
        terminal.backend().buffer().clone()
    }

    fn text(buffer: &Buffer) -> String {
        (0..buffer.area.height)
            .map(|y| buffer_line(buffer, y))
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn press(dialog: &mut AbandonConfirmation, code: KeyCode) -> Decision {
        dialog.input(KeyEvent::new(code, KeyModifiers::NONE))
    }

    #[test]
    fn notes_from_the_forecast_are_shown_with_the_consequences() {
        let mut dialog = dialog(1);
        dialog.set_notes(vec!["Deleted bookmarks: retry-backoff".to_owned()]);
        let screen = text(&draw(&mut dialog, 100, 40));
        assert!(
            screen.contains("Deleted bookmarks: retry-backoff"),
            "{screen}"
        );
    }

    #[test]
    fn only_enter_abandons() {
        for (code, decision) in [
            (KeyCode::Enter, Decision::Abandon),
            (KeyCode::Esc, Decision::Cancel),
            (KeyCode::Char('q'), Decision::Cancel),
            // Copying is all that `y` ever does.
            (KeyCode::Char('y'), Decision::Copy),
            (KeyCode::Char('Y'), Decision::Stay),
            (KeyCode::Char('n'), Decision::Stay),
            (KeyCode::Char('a'), Decision::Stay),
            (KeyCode::Char(' '), Decision::Stay),
            (KeyCode::Tab, Decision::Stay),
        ] {
            let mut dialog = dialog(3);
            draw(&mut dialog, 100, 30);
            assert_eq!(press(&mut dialog, code), decision, "{code:?}");
        }
    }

    #[test]
    fn the_diff_returns_to_the_same_place_in_the_question() {
        let mut dialog = dialog(30);
        draw(&mut dialog, 100, 30);
        press(&mut dialog, KeyCode::Down);
        assert_eq!(dialog.summary_scroll, 1);
        for back in [KeyCode::Esc, KeyCode::Char('q'), KeyCode::Char('d')] {
            press(&mut dialog, KeyCode::Char('d'));
            assert_eq!(dialog.page, Page::Diff);
            draw(&mut dialog, 100, 30);
            press(&mut dialog, KeyCode::PageDown);
            assert!(dialog.diff_scroll > 1);
            // The question isn't on screen, so it can't be answered.
            assert_eq!(press(&mut dialog, KeyCode::Enter), Decision::Stay);
            assert_eq!(press(&mut dialog, back), Decision::Stay);
            assert_eq!(dialog.page, Page::Summary);
            assert_eq!(dialog.summary_scroll, 1);
            draw(&mut dialog, 100, 30);
        }
    }

    #[test]
    fn renders_contents_keys_and_no_internal_metadata() {
        let rendered = text(&draw(&mut dialog(3), 100, 30));
        for expected in [
            "Abandon this change?",
            "@ tnsrxtnm",
            "Add request caching",
            "cache_00.rs",
            "+84",
            "−3",
            "enter abandon   d diff   y copy   esc cancel",
            "2 descendant changes",
            "press a u",
        ] {
            assert!(
                rendered.contains(expected),
                "missing {expected}: {rendered}"
            );
        }
        for forbidden in ["Safety:", "Execution:", "Refresh:", "scroll"] {
            assert!(!rendered.contains(forbidden), "unexpected {forbidden}");
        }
    }

    #[test]
    fn a_change_with_only_a_description_says_so() {
        let rendered = text(&draw(&mut dialog(0), 100, 30));
        assert!(rendered.contains("It changes no files, but it has a description."));
        assert!(!rendered.contains("0 files"));
    }

    #[test]
    fn panel_covers_repository_text_and_preserves_the_surrounding_view() {
        let mut dialog = dialog(3);
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).expect("terminal");
        let mut backdrop = Buffer::empty(Rect::new(0, 0, 100, 30));
        terminal
            .draw(|frame| {
                frame.render_widget(
                    Paragraph::new(vec![Line::from("◆".repeat(100)); 30])
                        .style(Style::new().fg(Color::Magenta).bg(Color::Blue)),
                    frame.area(),
                );
                backdrop = frame.buffer_mut().clone();
                dialog.render(frame);
            })
            .expect("render");
        let buffer = terminal.backend().buffer();
        let panel = Rect::new(13, 7, 74, 16);
        for y in 0..30 {
            for x in 0..100 {
                let cell = &buffer[(x, y)];
                if panel.contains(Position::new(x, y)) {
                    assert_ne!(cell.symbol(), "◆", "repository text at ({x}, {y})");
                    assert_ne!(cell.bg, Color::Reset, "transparent cell at ({x}, {y})");
                    assert_ne!(cell.bg, Color::Blue, "repository background at ({x}, {y})");
                } else {
                    assert_eq!(cell, &backdrop[(x, y)], "backdrop at ({x}, {y})");
                }
            }
        }
        assert_eq!(Some(buffer[(13, 7)].bg), styles::dialog().bg);
        assert_eq!(Some(buffer[(16, 7)].fg), styles::dialog_accent().fg);
    }

    #[test]
    fn resize_fallback_uses_the_opaque_dialog_palette() {
        let buffer = draw(&mut dialog(3), 30, 8);
        for cell in &buffer.content {
            assert_eq!(Some(cell.bg), styles::dialog().bg);
            assert_eq!(Some(cell.fg), styles::dialog().fg);
        }
    }

    #[test]
    fn held_and_released_keys_do_not_answer() {
        let mut dialog = dialog(40);
        draw(&mut dialog, 100, 30);
        for kind in [KeyEventKind::Release, KeyEventKind::Repeat] {
            for code in [KeyCode::Enter, KeyCode::Char('d'), KeyCode::Esc] {
                let key = KeyEvent::new_with_kind(code, KeyModifiers::NONE, kind);
                assert_eq!(dialog.input(key), Decision::Stay);
                assert_eq!(dialog.page, Page::Summary);
            }
        }
    }

    #[test]
    fn long_details_scroll_without_moving_the_keys_and_resize_clamps() {
        let mut dialog = dialog(40);
        draw(&mut dialog, 100, 30);
        let first = draw(&mut dialog, 100, 30);
        press(&mut dialog, KeyCode::End);
        let last = draw(&mut dialog, 100, 30);
        assert!(!text(&last).contains("cache_00.rs"));
        assert!(text(&last).contains("cache_39.rs"));
        let keys = |buffer: &Buffer| {
            (0..buffer.area.height).find(|y| buffer_line(buffer, *y).contains("enter abandon"))
        };
        assert!(keys(&first).is_some());
        assert_eq!(keys(&first), keys(&last));
        draw(&mut dialog, 100, 80);
        assert_eq!(dialog.summary_scroll, 0);
        assert_eq!(dialog.max_scroll, 0);
    }

    #[test]
    fn narrow_layout_wraps_the_keys_and_tiny_layout_only_allows_cancel() {
        let mut dialog = dialog(3);
        let rendered = text(&draw(&mut dialog, 44, 32));
        assert!(rendered.contains("enter abandon   d diff"));
        assert!(rendered.contains("y copy   esc cancel"));
        for width in [0, 1, 12, 30, 58, 80] {
            for height in [0, 1, 8, 13] {
                draw(&mut dialog, width, height);
                assert_eq!(press(&mut dialog, KeyCode::Enter), Decision::Stay);
                assert_eq!(press(&mut dialog, KeyCode::Esc), Decision::Cancel);
            }
        }
        dialog.page = Page::Diff;
        draw(&mut dialog, 30, 8);
        assert_eq!(press(&mut dialog, KeyCode::Esc), Decision::Cancel);
    }

    #[test]
    fn unavailable_details_do_not_claim_the_change_is_empty() {
        let mut dialog =
            AbandonConfirmation::new("abc".to_owned(), Err("jj failed".to_owned()), true);
        let rendered = text(&draw(&mut dialog, 100, 32));
        let rendered = rendered.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(rendered.contains("Couldn't load the change details"));
        assert!(rendered.contains("without a preview"));
        assert!(!rendered.contains("0 files"));
        assert!(!rendered.contains("d diff"));
        press(&mut dialog, KeyCode::Char('d'));
        assert_eq!(dialog.page, Page::Summary);
    }

    #[test]
    fn enter_uses_existing_recording_and_refresh() {
        let mut state = AppState::new(log_app_view("abc123"));
        let mut dialog = dialog(3);
        draw(&mut dialog, 100, 30);
        let pending = PendingCommandPreview::abandon(
            JjAbandon::default()
                .spec_for(&AbandonQuery::new("abc123"))
                .command_preview(),
        );
        state.modes.push(InputMode::AbandonConfirmation {
            pending,
            dialog: Box::new(dialog),
        });
        let runner = SequencedRunner::successes(vec![
            output(0, "111111111111\n", ""),
            output(0, "", "Abandoned 1 commits.\n"),
            output(0, "222222222222\n", ""),
            output(0, "log\n", ""),
            output(0, "{}\n", ""),
        ]);
        handle_input_with_runner(
            &mut state,
            &mut JjLog::default(),
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
            runner,
        );
        assert!(state.modes.active().is_none());
        assert_eq!(
            state
                .history
                .records()
                .next()
                .expect("record")
                .source
                .action,
            SourceAction::AbandonRevision
        );
    }

    #[test]
    fn cancelling_never_invokes_the_runner() {
        let mut state = AppState::new(log_app_view("abc123"));
        let mut dialog = dialog(3);
        draw(&mut dialog, 100, 30);
        let pending = PendingCommandPreview::abandon(
            JjAbandon::default()
                .spec_for(&AbandonQuery::new("abc123"))
                .command_preview(),
        );
        state.modes.push(InputMode::AbandonConfirmation {
            pending,
            dialog: Box::new(dialog),
        });
        handle_input_with_runner(
            &mut state,
            &mut JjLog::default(),
            KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
            SequencedRunner::successes(vec![]),
        );
        assert!(state.modes.active().is_none());
        assert_eq!(state.history.records().count(), 0);
    }

    #[test]
    fn long_unicode_paths_keep_both_ends_within_cell_budget() {
        let shortened = middle_truncate("src/日本語/very/long/path/缓存.rs", 22);
        assert!(shortened.starts_with("src/"));
        assert!(shortened.ends_with("缓存.rs"));
        assert!(Span::raw(shortened).width() <= 22);
    }
}
