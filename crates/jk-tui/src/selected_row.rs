//! Interaction markers outside jj-owned output.
//!
//! Marker-only selection preserves every foreground, background, and attribute in the user's jj
//! palette, including light and monochrome terminals. Cursor and marks occupy independent cells.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::prelude::Style;

use crate::styles::FOCUS;
use crate::surface;

const GUTTER_WIDTH: u16 = 3;
/// The column at the right edge that is kept for [`crate::scrollbar`].
const SCROLLBAR_WIDTH: u16 = 1;

/// Returns the width available to jj after reserving the interaction gutter and the scrollbar.
#[must_use]
pub const fn content_width(terminal_width: u16) -> u16 {
    terminal_width.saturating_sub(GUTTER_WIDTH + SCROLLBAR_WIDTH)
}

/// Separates cursor/mark cells from repository content without overwriting either.
///
/// The column right of the content stays free for a scrollbar.
pub fn interaction_areas(area: Rect) -> (Rect, Rect) {
    let width = GUTTER_WIDTH.min(area.width);
    let gutter = Rect { width, ..area };
    let content = Rect {
        x: area.x.saturating_add(width),
        width: content_width(area.width),
        ..area
    };
    (gutter, content)
}

/// Paints a cursor anchor; an unfocused view retains its selection without active-control emphasis.
pub fn paint_cursor(
    frame: &mut Frame<'_>,
    gutter: Rect,
    rendered_line: usize,
    scroll_offset: usize,
    focused: bool,
) {
    paint_marker(
        frame,
        gutter,
        rendered_line,
        scroll_offset,
        (0, "›"),
        focused,
    );
}

/// Paints the selected object's continuation in the same cursor column.
pub fn paint_extent(
    frame: &mut Frame<'_>,
    gutter: Rect,
    rendered_line: usize,
    scroll_offset: usize,
    focused: bool,
) {
    paint_marker(
        frame,
        gutter,
        rendered_line,
        scroll_offset,
        (0, "·"),
        focused,
    );
}

/// Paints a persistent mark separately from the cursor and jj's working-copy node.
pub fn paint_mark(frame: &mut Frame<'_>, gutter: Rect, rendered_line: usize, scroll_offset: usize) {
    paint_marker(frame, gutter, rendered_line, scroll_offset, (1, "*"), false);
}

fn paint_marker(
    frame: &mut Frame<'_>,
    gutter: Rect,
    rendered_line: usize,
    scroll_offset: usize,
    marker: (u16, &str),
    focused: bool,
) {
    let (column, symbol) = marker;
    if gutter.is_empty() || column >= gutter.width {
        return;
    }
    let Some(visible_line) = rendered_line.checked_sub(scroll_offset) else {
        return;
    };
    let Ok(visible_line) = u16::try_from(visible_line) else {
        return;
    };
    if visible_line >= gutter.height {
        return;
    }
    let y = gutter.y + visible_line;
    let row = Rect {
        width: frame.area().right().saturating_sub(gutter.x),
        ..gutter
    };
    // The cursor becomes a filled edge once a tint carries the row; marks keep their symbol.
    if column == 0 && surface::select_rows(frame, row, y..y + 1, focused) {
        let edge = if focused {
            surface::accent()
        } else {
            surface::supporting()
        };
        frame.buffer_mut().set_string(gutter.x, y, "▌", edge);
        return;
    }
    let style = if focused { FOCUS } else { Style::default() };
    frame
        .buffer_mut()
        .set_string(gutter.x + column, gutter.y + visible_line, symbol, style);
}

/// How far a list moves in one step.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PageMove {
    Previous,
    Next,
    HalfPrevious,
    HalfNext,
}

/// The rows of a list that fit on the screen, as last drawn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Page(usize);

impl Default for Page {
    fn default() -> Self {
        Self(10)
    }
}

impl Page {
    pub(crate) fn set_rows(&mut self, rows: usize) {
        self.0 = rows.max(1);
    }

    /// The row that a move from the selected one ends on.
    pub(crate) fn step(self, selected: Option<usize>, rows: usize, to: PageMove) -> Option<usize> {
        let selected = selected?;
        let half = (self.0 / 2).max(1);
        let moved = match to {
            PageMove::Previous => selected.saturating_sub(self.0),
            PageMove::Next => selected.saturating_add(self.0),
            PageMove::HalfPrevious => selected.saturating_sub(half),
            PageMove::HalfNext => selected.saturating_add(half),
        };
        rows.checked_sub(1).map(|last| moved.min(last))
    }
}

#[cfg(test)]
mod tests {
    use ratatui::prelude::{Color, Modifier};

    use super::*;

    #[test]
    fn cursor_and_marks_preserve_repository_styles_and_symbols() {
        let backend = ratatui::backend::TestBackend::new(6, 1);
        let mut terminal = ratatui::Terminal::new(backend).expect("test backend should initialize");
        terminal
            .draw(|frame| {
                let (gutter, content) = interaction_areas(frame.area());
                let style = Style::new()
                    .fg(Color::Red)
                    .bg(Color::Blue)
                    .add_modifier(Modifier::ITALIC);
                frame
                    .buffer_mut()
                    .set_string(content.x, content.y, "@ +", style);
                paint_cursor(frame, gutter, 0, 0, true);
                paint_mark(frame, gutter, 0, 0);
            })
            .expect("frame renders");
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(0, 0)].symbol(), "›");
        assert_eq!(buffer[(1, 0)].symbol(), "*");
        assert_eq!(buffer[(3, 0)].symbol(), "@");
        for x in 3..6 {
            assert_eq!(buffer[(x, 0)].fg, Color::Red);
            assert_eq!(buffer[(x, 0)].bg, Color::Blue);
            assert!(buffer[(x, 0)].modifier.contains(Modifier::ITALIC));
        }
    }

    #[test]
    fn markers_stay_in_gutter_at_small_sizes_and_scroll_offsets() {
        for width in 0..5 {
            let backend = ratatui::backend::TestBackend::new(width, 2);
            let mut terminal =
                ratatui::Terminal::new(backend).expect("test backend should initialize");
            terminal
                .draw(|frame| {
                    let (gutter, content) = interaction_areas(frame.area());
                    assert_eq!(content.width, content_width(width));
                    paint_cursor(frame, gutter, 0, 1, true);
                    paint_cursor(frame, gutter, 4, 1, true);
                    paint_cursor(frame, gutter, usize::MAX, 0, true);
                    paint_mark(frame, gutter, 1, 1);
                })
                .expect("tiny frame renders");
            if width > 0 {
                assert_eq!(terminal.backend().buffer()[(0, 0)].symbol(), " ");
            }
        }
    }

    #[test]
    fn covered_list_retains_cursor_without_focus_emphasis() {
        let backend = ratatui::backend::TestBackend::new(3, 1);
        let mut terminal = ratatui::Terminal::new(backend).expect("test backend should initialize");
        terminal
            .draw(|frame| paint_cursor(frame, frame.area(), 0, 0, false))
            .expect("frame renders");
        assert_eq!(terminal.backend().buffer()[(0, 0)].symbol(), "›");
        assert_eq!(terminal.backend().buffer()[(0, 0)].fg, Color::Reset);
        assert!(
            !terminal.backend().buffer()[(0, 0)]
                .modifier
                .contains(Modifier::BOLD)
        );
    }

    #[test]
    fn pages_follow_the_height_of_the_list_and_stop_at_its_ends() {
        let mut page = Page::default();
        page.set_rows(8);
        assert_eq!(page.step(Some(1), 30, PageMove::Next), Some(9));
        assert_eq!(page.step(Some(1), 30, PageMove::HalfNext), Some(5));
        assert_eq!(page.step(Some(1), 30, PageMove::HalfPrevious), Some(0));
        assert_eq!(page.step(Some(20), 30, PageMove::Previous), Some(12));
        assert_eq!(page.step(Some(28), 30, PageMove::Next), Some(29));
        assert_eq!(page.step(None, 0, PageMove::Next), None);
    }
}
