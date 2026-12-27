//! A change as an answer: what it is, the rest of its description, then what it did to each file.
//!
//! The change keeps the colors jj gives its IDs, author, date and bookmarks. Its code is colored by
//! language, in the terminal's own colors.

use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::prelude::{Line, Modifier, Span};
use ratatui::widgets::Paragraph;
use ratatui_diff::{
    Diff, DiffDocument, DiffState, FileSyntax, SyntaxError, SyntaxHighlighter, SyntaxSource,
    SyntaxStyles, ViewMode,
};

use crate::ansi_text::strip_ansi;
use crate::surface::{self, Hue};

/// The narrowest pane that can show two files side by side.
const SIDE_BY_SIDE: u16 = 100;

/// The jj template that [`Change::parse`] reads, before the Git patch.
pub const TEMPLATE: &str = concat!(
    r#"format_short_change_id(self.change_id()) ++ "\0""#,
    r#" ++ format_short_commit_header(self) ++ "\0""#,
    r#" ++ description.lines().skip(1).join("\n") ++ "\0""#,
);

/// A change, with one scroll position for its description and its diff.
#[derive(Debug)]
pub struct Change {
    id: Line<'static>,
    /// jj's line about the change: its IDs, author, date and bookmarks.
    header: Line<'static>,
    description: Vec<String>,
    /// Whether the header is part of it, because no list row says the same.
    full: bool,
    diff: DiffDocument,
    code: Option<SyntaxStyles>,
    state: DiffState,
    query: String,
    /// The current match, when it is above the files.
    described: Option<usize>,
    /// Whether the next frame scrolls to the current match.
    reveal: bool,
}

impl Change {
    /// Reads what `jj show --git -T` prints for [`TEMPLATE`], in color.
    ///
    /// Returns nothing for output that isn't a change, such as an error from jj, so the caller can
    /// show it as it is. Coloring the code takes a moment, so call this away from the drawing
    /// thread.
    #[must_use]
    pub fn parse(output: &str) -> Option<Self> {
        let mut parts = output.splitn(4, '\0');
        let (id, header) = (parts.next()?, parts.next()?);
        let (description, patch) = (strip_ansi(parts.next()?), strip_ansi(parts.next()?));
        let line = |rendered: &str| {
            let text = crate::rendered_text(rendered.trim());
            text.lines.into_iter().next().unwrap_or_default()
        };
        let diff = if patch.trim().is_empty() {
            DiffDocument::new(Vec::new()).ok()?
        } else {
            // The file's title bar already names it, so its Git header would only repeat that.
            let mut files = DiffDocument::parse(&patch).ok()?.files().to_vec();
            for file in &mut files {
                file.metadata
                    .retain(|line| !line.starts_with("diff --git ") && !line.starts_with("index "));
            }
            DiffDocument::new(files).ok()?
        };
        let mut description = description
            .trim()
            .lines()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        if !description.is_empty() {
            description.push(String::new());
        }
        if diff.files().is_empty() {
            description.push("(empty)".to_owned());
        }
        Some(Self {
            id: line(id),
            header: line(header),
            description,
            full: false,
            // Without tints, the red and green of a line's text are what marks it.
            code: surface::has_tints().then(|| color_code(&diff)).flatten(),
            diff,
            state: DiffState::new(),
            query: String::new(),
            described: None,
            reveal: false,
        })
    }

    /// The change ID, in jj's colors.
    #[must_use]
    pub const fn id(&self) -> &Line<'static> {
        &self.id
    }

    /// Whether to show jj's line about the change. A list beside it already says the same.
    pub const fn set_full(&mut self, full: bool) {
        self.full = full;
    }

    /// The lines above the files.
    fn intro(&self) -> Vec<Line<'static>> {
        let mut lines = Vec::new();
        if self.full && self.header.width() > 0 {
            lines.extend([self.header.clone(), Line::default()]);
        }
        lines.extend(self.description.iter().map(|line| describe(line)));
        lines
    }

    /// Finds a text in the description and the files, and returns how often it is there.
    pub fn search(&mut self, query: &str) -> usize {
        query.clone_into(&mut self.query);
        self.described = None;
        self.reveal = false;
        self.state.set_search(&self.diff, query, None);
        self.described_matches().len() + self.state.search_matches().len()
    }

    /// The lines above the files that match.
    fn described_matches(&self) -> Vec<usize> {
        if self.query.is_empty() {
            return Vec::new();
        }
        let lines = self.intro().into_iter().enumerate();
        lines
            .filter(|(_, line)| line.to_string().contains(&self.query))
            .map(|(index, _)| index)
            .collect()
    }

    /// Makes a match the current one. Returns its row if it is above the files; one in a file
    /// scrolls into view when it is drawn, because only then is its row known.
    pub fn select_match(&mut self, index: usize) -> Option<usize> {
        let described = self.described_matches();
        self.described = described.get(index).copied();
        if self.described.is_some() {
            return self.described;
        }
        let wanted = Some(index - described.len());
        for _ in 0..self.state.search_matches().len() {
            if self.state.active_match() == wanted {
                break;
            }
            self.state.next_match();
        }
        self.reveal = true;
        None
    }

    /// Draws from a row of the whole change, and returns the row after keeping it in range.
    pub fn render(
        &mut self,
        frame: &mut Frame<'_>,
        area: Rect,
        scroll: usize,
        side_by_side: bool,
    ) -> usize {
        if area.is_empty() {
            return scroll;
        }
        // The diff starts two columns early, which puts its file names where all text starts and
        // its fold and change marks in the margin.
        let lead = area.x.min(2);
        let wide = Rect {
            x: area.x - lead,
            width: (area.width + lead + 2).min(frame.area().right() - (area.x - lead)),
            ..area
        };
        let lines = self.intro();
        let intro = lines.len();
        let mode = if side_by_side && area.width >= SIDE_BY_SIDE {
            ViewMode::Split
        } else {
            ViewMode::Unified
        };
        let theme = surface::diff_theme();
        let plain = || Diff::new(&self.diff).theme(theme).mode(mode);
        let widget = self
            .code
            .as_ref()
            .and_then(|code| plain().syntax_styles(code).ok())
            .unwrap_or_else(plain);
        // The diff only knows its length once it is laid out for this width.
        if !self.diff.files().is_empty() {
            frame.render_stateful_widget(&widget, wide, &mut self.state);
        }
        let rows = if self.diff.files().is_empty() {
            0
        } else {
            self.state.row_count()
        };
        let revealed = std::mem::take(&mut self.reveal) && rows > 0;
        let scroll = if revealed {
            intro + self.state.offset()
        } else {
            scroll
        };
        let scroll = scroll.min((intro + rows).saturating_sub(usize::from(area.height)));

        frame.render_widget(ratatui::widgets::Clear, wide);
        frame.render_widget(
            ratatui::widgets::Block::new().style(surface::preview()),
            wide,
        );
        let shown = lines.get(scroll..).unwrap_or_default();
        let height = u16::try_from(shown.len())
            .unwrap_or(u16::MAX)
            .min(area.height);
        frame.render_widget(Paragraph::new(shown.to_vec()), Rect { height, ..area });
        surface::keep_readable(frame, Rect { height, ..area });
        let current = self.described.and_then(|line| line.checked_sub(scroll));
        surface::mark_matches(frame, Rect { height, ..area }, &self.query, current);
        let below = Rect {
            y: area.y + height,
            height: area.height - height,
            ..wide
        };
        if rows > 0 && !below.is_empty() {
            self.state.start();
            let offset = isize::try_from(scroll.saturating_sub(intro)).unwrap_or(isize::MAX);
            self.state.scroll_lines(offset);
            frame.render_stateful_widget(&widget, below, &mut self.state);
            surface::recolor_code(frame, below, &theme);
            bleed(frame, below);
        }
        scroll
    }

    /// The rows of the whole change, once it is drawn.
    #[must_use]
    pub fn row_count(&self) -> usize {
        let rows = if self.diff.files().is_empty() {
            0
        } else {
            self.state.row_count()
        };
        self.files_start() + rows
    }

    /// The row where the files start, after the description.
    #[must_use]
    pub fn files_start(&self) -> usize {
        self.intro().len()
    }

    /// The path of each file, as it is now, or as it was if it is gone.
    #[must_use]
    pub fn file_paths(&self) -> Vec<&str> {
        let files = self.diff.files().iter();
        files
            .map(|file| file.new_path.as_deref().or(file.old_path.as_deref()))
            .map(Option::unwrap_or_default)
            .collect()
    }

    /// The row to scroll to for a file, by its place in [`Self::file_paths`].
    pub fn file_start(&mut self, file: usize) -> usize {
        self.state.start();
        for _ in 0..file {
            self.state.next_file();
        }
        self.files_start() + self.state.offset()
    }

    /// The file at a row.
    pub fn file_at(&mut self, scroll: usize) -> usize {
        // Rows are only known once the change is drawn.
        if self.state.row_count() == 0 {
            return 0;
        }
        (1..self.diff.files().len())
            .take_while(|file| self.file_start(*file) <= scroll)
            .last()
            .unwrap_or_default()
    }

    /// The row to scroll to for the next or previous hunk (`}`, `{`) or file (`]`, `[`).
    pub fn jump(&mut self, scroll: usize, key: char) -> usize {
        let intro = self.files_start();
        if scroll < intro {
            // The first file starts right after the description.
            return match key {
                ']' | '}' => intro,
                _ => 0,
            };
        }
        let before = self.state.offset();
        match key {
            ']' => self.state.next_file(),
            '[' => self.state.previous_file(),
            '}' => self.state.next_hunk(),
            _ => self.state.previous_hunk(),
        }
        if matches!(key, '[' | '{') && self.state.offset() == before {
            return 0;
        }
        intro + self.state.offset()
    }
}

/// Colors the parts of a description's line that aren't prose: trailers, links and code.
fn describe(line: &str) -> Line<'static> {
    if let Some((key, value)) = line.split_once(": ")
        && key.contains('-')
        && key.starts_with(|first: char| first.is_ascii_uppercase())
        && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        let key = Span::styled(format!("{key}: "), surface::supporting());
        return Line::from(vec![
            key,
            Span::styled(value.to_owned(), surface::colored(Hue::Cyan)),
        ]);
    }
    let mut spans = Vec::new();
    // Every second part is between backticks, unless the last one is never closed.
    let parts = line.split('`').collect::<Vec<_>>();
    for (index, part) in parts.iter().enumerate() {
        if index % 2 == 1 && index + 1 < parts.len() {
            let code = Span::styled(format!("`{part}`"), surface::colored(Hue::Yellow));
            spans.push(code);
            continue;
        }
        let part = if index % 2 == 1 {
            format!("`{part}")
        } else {
            (*part).to_owned()
        };
        for word in part.split_inclusive(' ') {
            let style = if word.starts_with("https://") || word.starts_with("http://") {
                surface::colored(Hue::Blue).add_modifier(Modifier::UNDERLINED)
            } else {
                ratatui::style::Style::new()
            };
            let text = word.trim_end_matches(' ');
            spans.push(Span::styled(text.to_owned(), style));
            spans.push(Span::raw(word[text.len()..].to_owned()));
        }
    }
    Line::from(spans)
}

/// Colors every file in a language that is known. The rest keep the colors of their lines.
fn color_code(diff: &DiffDocument) -> Option<SyntaxStyles> {
    static HIGHLIGHTER: OnceLock<Option<SyntaxHighlighter>> = OnceLock::new();
    let highlighter = HIGHLIGHTER
        .get_or_init(|| SyntaxHighlighter::bundled(surface::CODE_THEME).ok())
        .as_ref()?;
    let mut known = HashMap::new();
    let mut files = Vec::new();
    for (file, changed) in diff.files().iter().enumerate() {
        let path = changed.new_path.as_deref().or(changed.old_path.as_deref());
        let Some(path) = path.map(Path::new) else {
            continue;
        };
        // Some languages go by a file's whole name, such as `Makefile`.
        let names = [path.extension(), path.file_name()];
        let language = names
            .into_iter()
            .flatten()
            .filter_map(|name| name.to_str())
            .find(|name| {
                *known
                    .entry(*name)
                    .or_insert_with(|| has_language(highlighter, name))
            });
        if let Some(language) = language {
            files.push(FileSyntax {
                file,
                language,
                source: SyntaxSource::Retained,
            });
        }
    }
    // One file with a line that is too long would leave all of them plain.
    loop {
        match highlighter.prepare(diff, &files) {
            Ok(styles) => return Some(styles),
            Err(
                SyntaxError::LimitExceeded { position, .. } | SyntaxError::Engine { position, .. },
            ) if files.iter().any(|input| input.file == position.file) => {
                files.retain(|input| input.file != position.file);
            }
            Err(_) => return None,
        }
    }
}

fn has_language(highlighter: &SyntaxHighlighter, language: &str) -> bool {
    let sample = DiffDocument::from_text("", "a");
    let input = FileSyntax {
        file: 0,
        language,
        source: SyntaxSource::Retained,
    };
    highlighter.prepare(&sample, &[input]).is_ok()
}

/// Continues each row's background into the columns beside it, so bars run from edge to edge.
fn bleed(frame: &mut Frame<'_>, area: Rect) {
    let buffer = frame.buffer_mut();
    for y in area.top()..area.bottom() {
        let left = buffer[(area.left(), y)].bg;
        let right = buffer[(area.right() - 1, y)].bg;
        if area.left() > 0 {
            buffer[(area.left() - 1, y)].set_bg(left);
        }
        if area.right() < buffer.area.right() {
            buffer[(area.right(), y)].set_bg(right);
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use super::*;

    const PATCH: &str = "diff --git a/a.rs b/a.rs\nindex 1..2 100644\n--- a/a.rs\n+++ b/a.rs\n\
        @@ -1,2 +1,2 @@\n one\n-two\n+three\n";

    #[test]
    fn a_change_has_a_description_and_files() {
        let change = Change::parse(&format!("id\0header\0\nWhy.\n\0{PATCH}")).expect("change");
        assert_eq!(change.description, ["Why.", ""]);
        assert_eq!(change.diff.files().len(), 1);
    }

    #[test]
    fn an_empty_change_says_so() {
        let change = Change::parse("id\0header\0\0").expect("change");
        assert_eq!(change.description, ["(empty)"]);
    }

    #[test]
    fn a_full_change_starts_with_its_header() {
        let output = format!("id\0\u{1b}[35mheader\u{1b}[0m\0Why.\n\0{PATCH}");
        let mut change = Change::parse(&output).expect("change");
        assert_eq!(change.search("header"), 0);
        change.set_full(true);
        assert_eq!(change.search("header"), 1);
        assert_eq!(change.intro()[0].to_string(), "header");
        assert_eq!(change.jump(0, ']'), 4);
    }

    #[test]
    fn files_can_be_gone_to_by_number() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let added = "+line\n".repeat(20);
        let file = |name: &str| {
            format!(
                "diff --git a/{name} b/{name}\n--- a/{name}\n+++ b/{name}\n@@ -0,0 +1,20 @@\n{added}"
            )
        };
        let patch = [file("a"), file("b"), file("c")].concat();
        let output = format!("id\0header\0Why.\n\0{patch}");
        let mut change = Change::parse(&output).expect("change");
        assert_eq!(change.file_paths(), ["a", "b", "c"]);
        let mut terminal = Terminal::new(TestBackend::new(60, 12)).expect("terminal");
        terminal
            .draw(|frame| {
                change.render(frame, frame.area(), 0, false);
            })
            .expect("draw");
        assert_eq!(change.file_at(0), 0);
        let second = change.file_start(1);
        assert_eq!(change.file_at(second - 1), 0);
        assert_eq!(change.file_at(second), 1);
        assert_eq!(change.file_at(second + 1), 1);
    }

    #[test]
    fn code_has_colors_when_its_language_is_known() {
        let known = DiffDocument::parse(PATCH).expect("diff");
        let styles = color_code(&known).expect("styles");
        assert!(format!("{styles:?}").contains("Rgb"));
        let other = PATCH.replace("a.rs", "a.unheard");
        let unknown = DiffDocument::parse(&other).expect("diff");
        let styles = color_code(&unknown).expect("styles");
        assert!(!format!("{styles:?}").contains("Rgb"));
    }

    #[test]
    fn a_description_keeps_its_text_when_it_is_colored() {
        for line in [
            "Plain  text.",
            "Uses `code` and `more",
            "See https://example.test/a now",
            "Co-authored-by: A <a@example.test>",
            "Note: `x`",
            "",
        ] {
            assert_eq!(describe(line).to_string(), line);
        }
        assert_eq!(describe("Co-authored-by: A").spans.len(), 2);
        assert_eq!(describe("Uses `code` now").spans[2].content, "`code`");
    }

    #[test]
    fn an_error_is_not_a_change() {
        assert!(Change::parse("Error: Revision `x` doesn't exist\n").is_none());
    }

    #[test]
    fn a_search_counts_the_description_and_then_the_files() {
        let mut change =
            Change::parse(&format!("id\0header\0Why three.\n\0{PATCH}")).expect("change");
        assert_eq!(change.search("three"), 2);
        assert_eq!(change.select_match(0), Some(0));
        assert_eq!(change.select_match(1), None);
        assert_eq!(change.state.active_match(), Some(0));
        assert_eq!(change.search("four"), 0);
        assert_eq!(change.search(""), 0);
    }

    #[test]
    fn a_match_below_the_screen_scrolls_into_view() {
        use ratatui::Terminal;
        use ratatui::backend::TestBackend;

        let added = (0..40)
            .map(|line| format!("+line {line}"))
            .collect::<Vec<_>>();
        let added = added.join("\n");
        let patch = format!("diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -0,0 +1,40 @@\n{added}\n");
        let mut change = Change::parse(&format!("id\0header\0Why.\n\0{patch}")).expect("change");
        assert_eq!(change.search("line 35"), 1);
        change.select_match(0);
        let mut terminal = Terminal::new(TestBackend::new(60, 12)).expect("terminal");
        let mut scroll = 0;
        terminal
            .draw(|frame| scroll = change.render(frame, frame.area(), 0, false))
            .expect("draw");
        let screen = terminal.backend().to_string();
        assert!(screen.contains("line 35"), "{screen}");
        // It stays there on the next frame.
        terminal
            .draw(|frame| assert_eq!(change.render(frame, frame.area(), scroll, false), scroll))
            .expect("draw");
        assert_eq!(terminal.backend().to_string(), screen);
    }
}
