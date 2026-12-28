//! The one scrollbar that every scrolling region uses.
//!
//! It shows how much is out of view and where, so it is drawn only when something is. There is no
//! track line and the cells keep their background, so it stays quieter than what it scrolls.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::prelude::Style;
use tui_scrollbar::{ScrollBar, ScrollLengths};

use crate::surface;

/// Draws a scrollbar in the column just right of `body`, if `body` can't show all its rows.
///
/// `rows` is the length of the whole content and `offset` its first visible row. Callers keep that
/// column free whether or not the content scrolls, so text doesn't move when the bar appears.
pub fn beside(frame: &mut Frame<'_>, body: Rect, rows: usize, offset: usize) {
    let height = usize::from(body.height);
    let column = Rect {
        x: body.right(),
        width: 1,
        ..body
    }
    .intersection(frame.area());
    if rows <= height || column.is_empty() {
        return;
    }
    let bar = ScrollBar::vertical(ScrollLengths {
        content_len: rows,
        viewport_len: height,
    })
    .offset(offset)
    .track_style(Style::new())
    .thumb_style(surface::thumb());
    frame.render_widget(&bar, column);
}

/// Draws a scrollbar for the part of a panel that scrolls.
///
/// A docked panel fills the screen to its right edge, so its bar goes there, like every other
/// screen's. A centered panel's bar goes just right of `body`.
pub fn in_panel(frame: &mut Frame<'_>, body: Rect, rows: usize, offset: usize) {
    let body = if surface::has_tints() {
        let edge = frame.area().right().saturating_sub(1);
        Rect {
            width: edge.saturating_sub(body.x),
            ..body
        }
    } else {
        body
    };
    beside(frame, body, rows, offset);
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;

    /// The last column of a 4x4 screen whose body is the other three.
    fn bar(rows: usize, offset: usize) -> String {
        let mut terminal = Terminal::new(TestBackend::new(4, 4)).expect("test backend");
        terminal
            .draw(|frame| beside(frame, Rect::new(0, 0, 3, 4), rows, offset))
            .expect("frame renders");
        let buffer = terminal.backend().buffer();
        assert!((0..4).all(|y| (0..3).all(|x| buffer[(x, y)].symbol() == " ")));
        (0..4).map(|y| buffer[(3, y)].symbol()).collect()
    }

    #[test]
    fn shows_only_when_rows_are_hidden() {
        assert_eq!(bar(0, 0), "    ");
        assert_eq!(bar(4, 0), "    ");
        assert_ne!(bar(5, 0), "    ");
    }

    #[test]
    fn follows_the_offset_from_end_to_end() {
        assert_eq!(bar(8, 0), "██  ");
        assert_eq!(bar(8, 2), " ██ ");
        assert_eq!(bar(8, 4), "  ██");
        assert_eq!(bar(8, 100), "  ██");
    }

    #[test]
    fn stays_inside_the_screen() {
        let mut terminal = Terminal::new(TestBackend::new(4, 4)).expect("test backend");
        terminal
            .draw(|frame| beside(frame, frame.area(), 100, 0))
            .expect("a body without a free column gets no bar");
    }
}
