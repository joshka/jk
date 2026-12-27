//! A change as an answer: the rest of its description, then what it did to each file.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::widgets::Paragraph;
use ratatui_diff::{Diff, DiffDocument, DiffState, ViewMode};

use crate::ansi_text::strip_ansi;
use crate::surface;

/// The narrowest pane that can show two files side by side.
pub const SIDE_BY_SIDE: u16 = 100;

/// A change, with one scroll position for its description and its diff.
#[derive(Debug)]
pub struct Change {
    description: Vec<String>,
    diff: DiffDocument,
    state: DiffState,
    query: String,
    /// The current match, when it is in the description.
    described: Option<usize>,
    /// Whether the next frame scrolls to the current match.
    reveal: bool,
}

impl Change {
    /// Reads a description, a NUL, and a Git patch.
    ///
    /// Returns nothing for output that isn't a change, such as an error from jj, so the caller can
    /// show it as it is.
    #[must_use]
    pub fn parse(output: &str) -> Option<Self> {
        let output = strip_ansi(output);
        let (description, patch) = output.split_once('\0')?;
        let diff = if patch.trim().is_empty() {
            DiffDocument::new(Vec::new()).ok()?
        } else {
            // The file's title bar already names it, so its Git header would only repeat that.
            let mut files = DiffDocument::parse(patch).ok()?.files().to_vec();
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
        if diff.files().is_empty() {
            if !description.is_empty() {
                description.push(String::new());
            }
            description.push("(empty)".to_owned());
        } else if !description.is_empty() {
            description.push(String::new());
        }
        Some(Self {
            description,
            diff,
            state: DiffState::new(),
            query: String::new(),
            described: None,
            reveal: false,
        })
    }

    /// Finds a text in the description and the files, and returns how often it is there.
    pub fn search(&mut self, query: &str) -> usize {
        query.clone_into(&mut self.query);
        self.described = None;
        self.reveal = false;
        self.state.set_search(&self.diff, query, None);
        self.described_matches().len() + self.state.search_matches().len()
    }

    /// The description's lines that match.
    fn described_matches(&self) -> Vec<usize> {
        let query = self.query.as_str();
        let matches = |line: &String| !query.is_empty() && line.contains(query);
        (0..self.description.len())
            .filter(|index| matches(&self.description[*index]))
            .collect()
    }

    /// Makes a match the current one. Returns its row if it is in the description; one in a file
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
        let intro = self.description.len();
        let mode = if side_by_side && area.width >= SIDE_BY_SIDE {
            ViewMode::Split
        } else {
            ViewMode::Unified
        };
        let widget = Diff::new(&self.diff)
            .theme(surface::diff_theme())
            .mode(mode);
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
        let shown = self.description.get(scroll..).unwrap_or_default();
        let height = u16::try_from(shown.len())
            .unwrap_or(u16::MAX)
            .min(area.height);
        frame.render_widget(Paragraph::new(shown.join("\n")), Rect { height, ..area });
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
            bleed(frame, below);
        }
        scroll
    }

    /// The row to scroll to for the next or previous hunk (`}`, `{`) or file (`]`, `[`).
    pub fn jump(&mut self, scroll: usize, key: char) -> usize {
        let intro = self.description.len();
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
        let change = Change::parse(&format!("\nWhy.\n\0{PATCH}")).expect("change");
        assert_eq!(change.description, ["Why.", ""]);
        assert_eq!(change.diff.files().len(), 1);
    }

    #[test]
    fn an_empty_change_says_so() {
        let change = Change::parse("\0").expect("change");
        assert_eq!(change.description, ["(empty)"]);
    }

    #[test]
    fn an_error_is_not_a_change() {
        assert!(Change::parse("Error: Revision `x` doesn't exist\n").is_none());
    }

    #[test]
    fn a_search_counts_the_description_and_then_the_files() {
        let mut change = Change::parse(&format!("Why three.\n\0{PATCH}")).expect("change");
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
        let mut change = Change::parse(&format!("Why.\n\0{patch}")).expect("change");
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
