//! Borderless workspace lifecycle prompts and confirmations.

use std::path::{Path, PathBuf};

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use jk_cli::{JjWorkspaces, WorkspaceInspectionQuery};
use jk_core::JjCommandSpec;
use jk_tui::styles;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::prelude::{Color, Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

const MIN_CONFIRM_WIDTH: u16 = 40;
const MIN_CONFIRM_HEIGHT: u16 = 8;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkspaceLifecycleKind {
    Add,
    Rename,
    Forget,
    UpdateStale,
}

impl WorkspaceLifecycleKind {
    pub const fn action(self) -> jk_core::SourceAction {
        match self {
            Self::Add => jk_core::SourceAction::WorkspaceAdd,
            Self::Rename => jk_core::SourceAction::WorkspaceRename,
            Self::Forget => jk_core::SourceAction::WorkspaceForget,
            Self::UpdateStale => jk_core::SourceAction::WorkspaceUpdateStale,
        }
    }

    pub(crate) const fn title(self) -> &'static str {
        match self {
            Self::Add => "Add workspace",
            Self::Rename => "Rename workspace",
            Self::Forget => "Forget workspace metadata?",
            Self::UpdateStale => "Update stale workspace?",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkspaceLifecycleDialog {
    pub kind: WorkspaceLifecycleKind,
    workspace_name: String,
    workspace_root: PathBuf,
    input: String,
    command: Option<JjCommandSpec>,
    /// Commits a new workspace will start from, as rendered by jj.
    base: Option<String>,
    error: Option<String>,
    copy_status: Option<String>,
    scroll: u16,
    can_confirm: bool,
}

pub enum DialogDecision {
    Stay,
    Cancel,
    Run(JjCommandSpec, WorkspaceLifecycleKind, Option<String>),
}

impl WorkspaceLifecycleDialog {
    pub fn new(
        kind: WorkspaceLifecycleKind,
        name: String,
        root: PathBuf,
        source: &JjWorkspaces,
    ) -> Self {
        let command = match kind {
            WorkspaceLifecycleKind::Forget => Some(source.forget_spec(&name)),
            WorkspaceLifecycleKind::UpdateStale => {
                Some(source.update_stale_spec(&WorkspaceInspectionQuery::new(&root)))
            }
            WorkspaceLifecycleKind::Add | WorkspaceLifecycleKind::Rename => None,
        };
        Self {
            kind,
            workspace_name: name,
            workspace_root: root,
            input: String::new(),
            command,
            base: None,
            error: None,
            copy_status: None,
            scroll: 0,
            can_confirm: false,
        }
    }

    /// Whether keys are text for a name or a path.
    pub const fn is_typing(&self) -> bool {
        self.command.is_none()
    }

    pub fn input(&mut self, key: KeyEvent, source: &JjWorkspaces) -> DialogDecision {
        if key.kind != KeyEventKind::Press {
            return DialogDecision::Stay;
        }
        if key.code == KeyCode::Esc || (key.code == KeyCode::Char('q') && self.command.is_some()) {
            return DialogDecision::Cancel;
        }
        if self.command.is_none() {
            match key.code {
                KeyCode::Backspace => {
                    self.input.pop();
                }
                KeyCode::Char('u') if key.modifiers == KeyModifiers::CONTROL => self.input.clear(),
                KeyCode::Char(character)
                    if !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    self.input.push(character)
                }
                KeyCode::Enter => self.prepare(source),
                _ => {}
            }
            return DialogDecision::Stay;
        }
        if let Some(command) = &self.command {
            self.copy_status = None;
            match key.code {
                KeyCode::Char('y') => {
                    let line = command.command_preview().command_line;
                    self.copy_status = Some(crate::clipboard::copy_command_line(&line));
                }
                KeyCode::Up => self.scroll = self.scroll.saturating_sub(1),
                KeyCode::Down => self.scroll = self.scroll.saturating_add(1),
                KeyCode::PageUp => self.scroll = self.scroll.saturating_sub(8),
                KeyCode::PageDown => self.scroll = self.scroll.saturating_add(8),
                KeyCode::End => self.scroll = u16::MAX,
                KeyCode::Home => self.scroll = 0,
                _ => {}
            }
        }
        if key.code == KeyCode::Enter {
            if !self.can_confirm {
                return DialogDecision::Stay;
            }
            let preferred = match self.kind {
                WorkspaceLifecycleKind::Add => self
                    .command
                    .as_ref()
                    .and_then(|_| destination_name(&self.input)),
                WorkspaceLifecycleKind::Rename => Some(self.input.trim().to_owned()),
                WorkspaceLifecycleKind::Forget => None,
                WorkspaceLifecycleKind::UpdateStale => Some(self.workspace_name.clone()),
            };
            let Some(command) = self.command.clone() else {
                return DialogDecision::Stay;
            };
            return DialogDecision::Run(command, self.kind, preferred);
        }
        DialogDecision::Stay
    }

    fn prepare(&mut self, source: &JjWorkspaces) {
        let value = self.input.trim();
        if value.is_empty() || value.contains('\0') {
            self.error = Some("Enter a non-empty value without NUL characters.".to_owned());
            return;
        }
        self.command = match self.kind {
            WorkspaceLifecycleKind::Add => {
                let destination = resolve_destination(&self.workspace_root, value);
                let Some(name) = destination
                    .file_name()
                    .and_then(|part| part.to_str())
                    .filter(|name| !name.is_empty())
                else {
                    self.error = Some("Destination must end in a valid workspace name.".to_owned());
                    return;
                };
                self.base = source.load_add_base();
                Some(source.add_spec(&destination, name))
            }
            WorkspaceLifecycleKind::Rename => Some(
                source.rename_spec(&WorkspaceInspectionQuery::new(&self.workspace_root), value),
            ),
            _ => self.command.clone(),
        };
        self.error = None;
    }

    pub fn render(&mut self, frame: &mut Frame<'_>) {
        let area = frame.area();
        self.can_confirm = self.command.is_some()
            && area.width >= MIN_CONFIRM_WIDTH
            && area.height >= MIN_CONFIRM_HEIGHT;
        let width = area.width.saturating_sub(4).min(78);
        let preferred_height = if self.command.is_some() { 21 } else { 13 };
        let height = preferred_height.min(area.height.saturating_sub(2));
        let panel = Rect::new(
            area.x + (area.width - width) / 2,
            area.y + (area.height - height) / 2,
            width,
            height,
        );
        let panel = jk_tui::surface::open_panel(frame, panel);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                format!("  {}", self.kind.title()),
                styles::dialog_accent(),
            ))),
            // The panel has already filled this row with the title's color.
            Rect::new(panel.x, panel.y, panel.width, 1.min(panel.height)),
        );
        let inner = Rect::new(
            panel.x + 2,
            panel.y + 3,
            panel.width.saturating_sub(4),
            panel.height.saturating_sub(5),
        );
        let mut lines = vec![
            Line::from(vec![
                Span::styled("Workspace  ", styles::dialog_supporting()),
                Span::raw(&self.workspace_name),
            ]),
            Line::from(vec![
                Span::styled("Path       ", styles::dialog_supporting()),
                Span::raw(self.workspace_root.display().to_string()),
            ]),
            Line::from(""),
        ];
        if let Some(command) = &self.command {
            match self.kind {
                WorkspaceLifecycleKind::Add => {
                    let destination = resolve_destination(&self.workspace_root, self.input.trim());
                    lines.push(Line::from(vec![
                        Span::styled("Destination ", styles::dialog_supporting()),
                        Span::raw(destination.display().to_string()),
                    ]));
                    lines.push(Line::from(vec![
                        Span::styled("Name        ", styles::dialog_supporting()),
                        Span::raw(destination_name(&self.input).unwrap_or_default()),
                    ]));
                    lines.extend(base_lines(self.base.as_deref()));
                    lines.push(Line::from(""));
                }
                WorkspaceLifecycleKind::Rename => {
                    lines.push(Line::from(vec![
                        Span::styled("New name    ", styles::dialog_supporting()),
                        Span::raw(self.input.trim().to_owned()),
                    ]));
                    lines.push(Line::from(""));
                }
                _ => {}
            }
            if self.kind == WorkspaceLifecycleKind::Forget {
                lines.push(Line::from(Span::styled(
                    "Files are not deleted. Only jj workspace metadata is forgotten.",
                    styles::dialog_warning().bold(),
                )));
                lines.push(Line::from(""));
            }
            lines.push(Line::from(Span::styled(
                "Exact command",
                styles::dialog_supporting(),
            )));
            lines.extend(wrap_command_line(
                &command.command_preview().command_line,
                inner.width,
            ));
        } else {
            let label = if self.kind == WorkspaceLifecycleKind::Add {
                "Destination path"
            } else {
                "New workspace name"
            };
            lines.push(Line::from(Span::styled(label, styles::dialog_supporting())));
            lines.push(Line::from(Span::styled(
                format!(" {}_", self.input),
                styles::FOCUS,
            )));
            if let Some(error) = &self.error {
                lines.push(Line::from(Span::styled(error, styles::dialog_error())));
            }
        }
        let paragraph = Paragraph::new(lines)
            .style(styles::dialog())
            .wrap(Wrap { trim: false });
        let content_height = paragraph.line_count(inner.width.max(1));
        let max_scroll = content_height.saturating_sub(usize::from(inner.height));
        self.scroll = self.scroll.min(max_scroll.try_into().unwrap_or(u16::MAX));
        frame.render_widget(paragraph.scroll((self.scroll, 0)), inner);
        jk_tui::scrollbar::in_panel(frame, inner, content_height, usize::from(self.scroll));
        if jk_tui::surface::show_hints(frame, self.footer(area.width < 56)) {
            return;
        }
        frame.render_widget(
            Paragraph::new(self.footer(area.width < 56)).style(styles::dialog()),
            Rect::new(
                panel.x + 2,
                panel.y + panel.height.saturating_sub(2),
                panel.width.saturating_sub(4),
                1,
            ),
        );
    }
    fn footer(&self, compact: bool) -> Line<'static> {
        if let Some(status) = &self.copy_status {
            return Line::from(status.clone());
        }
        let keys: &[(&str, &str)] = match (self.command.is_some(), compact) {
            (false, _) => &[
                ("enter", "review command"),
                ("Ctrl-u", "clear"),
                ("esc", "cancel"),
            ],
            (true, true) => &[("enter", "run"), ("y", "copy"), ("esc", "cancel")],
            (true, false) => &[
                ("enter", "run"),
                ("y", "copy"),
                ("↑/↓", "scroll"),
                ("esc", "cancel"),
            ],
        };
        let spans = keys.iter().enumerate().flat_map(|(index, (key, label))| {
            [
                Span::raw(if index == 0 { "" } else { "   " }),
                Span::styled(*key, styles::dialog_accent()),
                Span::raw(format!(" {label}")),
            ]
        });
        Line::from(spans.collect::<Vec<_>>())
    }
}

fn resolve_destination(root: &Path, input: &str) -> PathBuf {
    let path = PathBuf::from(input);
    if path.is_absolute() {
        path
    } else {
        normalize_lexically(&root.join(path))
    }
}

fn normalize_lexically(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            std::path::Component::CurDir => {}
            component => normalized.push(component.as_os_str()),
        }
    }
    normalized
}

fn destination_name(input: &str) -> Option<String> {
    Path::new(input.trim())
        .file_name()?
        .to_str()
        .map(ToOwned::to_owned)
}

/// Shows where a new workspace starts, with one line for each parent commit.
///
/// Keeps jj's colors except its dim gray, which is close to unreadable on the dialog's fill.
fn base_lines(base: Option<&str>) -> Vec<Line<'static>> {
    let commits = base.map_or_else(
        || vec![Line::from("jj's default (commit unavailable)")],
        |base| jk_tui::rendered_text(base).lines,
    );
    commits
        .into_iter()
        .enumerate()
        .map(|(index, mut commit)| {
            for span in &mut commit.spans {
                if matches!(span.style.fg, Some(Color::DarkGray | Color::Indexed(8))) {
                    span.style = span.style.patch(styles::dialog_supporting());
                }
            }
            let label = if index == 0 {
                "Starts from "
            } else {
                "            "
            };
            commit
                .spans
                .insert(0, Span::styled(label, styles::dialog_supporting()));
            commit
        })
        .collect()
}

fn wrap_command_line(command: &str, width: u16) -> Vec<Line<'static>> {
    let width = usize::from(width.max(1));
    let mut lines = Vec::new();
    let mut line = String::new();

    for character in command.chars() {
        let mut candidate = line.clone();
        candidate.push(character);
        if !line.is_empty() && Line::from(candidate.as_str()).width() > width {
            lines.push(Line::from(Span::styled(
                std::mem::take(&mut line),
                styles::FOCUS,
            )));
        }
        line.push(character);
    }

    lines.push(Line::from(Span::styled(line, styles::FOCUS)));
    lines
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Position;
    use ratatui::prelude::Style;

    use super::*;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn render_dialog(dialog: &mut WorkspaceLifecycleDialog, width: u16, height: u16) {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        terminal
            .draw(|frame| dialog.render(frame))
            .expect("dialog renders");
    }

    #[test]
    fn panels_cover_repository_text_and_preserve_the_surrounding_view() {
        let source = JjWorkspaces::default().with_repository("/repo/default");
        for (kind, panel) in [
            (WorkspaceLifecycleKind::Add, Rect::new(2, 5, 76, 13)),
            (WorkspaceLifecycleKind::Forget, Rect::new(2, 1, 76, 21)),
        ] {
            let mut dialog = WorkspaceLifecycleDialog::new(
                kind,
                "scratch".to_owned(),
                PathBuf::from("/repo/scratch"),
                &source,
            );
            let mut terminal = Terminal::new(TestBackend::new(80, 24)).expect("terminal");
            let mut backdrop = Buffer::empty(Rect::new(0, 0, 80, 24));
            terminal
                .draw(|frame| {
                    frame.render_widget(
                        Paragraph::new(vec![Line::from("◆".repeat(80)); 24])
                            .style(Style::new().fg(Color::Magenta).bg(Color::Blue)),
                        frame.area(),
                    );
                    backdrop = frame.buffer_mut().clone();
                    dialog.render(frame);
                })
                .expect("dialog renders");
            let buffer = terminal.backend().buffer();
            for y in 0..24 {
                for x in 0..80 {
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
            assert_eq!(Some(buffer[(panel.x, panel.y)].bg), styles::dialog().bg);
            assert_eq!(
                Some(buffer[(panel.x + 2, panel.y)].fg),
                styles::dialog_accent().fg
            );
        }
    }

    #[test]
    fn cancellation_keeps_keyboard_styling_in_destructive_confirmations() {
        let source = JjWorkspaces::default().with_repository("/repo/default");
        for width in [48, 80] {
            let mut dialog = WorkspaceLifecycleDialog::new(
                WorkspaceLifecycleKind::Forget,
                "scratch".to_owned(),
                PathBuf::from("/repo/scratch"),
                &source,
            );
            let mut terminal = Terminal::new(TestBackend::new(width, 24)).expect("terminal");
            terminal
                .draw(|frame| dialog.render(frame))
                .expect("workspace confirmation");
            let buffer = terminal.backend().buffer();
            let needle = "esc cancel";
            let (x, y) = (0..24)
                .find_map(|y| {
                    let line = (0..width)
                        .map(|x| buffer[(x, y)].symbol())
                        .collect::<String>();
                    line.find(needle).map(|x| {
                        (
                            u16::try_from(Span::raw(&line[..x]).width()).unwrap_or(u16::MAX),
                            y,
                        )
                    })
                })
                .unwrap_or_else(|| panic!("missing cancellation key"));
            assert_eq!(Some(buffer[(x, y)].fg), styles::dialog_accent().fg);
            for x in 4..width - 4 {
                assert_eq!(Some(buffer[(x, y)].bg), styles::dialog().bg);
            }
        }
    }

    #[test]
    fn add_input_resolves_relative_destination_before_review() {
        let source = JjWorkspaces::default().with_repository("/repo/default");
        let mut dialog = WorkspaceLifecycleDialog::new(
            WorkspaceLifecycleKind::Add,
            "default".to_owned(),
            PathBuf::from("/repo/default"),
            &source,
        );
        for character in "../new workspace".chars() {
            assert!(matches!(
                dialog.input(key(KeyCode::Char(character)), &source),
                DialogDecision::Stay
            ));
        }
        assert!(matches!(
            dialog.input(key(KeyCode::Enter), &source),
            DialogDecision::Stay
        ));
        render_dialog(&mut dialog, 80, 24);
        assert!(dialog.can_confirm);

        let DialogDecision::Run(spec, kind, preferred) = dialog.input(key(KeyCode::Enter), &source)
        else {
            panic!("second enter should confirm the reviewed command");
        };
        assert_eq!(kind, WorkspaceLifecycleKind::Add);
        assert_eq!(preferred.as_deref(), Some("new workspace"));
        assert!(
            spec.command_preview()
                .command_line
                .contains("'/repo/new workspace'")
        );
    }

    fn reviewed_add_dialog(base: Option<&str>) -> WorkspaceLifecycleDialog {
        let source = JjWorkspaces::default().with_repository("/repo/default");
        let mut dialog = WorkspaceLifecycleDialog::new(
            WorkspaceLifecycleKind::Add,
            "scratch".to_owned(),
            PathBuf::from("/repo/scratch"),
            &source,
        );
        dialog.input = "../new".to_owned();
        dialog.command = Some(source.add_spec(Path::new("/repo/new"), "new"));
        dialog.base = base.map(ToOwned::to_owned);
        dialog
    }

    fn rendered_rows(dialog: &mut WorkspaceLifecycleDialog, width: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, 24)).expect("terminal");
        terminal
            .draw(|frame| dialog.render(frame))
            .expect("dialog renders");
        let buffer = terminal.backend().buffer();
        (0..24)
            .map(|y| {
                (0..width)
                    .map(|x| buffer[(x, y)].symbol())
                    .collect::<String>()
                    .trim()
                    .to_owned()
            })
            .collect()
    }

    #[test]
    fn add_confirmation_shows_every_commit_the_workspace_starts_from() {
        let base = "\u{1b}[1m\u{1b}[38;5;5mab\u{1b}[0m\u{1b}[38;5;8mcd\u{1b}[39m main | Trunk\nefgh Side\n";
        for width in [44, 80] {
            let rows = rendered_rows(&mut reviewed_add_dialog(Some(base)), width);
            let first = rows
                .iter()
                .position(|row| row == "Starts from abcd main | Trunk")
                .unwrap_or_else(|| panic!("missing base at width {width}: {rows:#?}"));
            assert_eq!(rows[first + 1], "efgh Side");
            assert!(rows.iter().any(|row| row == "Exact command"));
        }

        let lines = base_lines(Some(base));
        let dim = lines[0]
            .spans
            .iter()
            .find(|span| span.content == "cd")
            .expect("dim id suffix");
        assert_eq!(dim.style.fg, styles::dialog_supporting().fg);
    }

    #[test]
    fn add_confirmation_does_not_guess_an_unresolved_base() {
        let rows = rendered_rows(&mut reviewed_add_dialog(None), 80);
        assert!(
            rows.iter()
                .any(|row| row == "Starts from jj's default (commit unavailable)")
        );
    }

    #[test]
    fn forget_is_explicit_and_cancelable_without_a_command() {
        let source = JjWorkspaces::default().with_repository("/repo/default");
        let mut dialog = WorkspaceLifecycleDialog::new(
            WorkspaceLifecycleKind::Forget,
            "scratch".to_owned(),
            PathBuf::from("/repo/scratch"),
            &source,
        );

        assert!(matches!(
            dialog.input(key(KeyCode::Char('q')), &source),
            DialogDecision::Cancel
        ));
        render_dialog(&mut dialog, 80, 24);
        assert!(dialog.can_confirm);
        let DialogDecision::Run(spec, kind, preferred) = dialog.input(key(KeyCode::Enter), &source)
        else {
            panic!("enter should confirm forget");
        };
        assert_eq!(kind, WorkspaceLifecycleKind::Forget);
        assert_eq!(preferred, None);
        assert!(
            spec.command_preview()
                .command_line
                .ends_with("workspace forget scratch")
        );
    }

    #[test]
    fn repeat_and_release_cannot_confirm_a_reviewed_command() {
        let source = JjWorkspaces::default().with_repository("/repo/default");
        let mut dialog = WorkspaceLifecycleDialog::new(
            WorkspaceLifecycleKind::Forget,
            "scratch".to_owned(),
            PathBuf::from("/repo/scratch"),
            &source,
        );
        render_dialog(&mut dialog, 80, 24);
        assert!(dialog.can_confirm);

        let mut repeat = key(KeyCode::Enter);
        repeat.kind = KeyEventKind::Repeat;
        assert!(matches!(
            dialog.input(repeat, &source),
            DialogDecision::Stay
        ));

        let mut release = key(KeyCode::Enter);
        release.kind = KeyEventKind::Release;
        assert!(matches!(
            dialog.input(release, &source),
            DialogDecision::Stay
        ));
        assert!(matches!(
            dialog.input(key(KeyCode::Enter), &source),
            DialogDecision::Run(..)
        ));
    }

    #[test]
    fn narrow_confirmation_renders_in_bounds_and_can_scroll_to_the_command() {
        let source = JjWorkspaces::default().with_repository("/repo/default");
        let mut dialog = WorkspaceLifecycleDialog::new(
            WorkspaceLifecycleKind::Forget,
            "scratch".to_owned(),
            PathBuf::from("/repo/scratch"),
            &source,
        );
        for _ in 0..8 {
            assert!(matches!(
                dialog.input(key(KeyCode::Down), &source),
                DialogDecision::Stay
            ));
        }

        let backend = TestBackend::new(28, 8);
        let mut terminal = Terminal::new(backend).expect("test terminal");
        terminal
            .draw(|frame| dialog.render(frame))
            .expect("narrow confirmation renders");
        assert!(!dialog.can_confirm);
        assert!(matches!(
            dialog.input(key(KeyCode::Enter), &source),
            DialogDecision::Stay
        ));
        assert!(matches!(
            dialog.input(key(KeyCode::Char('y')), &source),
            DialogDecision::Stay
        ));

        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(rendered.contains("Forget"));
        assert!(!rendered.contains('┌'));
    }

    #[test]
    fn wrapped_command_uses_rendered_lines_for_narrow_review() {
        let lines = wrap_command_line("jj workspace forget scratch", 10);
        let rendered = lines.iter().map(Line::to_string).collect::<Vec<_>>();

        assert_eq!(rendered, ["jj workspa", "ce forget ", "scratch"]);

        let root = PathBuf::from(format!("/repo/{}", "long directory ".repeat(20)));
        let source = JjWorkspaces::default().with_repository(&root);
        let mut dialog = WorkspaceLifecycleDialog::new(
            WorkspaceLifecycleKind::Forget,
            "tailmarker".to_owned(),
            root,
            &source,
        );
        render_dialog(&mut dialog, 40, 12);
        let _ = dialog.input(key(KeyCode::End), &source);
        let mut terminal = Terminal::new(TestBackend::new(40, 12)).expect("test terminal");
        terminal
            .draw(|frame| dialog.render(frame))
            .expect("long command renders");
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(
            rendered.contains("tailmarker"),
            "the exact command's end remains reachable"
        );
        let end = dialog.scroll;
        assert!(end > 0);
        let _ = dialog.input(key(KeyCode::Up), &source);
        render_dialog(&mut dialog, 40, 12);
        assert_eq!(dialog.scroll, end - 1);
    }
}
