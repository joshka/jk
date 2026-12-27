//! Draws jj's graph with joined-up branch symbols, and marks edges a command would change.
//!
//! jj draws its graph with box-drawing characters, whose nodes don't touch their lines. kitty added
//! [branch drawing symbols] in the private use area, U+F5D0 to U+F60D, and Ghostty draws them too.
//! They are swapped in one cell for one cell after the graph is drawn, so jj still decides the
//! graph's shape, colors and width. Other terminals keep jj's own characters.
//!
//! [branch drawing symbols]: https://github.com/kovidgoyal/kitty/pull/7805

use std::collections::HashSet;
use std::hash::BuildHasher;
use std::sync::OnceLock;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::prelude::Style;

use crate::ansi_text::strip_ansi;

/// Whether to use the branch symbols: `JK_GRAPH` is `branch` or `jj`, or else the terminal decides.
///
/// A terminal can't be asked whether it draws them, so this goes by the ones known to.
fn has_branch_symbols() -> bool {
    static KNOWN: OnceLock<bool> = OnceLock::new();
    *KNOWN.get_or_init(|| {
        let var = |name| std::env::var(name).unwrap_or_default();
        match var("JK_GRAPH").as_str() {
            "branch" => true,
            "jj" => false,
            _ => {
                let term = var("TERM");
                term.contains("kitty")
                    || term.contains("ghostty")
                    || var("TERM_PROGRAM") == "ghostty"
            }
        }
    })
}

/// A cell of a graph, as a line of jj's output and a column.
pub type Cell = (usize, usize);

/// The characters of a graph, before any are swapped.
#[derive(Clone, Debug, Default)]
pub struct Grid(Vec<Vec<char>>);

impl Grid {
    /// Reads the graph at the start of each line of jj's output.
    #[must_use]
    pub fn new(rendered: &str) -> Self {
        Self(
            strip_ansi(rendered)
                .lines()
                .map(|line| {
                    line.chars()
                        .take_while(|c| *c == ' ' || is_graph(*c))
                        .collect()
                })
                .collect(),
        )
    }

    fn at(&self, row: usize, column: usize) -> char {
        self.0
            .get(row)
            .and_then(|line| line.get(column))
            .copied()
            .unwrap_or(' ')
    }

    /// The column of the node on a line.
    #[must_use]
    pub fn node(&self, row: usize) -> Option<usize> {
        self.0.get(row)?.iter().position(|c| is_node(*c))
    }

    /// Whether the node on a line is a conflicted commit.
    #[must_use]
    pub fn conflicted(&self, row: usize) -> bool {
        self.node(row)
            .is_some_and(|column| self.at(row, column) == '×')
    }

    /// The cells of the edge from the node on a line down to its parent.
    ///
    /// It ends where it meets a line that was already there, as that part belongs to both.
    #[must_use]
    pub fn edge_down(&self, row: usize) -> Vec<Cell> {
        let mut cells = Vec::new();
        let Some(mut column) = self.node(row) else {
            return cells;
        };
        let mut row = row + 1;
        loop {
            let step: isize = match self.at(row, column) {
                '│' | '╷' | '├' | '┤' | '┼' => {
                    cells.push((row, column));
                    row += 1;
                    continue;
                }
                '╯' => -1,
                '╰' => 1,
                _ => return cells,
            };
            cells.push((row, column));
            loop {
                let Some(next) = column.checked_add_signed(step) else {
                    return cells;
                };
                column = next;
                match self.at(row, column) {
                    '─' | '┴' => cells.push((row, column)),
                    '╭' | '╮' => {
                        cells.push((row, column));
                        row += 1;
                        break;
                    }
                    _ => return cells,
                }
            }
        }
    }

    /// The lanes that pass between a line and the one after it, for a row put between them.
    #[must_use]
    pub fn lanes_after(&self, row: usize) -> String {
        let width = self.0.get(row).map_or(0, Vec::len);
        let lanes = (0..width)
            .map(|column| {
                if goes_down(self.at(row, column)) {
                    '│'
                } else {
                    ' '
                }
            })
            .collect::<String>();
        lanes.trim_end().to_owned()
    }

    fn symbol(&self, row: usize, column: usize) -> Option<char> {
        let c = self.at(row, column);
        // A node on the first line in view has nothing above it to join.
        let up = row > 0 && goes_down(self.at(row - 1, column));
        let down = goes_up(self.at(row + 1, column)) || row + 1 == self.0.len();
        Some(match c {
            '─' => '\u{f5d0}',
            '│' => '\u{f5d1}',
            '╭' => '\u{f5d6}',
            '╮' => '\u{f5d7}',
            '╰' => '\u{f5d8}',
            '╯' => '\u{f5d9}',
            // The curve shows which way the side line runs, which jj's plain T can't.
            '├' => match self.corner(row, column, 1) {
                Some('╯') => '\u{f5db}',
                Some('╮') => '\u{f5da}',
                _ => return None,
            },
            '┤' => match self.corner(row, column, -1) {
                Some('╰') => '\u{f5de}',
                Some('╭') => '\u{f5dd}',
                _ => return None,
            },
            '○' | '◆' => {
                let base = match (up, down) {
                    (false, false) => 0xf5ee,
                    (false, true) => 0xf5f6,
                    (true, false) => 0xf5f8,
                    (true, true) => 0xf5fa,
                };
                return char::from_u32(base + u32::from(c == '○'));
            }
            _ => return None,
        })
    }

    fn corner(&self, row: usize, mut column: usize, step: isize) -> Option<char> {
        loop {
            column = column.checked_add_signed(step)?;
            match self.at(row, column) {
                '─' => {}
                c => return Some(c),
            }
        }
    }
}

/// What a line of jj's output says beside its graph, without colors.
#[must_use]
pub fn text(line: &str) -> String {
    strip_ansi(line)
        .chars()
        .skip_while(|c| *c == ' ' || is_graph(*c))
        .collect()
}

const fn is_node(c: char) -> bool {
    matches!(c, '@' | '○' | '◆' | '×' | '◌')
}

const fn is_graph(c: char) -> bool {
    is_node(c)
        || matches!(
            c,
            '│' | '─'
                | '╭'
                | '╮'
                | '╰'
                | '╯'
                | '├'
                | '┤'
                | '┬'
                | '┴'
                | '┼'
                | '╷'
                | '┊'
                | '┄'
                | '~'
        )
}

const fn goes_down(c: char) -> bool {
    is_node(c) || matches!(c, '│' | '╭' | '╮' | '├' | '┤' | '┬' | '┼' | '╷' | '┊')
}

const fn goes_up(c: char) -> bool {
    is_node(c) || matches!(c, '│' | '╰' | '╯' | '├' | '┤' | '┴' | '┼' | '╷' | '┊' | '~')
}

/// Joins up a graph drawn in `area` from jj's output, whose first visible line is `scroll`.
pub fn join(frame: &mut Frame<'_>, area: Rect, rendered: &str, scroll: usize) {
    let grid = Grid::new(rendered);
    draw(frame, area, &grid, scroll, &HashSet::new(), Style::new());
}

/// Draws the graph over the one already in `area`, whose first row is line `scroll`.
///
/// `tentative` cells are drawn dotted in `style`: edges that don't exist yet.
pub fn draw(
    frame: &mut Frame<'_>,
    area: Rect,
    grid: &Grid,
    scroll: usize,
    tentative: &HashSet<Cell, impl BuildHasher>,
    style: Style,
) {
    let buffer = frame.buffer_mut();
    for y in 0..area.height {
        let row = scroll + usize::from(y);
        let Some(line) = grid.0.get(row) else {
            return;
        };
        for x in 0..area
            .width
            .min(u16::try_from(line.len()).unwrap_or(u16::MAX))
        {
            let column = usize::from(x);
            let cell = &mut buffer[(area.x + x, area.y + y)];
            let mut encoded = [0; 4];
            // An inserted row, such as an expanded description, isn't in the grid.
            if cell.symbol() != grid.at(row, column).encode_utf8(&mut encoded) {
                continue;
            }
            let changed = tentative.contains(&(row, column));
            let dotted = match grid.at(row, column) {
                '│' if changed => Some('┊'),
                '─' if changed => Some('┄'),
                _ => None,
            };
            let symbol = dotted.or_else(|| {
                has_branch_symbols()
                    .then(|| grid.symbol(row, column))
                    .flatten()
            });
            if let Some(symbol) = symbol {
                cell.set_char(symbol);
            }
            if changed {
                cell.set_style(style);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORK: &str = "@  a\n│  text\n│ ○  b\n│ │  text\n│ ○  c\n├─╯  text\n◆  d\n│  text\n~";

    #[test]
    fn nodes_join_the_lines_they_touch() {
        let grid = Grid::new(FORK);
        assert_eq!(grid.symbol(2, 2), Some('\u{f5f7}'));
        assert_eq!(grid.symbol(4, 2), Some('\u{f5fb}'));
        assert_eq!(grid.symbol(6, 0), Some('\u{f5fa}'));
        assert_eq!(grid.symbol(0, 0), None, "the working copy keeps its @");
    }

    #[test]
    fn a_fork_curves_the_way_it_runs() {
        assert_eq!(Grid::new(FORK).symbol(5, 0), Some('\u{f5db}'));
        assert_eq!(
            Grid::new("○    a\n├─╮  text\n").symbol(1, 0),
            Some('\u{f5da}')
        );
    }

    #[test]
    fn an_edge_ends_where_it_joins_another() {
        let grid = Grid::new(FORK);
        assert_eq!(grid.edge_down(4), [(5, 2), (5, 1)]);
        assert_eq!(grid.edge_down(2), [(3, 2)]);
    }

    #[test]
    fn lanes_continue_past_an_inserted_row() {
        let grid = Grid::new(FORK);
        assert_eq!(grid.lanes_after(3), "│ │");
        assert_eq!(grid.lanes_after(5), "│");
    }
}
