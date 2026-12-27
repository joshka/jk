//! The two parts of a list screen: the list jj printed, and an answer about its selection.
//!
//! The answer comes after the list, as it would in a shell: below it, or beside it when the
//! terminal is wide. A question or a menu takes the answer's place, so nothing ever floats over the
//! list.
//!
//! The split of the frame being drawn is kept per thread, so each view's own layout code and render
//! functions stay as they are.

use std::cell::Cell;

use ratatui::layout::Rect;

/// What the list needs, as lines and columns.
#[derive(Clone, Copy, Debug)]
pub struct ListSize {
    /// The lines of the whole list.
    pub lines: usize,
    /// The columns of its widest line.
    pub columns: usize,
}

/// The width from which the answer goes beside the list.
const BESIDE: u16 = 180;

/// The least rows for a list and an answer, one above the other.
const BELOW: u16 = 16;

/// The least rows that can spare one between the list and its answer.
const GAP: u16 = 20;

thread_local! {
    static LIST: Cell<Option<ListSize>> = const { Cell::new(None) };
    static NOTE: Cell<Option<&'static str>> = const { Cell::new(None) };
    static ANSWER: Cell<Option<Rect>> = const { Cell::new(None) };
    static PANEL_TOP: Cell<Option<u16>> = const { Cell::new(None) };
    static LIST_BOTTOM: Cell<u16> = const { Cell::new(0) };
    static LIST_LIMIT: Cell<Option<u16>> = const { Cell::new(None) };
}

/// Splits the next frame for a list of this size, or gives it all to the view.
pub fn set_list(list: Option<ListSize>) {
    LIST.set(list);
    ANSWER.set(None);
    NOTE.set(None);
}

/// Says on the title row that the answer is hidden, and how to show it.
pub fn answer_hidden() {
    NOTE.set(Some("p preview"));
}

/// Why this list has no answer, for the title row.
pub(crate) fn note() -> Option<&'static str> {
    NOTE.get()
}

/// Starts a frame whose list ends at `limit`, the top row of the panel over it.
pub fn limit_list(limit: Option<u16>) {
    LIST_LIMIT.set(limit);
    PANEL_TOP.set(None);
}

/// Remembers where a docked panel below the list starts.
pub(crate) fn panel_opened(top: u16) {
    PANEL_TOP.set(Some(top));
}

/// The row where a panel covers the end of the list, if it does.
///
/// The panel's size is known only once it is drawn, so the frame is then drawn again with a shorter
/// list. That keeps the selected row, which the panel is asking about, in view.
#[must_use]
pub fn covered_from() -> Option<u16> {
    PANEL_TOP.get().filter(|top| *top < LIST_BOTTOM.get())
}

/// Where the answer goes in this frame, if there is room for one.
#[must_use]
pub fn answer_area() -> Option<Rect> {
    ANSWER.get()
}

/// Takes the answer's part off a view's content, and remembers it.
#[must_use]
pub fn list_area(content: Rect) -> Rect {
    let mut list = split(content);
    if let Some(limit) = LIST_LIMIT.get() {
        list.height = list.height.min(limit.saturating_sub(list.y)).max(1);
    }
    LIST_BOTTOM.set(list.bottom());
    list
}

fn split(content: Rect) -> Rect {
    let Some(list) = LIST.get() else {
        return content;
    };
    let columns = u16::try_from(list.columns).unwrap_or(u16::MAX);
    let lines = u16::try_from(list.lines).unwrap_or(u16::MAX);
    let (list, answer) = if content.width >= BESIDE {
        let width = columns.saturating_add(5).clamp(60, content.width * 11 / 20);
        cut(content, width, true)
    } else if content.height >= BELOW {
        // The list takes only the rows it needs, so the answer follows it without a gap.
        cut(
            content,
            lines.saturating_add(1).clamp(4, content.height / 2 + 1),
            false,
        )
    } else {
        // The title and hint rows are the other two.
        NOTE.set(Some("preview needs 18 rows"));
        return content;
    };
    ANSWER.set(Some(answer));
    // An empty row ends the list, so the answer's heading doesn't read as one more of its rows.
    if content.width < BESIDE && content.height >= GAP {
        return Rect {
            height: list.height - 1,
            ..list
        };
    }
    list
}

const fn cut(area: Rect, size: u16, beside: bool) -> (Rect, Rect) {
    if beside {
        let list = Rect {
            width: size,
            ..area
        };
        let answer = Rect {
            x: area.x + size,
            width: area.width - size,
            ..area
        };
        (list, answer)
    } else {
        let list = Rect {
            height: size,
            ..area
        };
        let answer = Rect {
            y: area.y + size,
            height: area.height - size,
            ..area
        };
        (list, answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: ListSize = ListSize {
        lines: 6,
        columns: 70,
    };

    fn split_of(list: ListSize, width: u16, height: u16) -> (Rect, Option<Rect>) {
        set_list(Some(list));
        limit_list(None);
        (list_area(Rect::new(0, 1, width, height)), answer_area())
    }

    #[test]
    fn the_answer_follows_the_rows_the_list_needs() {
        let (list, answer) = split_of(LIST, 100, 30);
        assert_eq!((list.y, list.height), (1, 6));
        // One empty row lies between them.
        assert_eq!(answer, Some(Rect::new(0, 8, 100, 23)));
    }

    #[test]
    fn a_long_list_takes_half_the_screen() {
        let (list, answer) = split_of(ListSize { lines: 400, ..LIST }, 100, 30);
        assert_eq!(list.height, 15);
        assert_eq!(answer.map(|answer| answer.height), Some(14));
    }

    #[test]
    fn a_wide_screen_puts_the_answer_beside_the_list() {
        let (list, answer) = split_of(LIST, 200, 30);
        assert_eq!(list, Rect::new(0, 1, 75, 30));
        assert_eq!(answer, Some(Rect::new(75, 1, 125, 30)));
    }

    #[test]
    fn a_short_screen_keeps_the_list_whole_and_says_why() {
        let (list, answer) = split_of(LIST, 100, 15);
        assert_eq!((list.height, answer), (15, None));
        assert_eq!(note(), Some("preview needs 18 rows"));
        // With the title and hint rows, this is 18.
        assert!(split_of(LIST, 100, 16).1.is_some());
        assert_eq!(note(), None);
    }

    #[test]
    fn a_view_without_an_answer_has_the_whole_screen() {
        set_list(None);
        limit_list(None);
        let screen = Rect::new(0, 1, 100, 30);
        assert_eq!(list_area(screen), screen);
        assert_eq!(answer_area(), None);
    }

    #[test]
    fn a_tall_panel_shortens_the_list() {
        let _ = split_of(ListSize { lines: 20, ..LIST }, 100, 30);
        panel_opened(12);
        assert_eq!(covered_from(), Some(12));
        limit_list(covered_from());
        assert_eq!(list_area(Rect::new(0, 1, 100, 30)).bottom(), 12);
        panel_opened(12);
        assert_eq!(covered_from(), None);
    }
}
