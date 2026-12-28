//! Tints for jk-owned surfaces, made from the terminal's own colors.
//!
//! jj's output keeps the user's ANSI colors, so a fixed palette would clash with most of them. Each
//! surface is instead a step from the terminal's background toward one of its hues: blue for focus
//! and headings, red for danger. Stepping toward the text color would only make grey. The steps are
//! perceptual, so they look alike in any theme, and a theme without hues gets none. When the
//! terminal doesn't report its colors there is no palette, and views keep their marker-only look.

use std::sync::OnceLock;

use ratatui::Frame;
use ratatui::buffer::Cell;
use ratatui::layout::{Margin, Rect};
use ratatui::prelude::{Color, Line, Modifier, Span, Style};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::ansi_text::fold_case;
use crate::split;
use crate::styles::dialog;
use crate::tint::{self, Rgb};

/// Perceived distances from the background.
mod step {
    pub const WELL: f32 = 0.035;
    pub const BAR: f32 = 0.055;
    pub const DIALOG: f32 = 0.06;
    pub const HEADING: f32 = 0.10;
    pub const LINE: f32 = 0.055;
    pub const GUTTER: f32 = 0.09;
    pub const WORD: f32 = 0.17;
    pub const SELECTION: f32 = 0.145;
    pub const TITLE: f32 = 0.16;
    pub const CONTROL: f32 = 0.19;
}

/// The least contrast for text that has to be read, and for text that may stay faint.
const READABLE: f32 = 4.5;
const FAINT: f32 = 3.0;
/// Enough for bold accents, which need to keep their hue.
const BOLD: f32 = 3.5;

/// The hues jk uses, as their ANSI numbers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Hue {
    /// Danger.
    Red = 1,
    /// Added lines.
    Green = 2,
    /// Literals in code.
    Yellow = 3,
    /// Focus, headings and keys.
    Blue = 4,
    /// The change being moved: jj's color for change IDs.
    Magenta = 5,
    /// Types in code.
    Cyan = 6,
}

#[derive(Clone, Copy, Debug)]
struct Palette {
    background: Rgb,
    foreground: Rgb,
    ansi: [Rgb; 16],
}

impl Palette {
    /// The normal or bright form of a hue, whichever is easier to read.
    ///
    /// Some themes, such as Solarized, use the bright numbers for greys, so the bright form must
    /// keep most of the color.
    fn hue(&self, hue: Hue) -> Rgb {
        let (normal, bright) = (self.ansi[hue as usize], self.ansi[hue as usize + 8]);
        let colored = tint::chroma(bright) >= tint::chroma(normal) * 0.6;
        let clearer =
            tint::contrast(bright, self.background) > tint::contrast(normal, self.background);
        if colored && clearer { bright } else { normal }
    }

    fn surface(&self, hue: Hue, step: f32) -> Rgb {
        // Screens show little difference between near-blacks, so those start with a longer step.
        let lift = (0.19 - tint::lightness(self.background)).max(0.0) * 0.7;
        // The normal form is the deeper one, so the tint is richer.
        tint::toward(self.background, self.ansi[hue as usize], step + lift)
    }

    /// Puts a tint behind a cell, and keeps its text readable without changing the text's hue.
    fn tint_cell(&self, cell: &mut Cell, behind: Rgb) {
        cell.bg = color(behind);
        let (text, least) = match (cell.fg, ansi_index(cell.fg)) {
            (Color::Reset, _) => (self.foreground, READABLE),
            (_, Some(8)) => (self.ansi[8], FAINT),
            (_, Some(index)) => (self.ansi[index], READABLE),
            _ => return,
        };
        cell.fg = color(tint::readable(text, behind, least));
    }

    /// The reading pane: deeper than a dark background, so its text gains contrast.
    fn well(&self) -> Rgb {
        if (0.12..0.5).contains(&tint::lightness(self.background)) {
            tint::toward(self.background, (0, 0, 0), step::WELL)
        } else {
            tint::toward(
                self.background,
                self.ansi[Hue::Blue as usize],
                step::WELL * 0.6,
            )
        }
    }
}

static PALETTE: OnceLock<Palette> = OnceLock::new();

/// Hues for a terminal that reports its background and text but not its palette.
const COMMON: [Rgb; 16] = [
    (34, 39, 52),
    (194, 82, 85),
    (82, 170, 96),
    (173, 145, 60),
    (72, 127, 212),
    (175, 91, 209),
    (38, 157, 154),
    (180, 188, 202),
    (90, 99, 119),
    (228, 131, 131),
    (117, 207, 132),
    (199, 180, 97),
    (118, 168, 242),
    (213, 139, 240),
    (82, 196, 192),
    (223, 229, 238),
];

/// Records the terminal's colors, once, before the first frame.
pub fn initialize(background: Rgb, foreground: Rgb, ansi: Option<[Rgb; 16]>) {
    let _ = PALETTE.set(Palette {
        background,
        foreground,
        ansi: ansi.unwrap_or(COMMON),
    });
}

static SCOPE: OnceLock<String> = OnceLock::new();

/// Names the repository in the title row of every view.
pub fn set_scope(name: String) {
    let _ = SCOPE.set(name);
}

/// The repository's name, if it was set.
#[must_use]
pub fn scope() -> Option<&'static str> {
    SCOPE.get().map(String::as_str)
}

/// The column where text starts, in lists, answers, panels and hints alike. The columns before it
/// are for the selection's edge and for marks.
pub const TEXT: u16 = 3;

/// What goes before a row's text so that it starts at [`TEXT`].
#[must_use]
pub fn indent() -> &'static str {
    if has_tints() { "   " } else { " " }
}

/// Fills the row of a panel's candidate, which its text marks with `>` or `›`.
///
/// The columns that the text kept for the marker go, so rows line up with their headings. The
/// filled row runs from edge to edge, like the list's.
pub fn fill_candidate(frame: &mut Frame<'_>, panel: Rect) {
    let Some(tint) = tinted(Hue::Blue, step::CONTROL) else {
        return;
    };
    let buffer = frame.buffer_mut();
    let x = panel.x.saturating_add(2);
    if x + 2 >= panel.right() {
        return;
    }
    let (left, right) = (panel.x.saturating_sub(1), buffer.area.right());
    for y in panel.top()..panel.bottom() {
        let marked = matches!(buffer[(x, y)].symbol(), ">" | "›");
        if !(marked || buffer[(x, y)].symbol() == " ") || buffer[(x + 1, y)].symbol() != " " {
            continue;
        }
        for to in x..panel.right() - 2 {
            buffer[(to, y)] = buffer[(to + 2, y)].clone();
        }
        if marked {
            buffer.set_style(Rect::new(left, y, right - left, 1), Style::new().bg(tint));
            buffer[(left, y)].set_symbol("▌").set_style(accent());
        }
    }
}

const fn color((r, g, b): Rgb) -> Color {
    Color::Rgb(r, g, b)
}

fn tinted(hue: Hue, step: f32) -> Option<Color> {
    PALETTE
        .get()
        .map(|palette| color(palette.surface(hue, step)))
}

fn background(hue: Hue, step: f32) -> Style {
    tinted(hue, step).map_or_else(Style::new, |color| Style::new().bg(color))
}

/// The one accent for focus, keys and titles: the user's own blue, made readable if it isn't.
#[must_use]
pub fn accent() -> Style {
    let color = PALETTE.get().map_or(Color::Cyan, |palette| {
        let behind = palette.surface(Hue::Blue, step::HEADING);
        color(tint::readable(palette.hue(Hue::Blue), behind, BOLD))
    });
    Style::new().fg(color).add_modifier(Modifier::BOLD)
}

/// The title and hint rows.
#[must_use]
pub fn bar() -> Style {
    on_surface(step::BAR).unwrap_or_default()
}

/// The pane that follows the selection.
#[must_use]
pub fn preview() -> Style {
    PALETTE
        .get()
        .map_or_else(Style::new, |palette| Style::new().bg(color(palette.well())))
}

/// A heading inside content.
#[must_use]
pub fn band() -> Style {
    on_surface(step::HEADING).unwrap_or_default()
}

/// Text that supports what is beside it: key labels and scope.
#[must_use]
pub fn supporting() -> Style {
    PALETTE.get().map_or_else(Style::new, |palette| {
        let text = tint::mix(palette.foreground, palette.background, 0.2);
        let behind = palette.surface(Hue::Blue, step::HEADING);
        Style::new().fg(color(tint::readable(text, behind, READABLE)))
    })
}

/// A scrollbar's thumb: easy to find, but fainter than any text.
#[must_use]
pub fn thumb() -> Style {
    PALETTE.get().map_or_else(
        || Style::new().fg(Color::DarkGray),
        |palette| {
            let faint = tint::mix(palette.foreground, palette.background, 0.6);
            Style::new().fg(color(faint))
        },
    )
}

/// The dialog surface, when the terminal's colors are known.
#[must_use]
pub fn dialog_surface() -> Option<Style> {
    on_surface(step::DIALOG)
}

/// A button or key region on a dialog.
#[must_use]
pub fn control() -> Option<Style> {
    on_surface(step::CONTROL)
}

fn on_surface(step: f32) -> Option<Style> {
    let palette = PALETTE.get()?;
    let behind = palette.surface(Hue::Blue, step);
    let text = tint::readable(palette.foreground, behind, READABLE);
    Some(Style::new().fg(color(text)).bg(color(behind)))
}

/// The focused button: the accent, with whichever text reads best on it.
#[must_use]
pub fn focused_control() -> Option<Style> {
    badge(Hue::Blue)
}

/// A filled label in one of the user's hues.
#[must_use]
pub fn badge(hue: Hue) -> Option<Style> {
    let palette = PALETTE.get()?;
    let fill = palette.hue(hue);
    let text = tint::readable(palette.background, fill, READABLE);
    Some(Style::new().fg(color(text)).bg(color(fill)))
}

/// Marks an open panel's heading as dangerous.
pub fn danger_heading(frame: &mut Frame<'_>, panel: Rect) {
    let Some(palette) = PALETTE.get() else {
        return;
    };
    let heading = color(palette.surface(Hue::Blue, step::TITLE));
    let behind = palette.surface(Hue::Red, step::TITLE);
    let text = color(tint::readable(palette.hue(Hue::Red), behind, READABLE));
    let screen = frame.area();
    let buffer = frame.buffer_mut();
    for x in screen.left()..screen.right() {
        let cell = &mut buffer[(x, panel.y)];
        if cell.bg == heading {
            cell.set_bg(color(behind)).set_fg(text);
        }
    }
}

/// Whether the terminal told us its colors, so there are tints to tell surfaces apart.
#[must_use]
pub fn has_tints() -> bool {
    PALETTE.get().is_some()
}

/// Opens a question or menu where the answer goes, and returns where its content goes.
///
/// `panel` is the size it needs, centered. When it needs more rows than the answer has, it grows up
/// over the end of the list. Without a palette it stays a centered panel, as there is no tint to
/// tell a docked one from the list.
pub fn open_panel(frame: &mut Frame<'_>, panel: Rect) -> Rect {
    let (region, content) = if PALETTE.get().is_some() {
        let screen = frame.area();
        let docked = dock(screen, panel);
        if docked.0.width == screen.width {
            split::panel_opened(docked.0.y);
        }
        // The keys below belong to the list. The panel shows its own.
        let row = Rect {
            y: screen.bottom().saturating_sub(1),
            height: screen.height.min(1),
            ..screen
        };
        frame.render_widget(Clear, row);
        frame.render_widget(Block::default().style(bar()), row);
        docked
    } else {
        (panel, panel)
    };
    frame.render_widget(Clear, region);
    frame.render_widget(Block::default().style(dialog()), region);
    let title = Rect {
        height: region.height.min(1),
        ..region
    };
    frame
        .buffer_mut()
        .set_style(title, background(Hue::Blue, step::TITLE));
    content
}

/// Opens a prompt of `height` rows just above the hint row, and returns where its text goes.
///
/// The list and its answer stay in view, because a prompt only needs the rows it is typed in.
pub fn open_prompt(frame: &mut Frame<'_>, height: u16) -> Rect {
    let screen = frame.area();
    let bottom = screen.bottom().saturating_sub(1);
    let y = bottom.saturating_sub(height).max(screen.y);
    let region = Rect::new(screen.x, y, screen.width, bottom - y);
    split::panel_opened(y);
    frame.render_widget(Clear, region);
    frame.render_widget(Block::default().style(dialog()), region);
    frame
        .buffer_mut()
        .set_style(region, background(Hue::Blue, step::TITLE));
    region.inner(Margin::new(3, 0))
}

fn dock(screen: Rect, panel: Rect) -> (Rect, Rect) {
    let bottom = screen.bottom().saturating_sub(1);
    let answer = split::answer_area().filter(|answer| answer.width >= panel.width);
    let (x, width, top) = answer.map_or((screen.x, screen.width, bottom), |answer| {
        (answer.x, answer.width, answer.y)
    });
    let y = top.min(bottom.saturating_sub(panel.height)).max(screen.y);
    let region = Rect::new(x, y, width, bottom - y);
    let content = Rect {
        x: x + 1.min(width.saturating_sub(panel.width)),
        y,
        ..panel
    };
    (region, content)
}

/// Shows a question's keys in the hint row, where every screen has them.
///
/// Returns false, having drawn nothing, when panels aren't docked and must show their own.
pub fn show_hints(frame: &mut Frame<'_>, hints: Line<'_>) -> bool {
    if PALETTE.get().is_none() {
        return false;
    }
    let screen = frame.area();
    let row = Rect {
        y: screen.bottom().saturating_sub(1),
        height: 1,
        ..screen
    };
    frame.render_widget(Clear, row);
    let mut line = hints;
    line.spans.insert(0, Span::raw(indent()));
    frame.render_widget(Paragraph::new(line).style(supporting().patch(bar())), row);
    true
}

/// Tints rows `first..end` of an area, keeping the hue of every color jj set.
///
/// A color that would sink into the tint is made lighter, or darker on a light background. Bright
/// black, which jj uses for the rest of an ID, stays fainter than the others. Returns whether there
/// was a palette to tint with.
pub fn select_rows(
    frame: &mut Frame<'_>,
    area: Rect,
    rows: std::ops::Range<u16>,
    focused: bool,
) -> bool {
    let distance = if focused { step::SELECTION } else { step::BAR };
    let Some(palette) = PALETTE.get() else {
        return false;
    };
    let behind = palette.surface(Hue::Blue, distance);
    let buffer = frame.buffer_mut();
    for y in rows.start.max(area.top())..rows.end.min(area.bottom()) {
        for x in area.left()..area.right() {
            let cell = &mut buffer[(x, y)];
            if cell.bg == Color::Reset {
                palette.tint_cell(cell, behind);
            }
        }
    }
    true
}

/// The number of one of the terminal's 16 colors.
const fn ansi_index(color: Color) -> Option<usize> {
    Some(match color {
        Color::Black => 0,
        Color::Red => 1,
        Color::Green => 2,
        Color::Yellow => 3,
        Color::Blue => 4,
        Color::Magenta => 5,
        Color::Cyan => 6,
        Color::Gray => 7,
        Color::DarkGray => 8,
        Color::LightRed => 9,
        Color::LightGreen => 10,
        Color::LightYellow => 11,
        Color::LightBlue => 12,
        Color::LightMagenta => 13,
        Color::LightCyan => 14,
        Color::White => 15,
        Color::Indexed(index) if index < 16 => index as usize,
        _ => return None,
    })
}

/// Puts a band behind each visible file heading of a diff.
pub fn band_file_headings(frame: &mut Frame<'_>, area: Rect) {
    let Some(palette) = PALETTE.get() else {
        return;
    };
    let behind = palette.surface(Hue::Blue, step::HEADING);
    let buffer = frame.buffer_mut();
    for y in area.top()..area.bottom() {
        let line = (area.left()..area.right())
            .map(|x| buffer[(x, y)].symbol())
            .collect::<String>();
        if crate::diff_state::is_file_heading(line.trim_end()) {
            for x in area.left()..area.right() {
                palette.tint_cell(&mut buffer[(x, y)], behind);
            }
        }
    }
}

/// Puts short labels after a row's text: the parts it plays in the question being asked.
pub fn tag_row(frame: &mut Frame<'_>, row: Rect, tags: &[(&str, Hue)]) {
    let buffer = frame.buffer_mut();
    let end = (row.left()..row.right())
        .rev()
        .find(|x| buffer[(*x, row.y)].symbol() != " ")
        .map_or_else(|| row.left(), |x| x + 1);
    // On a narrow row the labels cover the end of the text rather than each other.
    let width = tags.iter().map(|(label, _)| label.len() + 3).sum::<usize>();
    let width = u16::try_from(width.saturating_sub(1)).unwrap_or(u16::MAX);
    let mut start = end
        .saturating_add(2)
        .min(row.right().saturating_sub(width))
        .max(row.left());
    // Take out the row's own style first, or a struck-out row would strike the labels too.
    for x in start..row.right().min(start.saturating_add(width)) {
        buffer[(x, row.y)].reset();
    }
    for (label, hue) in tags {
        if start >= row.right() {
            break;
        }
        let style = badge(*hue).map(|style| match hue {
            Hue::Blue => style.add_modifier(Modifier::BOLD),
            _ => style,
        });
        let style = style.unwrap_or_else(|| Style::new().add_modifier(Modifier::REVERSED));
        let room = usize::from(row.right() - start);
        let (next, _) = buffer.set_stringn(start, row.y, format!(" {label} "), room, style);
        start = next.saturating_add(1);
    }
}

/// Text in one of the user's hues, readable in the reading pane.
#[must_use]
pub fn colored(hue: Hue) -> Style {
    let text = PALETTE.get().map_or(Color::Indexed(hue as u8), |palette| {
        color(tint::readable(palette.hue(hue), palette.well(), READABLE))
    });
    Style::new().fg(text)
}

/// Keeps text in jj's own colors readable on the tint behind it.
pub fn keep_readable(frame: &mut Frame<'_>, area: Rect) {
    let Some(palette) = PALETTE.get() else {
        return;
    };
    let buffer = frame.buffer_mut();
    for position in area.intersection(buffer.area).positions() {
        let cell = &mut buffer[position];
        if let Color::Rgb(r, g, b) = cell.bg {
            palette.tint_cell(cell, (r, g, b));
        }
    }
}

/// The bundled theme that code is colored with before [`recolor_code`].
pub(crate) const CODE_THEME: &str = "base16-ocean.dark";

/// What each color of [`CODE_THEME`] becomes. Red and green stay out of code, because in a diff
/// they mean removed and added.
const CODE: [(Rgb, Option<Hue>); 9] = [
    // Keywords.
    ((180, 142, 173), Some(Hue::Magenta)),
    // Functions, then built-in ones and escapes.
    ((143, 161, 179), Some(Hue::Blue)),
    ((150, 181, 180), Some(Hue::Cyan)),
    // Types.
    ((235, 203, 139), Some(Hue::Cyan)),
    // Strings, then numbers and constants.
    ((163, 190, 140), Some(Hue::Yellow)),
    ((208, 135, 112), Some(Hue::Yellow)),
    // Variables and everything without a role.
    ((191, 97, 106), None),
    ((192, 197, 206), None),
    ((239, 241, 245), None),
];
const CODE_COMMENT: Rgb = (101, 115, 126);

/// Gives code the terminal's own colors, each readable on the tint of its line.
pub(crate) fn recolor_code(frame: &mut Frame<'_>, area: Rect, theme: &ratatui_diff::DiffTheme) {
    let Some(palette) = PALETTE.get() else {
        return;
    };
    // Gutters and bars keep their colors, even in a terminal whose palette is the bundled theme's.
    let lines = [
        theme.context.bg,
        theme.insert.bg,
        theme.delete.bg,
        theme.insert_word.bg,
        theme.delete_word.bg,
    ];
    let mut known: Vec<((Rgb, Rgb), Color)> = Vec::new();
    let buffer = frame.buffer_mut();
    for position in area.intersection(buffer.area).positions() {
        let cell = &mut buffer[position];
        let (Color::Rgb(r, g, b), Color::Rgb(red, green, blue)) = (cell.fg, cell.bg) else {
            continue;
        };
        if !lines.contains(&Some(cell.bg)) {
            continue;
        }
        let key = ((r, g, b), (red, green, blue));
        if let Some((_, text)) = known.iter().find(|(seen, _)| *seen == key) {
            cell.fg = *text;
            continue;
        }
        let (text, least) = if key.0 == CODE_COMMENT {
            let faint = tint::mix(palette.foreground, palette.background, 0.45);
            (faint, FAINT)
        } else if let Some((_, hue)) = CODE.iter().find(|(from, _)| *from == key.0) {
            let text = hue.map_or(palette.foreground, |hue| palette.hue(hue));
            (text, READABLE)
        } else {
            continue;
        };
        let text = color(tint::readable(text, key.1, least));
        known.push((key, text));
        cell.fg = text;
    }
}

/// Marks a query where it is on screen in the same case.
///
/// This stays for jk 0.4.0, which accepts later 0.4 releases of this crate. It can go in 0.5.0.
#[deprecated(since = "0.4.1", note = "use `mark_matches_in_any_case`")]
pub fn mark_matches(frame: &mut Frame<'_>, area: Rect, query: &str, current: Option<usize>) {
    mark(frame, area, query, current, str::to_owned);
}

/// Marks a query wherever it is on screen, in capitals or not, the same way the diff does.
/// `current` is the row, from the top of `area`, that holds the current match.
pub fn mark_matches_in_any_case(
    frame: &mut Frame<'_>,
    area: Rect,
    query: &str,
    current: Option<usize>,
) {
    mark(frame, area, query, current, fold_case);
}

fn mark(
    frame: &mut Frame<'_>,
    area: Rect,
    query: &str,
    current: Option<usize>,
    fold: fn(&str) -> String,
) {
    if query.is_empty() {
        return;
    }
    let query = fold(query);
    let buffer = frame.buffer_mut();
    for (row, y) in (area.top()..area.bottom()).enumerate() {
        // Each cell's place in the text of its row.
        let mut text = String::new();
        let mut starts = Vec::new();
        for x in area.left()..area.right() {
            starts.push(text.len());
            text.push_str(buffer[(x, y)].symbol());
        }
        let text = fold(&text);
        for (start, found) in text.match_indices(&query) {
            let modifier = if current == Some(row) {
                Modifier::REVERSED
            } else {
                Modifier::UNDERLINED
            };
            for (x, place) in (area.left()..area.right()).zip(&starts) {
                if (start..start + found.len()).contains(place) {
                    buffer[(x, y)].set_style(Style::new().add_modifier(modifier));
                }
            }
        }
    }
}

/// Diff roles in the terminal's own green and red, for the answer pane.
#[must_use]
pub fn diff_theme() -> ratatui_diff::DiffTheme {
    let Some(palette) = PALETTE.get() else {
        return ratatui_diff::DiffTheme::dark();
    };
    let base = Palette {
        background: palette.well(),
        ..*palette
    };
    let changed = |hue: Hue, step: f32| {
        let behind = base.surface(hue, step);
        let text = tint::readable(base.hue(hue), behind, READABLE);
        Style::new().fg(color(text)).bg(color(behind))
    };
    let word = |hue: Hue| {
        let behind = base.surface(hue, step::WORD);
        let text = tint::readable(base.hue(hue), behind, READABLE);
        Style::new().fg(color(text)).bg(color(behind))
    };
    let quiet = |behind: Rgb| {
        let text = tint::mix(palette.foreground, palette.background, 0.45);
        Style::new().fg(color(tint::readable(text, behind, FAINT)))
    };
    let context = Style::new()
        .fg(color(tint::readable(
            palette.foreground,
            base.background,
            READABLE,
        )))
        .bg(color(base.background));
    let gap = base.surface(Hue::Blue, step::BAR);
    ratatui_diff::DiffTheme {
        context,
        insert: changed(Hue::Green, step::LINE),
        delete: changed(Hue::Red, step::LINE),
        insert_word: word(Hue::Green),
        delete_word: word(Hue::Red),
        search_match: Style::new().add_modifier(Modifier::UNDERLINED),
        search_active: Style::new().add_modifier(Modifier::REVERSED),
        header: quiet(base.background).bg(color(base.background)),
        title: band().add_modifier(Modifier::BOLD),
        gap: quiet(gap).bg(color(gap)),
        separator: Style::new().fg(color(base.surface(Hue::Blue, step::CONTROL))),
        gutter: quiet(base.background),
        insert_gutter: changed(Hue::Green, step::GUTTER),
        delete_gutter: changed(Hue::Red, step::GUTTER),
        empty: Style::new().bg(color(base.surface(Hue::Blue, step::BAR * 0.6))),
    }
}

/// The change a command would move, and the edges it would add.
#[must_use]
pub fn moving() -> Style {
    let color = PALETTE.get().map_or(Color::Magenta, |palette| {
        color(tint::readable(
            palette.hue(Hue::Magenta),
            palette.background,
            READABLE,
        ))
    });
    Style::new().fg(color)
}

/// Puts a label at the right end of a row, for something out of view in that direction.
pub fn edge_note(frame: &mut Frame<'_>, row: Rect, label: &str, hue: Hue) {
    let Some(style) = badge(hue) else {
        return;
    };
    let label = Line::from(format!(" {label} ")).style(style);
    let width = u16::try_from(label.width())
        .unwrap_or(u16::MAX)
        .min(row.width);
    let area = Rect {
        x: row.right() - width,
        width,
        ..row
    };
    frame.render_widget(Clear, area);
    frame.render_widget(label, area);
}
