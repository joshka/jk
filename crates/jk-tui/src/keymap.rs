//! What the keys do on each screen, as help, menus, and the bottom row show it.
//!
//! The binary turns key events into actions, and its tests check that every key it accepts is
//! listed here and the reverse. The keys follow a few rules:
//!
//! - Keys on a screen move, read, or mark. The rest is in three menus: `g` goes to a place, `a`
//!   acts on the repository, and `v` shows the same thing in another way.
//! - A capital is only used where it is the usual key (`G`, `N`), pairs with its lowercase (`J` and
//!   `K`), or is jj's own flag.
//! - `Enter` goes ahead, `Esc` steps back, and `y` only ever copies.

use std::cell::Cell;

/// A kind of screen, which decides what its keys do.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BindingContext {
    /// The revision log.
    Log,
    /// A change read full screen.
    Change,
    /// What jj says about a list's selected row, read full screen.
    Answer,
    /// Like [`Self::Answer`], for a row that also has a diff.
    AnswerWithDiff,
    /// jj's own diff.
    Diff,
    /// Read-only output, such as status.
    Inspection,
    /// The output of a command that was typed.
    CommandOutput,
    /// The bookmark list.
    Bookmarks,
    /// The workspace list.
    Workspaces,
    /// The commands that were run.
    CommandHistory,
    /// The operation log.
    OperationLog,
}

impl BindingContext {
    /// Every kind of screen.
    pub const ALL: [Self; 11] = [
        Self::Log,
        Self::Change,
        Self::Answer,
        Self::AnswerWithDiff,
        Self::Diff,
        Self::Inspection,
        Self::CommandOutput,
        Self::Bookmarks,
        Self::Workspaces,
        Self::CommandHistory,
        Self::OperationLog,
    ];
}

/// A menu that one key opens and one more key chooses from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Menu {
    /// Places in the repository.
    Go,
    /// Commands that change the repository.
    Act,
    /// Other ways to look at the same thing.
    View,
}

impl Menu {
    /// Every menu, in the order help lists them.
    pub const ALL: [Self; 3] = [Self::Act, Self::Go, Self::View];

    /// The key that opens it.
    #[must_use]
    pub const fn key(self) -> char {
        match self {
            Self::Go => 'g',
            Self::Act => 'a',
            Self::View => 'v',
        }
    }

    /// Its heading.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Go => "Go to",
            Self::Act => "Act",
            Self::View => "View",
        }
    }
}

/// What a menu row does.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MenuAction {
    /// Move to the first row.
    FirstRow,
    /// Go to `jj log`.
    Log,
    /// Go to the log that bare `jj` shows.
    Home,
    /// Go to status.
    Status,
    /// Go to the bookmark list.
    Bookmarks,
    /// Go to the workspace list.
    Workspaces,
    /// Go to the operation log.
    OperationLog,
    /// Go to the commands that were run.
    CommandHistory,

    /// Describe the selected change.
    Describe,
    /// Create a change on the selected or marked changes.
    NewChange,
    /// Edit the selected change.
    EditChange,
    /// Squash the selected or marked changes into another.
    Squash,
    /// Rebase the selected or marked changes.
    Rebase,
    /// Abandon the selected change.
    Abandon,
    /// Restore files from the selected change.
    Restore,
    /// Undo the latest operation.
    Undo,
    /// Redo the operation that was undone.
    Redo,

    /// Create a bookmark.
    CreateBookmark,
    /// Move the selected bookmark.
    MoveBookmark,
    /// Delete the selected bookmark.
    DeleteBookmark,
    /// Fetch from a remote.
    Fetch,
    /// Show what a push would do.
    PushDryRun,

    /// Add a workspace.
    AddWorkspace,
    /// Rename the selected workspace.
    RenameWorkspace,
    /// Forget the selected workspace.
    ForgetWorkspace,
    /// Update the selected stale workspace.
    UpdateStaleWorkspace,

    /// Show the selected change as jj's own diff.
    JjDiff,
    /// Show the selected change's evolution log.
    Evolog,
    /// Put the old and new text of a change next to each other.
    SideBySide,
    /// Choose the log's template.
    LogTemplate,
    /// Show the selected workspace's log.
    WorkspaceLog,
    /// Show the selected workspace's status.
    WorkspaceStatus,
    /// Show the operation that the selected command made.
    CommandOperation,
    /// Show or hide the commands jk ran for itself.
    BackgroundCommands,
}

/// One row of a menu.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MenuRow {
    /// The key that chooses it while the menu is open.
    pub key: char,
    /// What it is.
    pub label: &'static str,
    /// What happens before it changes anything, or empty.
    pub note: &'static str,
    /// What it does.
    pub action: MenuAction,
}

const fn row(key: char, label: &'static str, note: &'static str, action: MenuAction) -> MenuRow {
    MenuRow {
        key,
        label,
        note,
        action,
    }
}

const GO: &[MenuRow] = &[
    row('g', "first row", "", MenuAction::FirstRow),
    row('l', "log", "", MenuAction::Log),
    row('h', "home", "as plain jj", MenuAction::Home),
    row('s', "status", "", MenuAction::Status),
    row('b', "bookmarks", "", MenuAction::Bookmarks),
    row('w', "workspaces", "", MenuAction::Workspaces),
    row('o', "operation log", "", MenuAction::OperationLog),
    row('c', "command history", "", MenuAction::CommandHistory),
];

const ACT_ON_CHANGE: &[MenuRow] = &[
    row('d', "describe", "enter saves", MenuAction::Describe),
    row('n', "new", "runs now", MenuAction::NewChange),
    row('e', "edit", "runs now", MenuAction::EditChange),
    row('s', "squash", "preview", MenuAction::Squash),
    row('r', "rebase", "preview", MenuAction::Rebase),
    row('a', "abandon", "checks first", MenuAction::Abandon),
    row('t', "restore", "preview", MenuAction::Restore),
    row('u', "undo", "preview", MenuAction::Undo),
    row('o', "redo", "preview", MenuAction::Redo),
];

const ACT_ON_BOOKMARK: &[MenuRow] = &[
    row('c', "create", "preview", MenuAction::CreateBookmark),
    row('m', "move", "preview", MenuAction::MoveBookmark),
    row('d', "delete", "preview", MenuAction::DeleteBookmark),
    row('f', "fetch", "preview", MenuAction::Fetch),
    row('p', "push dry run", "preview", MenuAction::PushDryRun),
    row('u', "undo", "preview", MenuAction::Undo),
    row('o', "redo", "preview", MenuAction::Redo),
];

const ACT_ON_WORKSPACE: &[MenuRow] = &[
    row('a', "add", "preview", MenuAction::AddWorkspace),
    row('r', "rename", "preview", MenuAction::RenameWorkspace),
    row('f', "forget", "files stay", MenuAction::ForgetWorkspace),
    row(
        's',
        "update stale",
        "preview",
        MenuAction::UpdateStaleWorkspace,
    ),
    row('u', "undo", "preview", MenuAction::Undo),
    row('o', "redo", "preview", MenuAction::Redo),
];

const VIEW_LOG: &[MenuRow] = &[
    row('d', "jj's own diff", "", MenuAction::JjDiff),
    row('e', "evolog", "", MenuAction::Evolog),
    row('t', "log template", "", MenuAction::LogTemplate),
];

const VIEW_CHANGE: &[MenuRow] = &[
    row('d', "jj's own diff", "", MenuAction::JjDiff),
    row('e', "evolog", "", MenuAction::Evolog),
    row('s', "side by side", "", MenuAction::SideBySide),
];

const VIEW_WORKSPACE: &[MenuRow] = &[
    row('l', "its log", "", MenuAction::WorkspaceLog),
    row('s', "its status", "", MenuAction::WorkspaceStatus),
];

const VIEW_COMMAND: &[MenuRow] = &[
    row('o', "its operation", "", MenuAction::CommandOperation),
    row('a', "jk's own reads", "", MenuAction::BackgroundCommands),
];

/// The rows of a menu on a screen. A menu without rows doesn't open.
#[must_use]
pub const fn menu_rows(menu: Menu, context: BindingContext) -> &'static [MenuRow] {
    match (menu, context) {
        (Menu::Go, _) => GO,
        (Menu::Act, BindingContext::Log | BindingContext::Change) => ACT_ON_CHANGE,
        (Menu::Act, BindingContext::Bookmarks) => ACT_ON_BOOKMARK,
        (Menu::Act, BindingContext::Workspaces) => ACT_ON_WORKSPACE,
        (Menu::View, BindingContext::Log) => VIEW_LOG,
        (Menu::View, BindingContext::Change) => VIEW_CHANGE,
        (Menu::View, BindingContext::Workspaces) => VIEW_WORKSPACE,
        (Menu::View, BindingContext::CommandHistory) => VIEW_COMMAND,
        _ => &[],
    }
}

/// Keys and what they do. `/` separates the keys of a pair, and a space separates other keys.
type Binding = (&'static str, &'static str);

const LIST_MOVES: &[Binding] = &[
    ("j/k ↓/↑", "move"),
    ("Ctrl-d/u", "half a page"),
    ("Ctrl-f/b", "page"),
    ("PgDn/PgUp", "page"),
    ("g g Home", "first row"),
    ("G End", "last row"),
];

const TEXT_MOVES: &[Binding] = &[
    ("j/k ↓/↑", "scroll"),
    ("Ctrl-d/u", "half a page"),
    ("Ctrl-f/b", "page"),
    ("PgDn/PgUp", "page"),
    ("g g Home", "top"),
    ("G End", "bottom"),
];

const PAGE: Binding = ("Space", "page");
const PANE: &[Binding] = &[("J/K", "scroll the pane"), ("p", "hide the pane")];
const FIND: &[Binding] = &[("/", "find"), ("n/N", "next, prior match")];

const EVERYWHERE: &[Binding] = &[
    ("r", "refresh"),
    (":", "run a jj command"),
    ("!", "run another program"),
    ("?", "help"),
    ("Esc Backspace", "back one step"),
    ("q", "close, or quit"),
    ("Ctrl-c", "quit"),
];

/// The keys that are particular to a screen, then the ones that move.
const fn bindings(
    context: BindingContext,
) -> (&'static [&'static [Binding]], &'static [&'static [Binding]]) {
    match context {
        BindingContext::Log => (
            &[
                &[
                    ("Enter", "read the change"),
                    ("d", "read its files"),
                    ("Space", "mark"),
                    ("l/h →/←", "unfold, fold"),
                ],
                FIND,
                PANE,
            ],
            &[LIST_MOVES, &[("Ctrl-j/k", "scroll a line")]],
        ),
        BindingContext::Change => (
            &[
                &[
                    ("J/K", "next, prior change"),
                    ("[/]", "prior, next file"),
                    ("{/}", "prior, next hunk"),
                    ("f", "list of files"),
                    ("d", "first file"),
                    ("s", "side by side"),
                    ("Enter", "back to the list"),
                ],
                FIND,
            ],
            &[TEXT_MOVES, &[("Space/b", "page")]],
        ),
        BindingContext::Answer => (
            &[
                &[("J/K", "next, prior row"), ("Enter", "back to the list")],
                FIND,
            ],
            &[TEXT_MOVES, &[("Space/b", "page")]],
        ),
        BindingContext::AnswerWithDiff => (
            &[
                &[
                    ("J/K", "next, prior row"),
                    ("d", "its diff"),
                    ("Enter", "back to the list"),
                ],
                FIND,
            ],
            &[TEXT_MOVES, &[("Space/b", "page")]],
        ),
        BindingContext::Diff => (
            &[
                &[
                    ("[/]", "prior, next file"),
                    ("{/}", "prior, next hunk"),
                    ("f", "list of files"),
                    ("v", "choose a format"),
                    ("h/l ←/→", "fold, unfold file"),
                    ("-/+", "fold, unfold hunk"),
                    ("z", "fold all, or unfold"),
                    ("</>", "scroll sideways"),
                ],
                FIND,
            ],
            &[TEXT_MOVES, &[PAGE, ("Ctrl-j/k", "scroll a line")]],
        ),
        BindingContext::Inspection => (
            &[FIND],
            &[TEXT_MOVES, &[PAGE, ("Ctrl-j/k", "scroll a line")]],
        ),
        BindingContext::CommandOutput => (
            &[&[("e", "edit and run again")], FIND],
            &[TEXT_MOVES, &[PAGE, ("Ctrl-j/k", "scroll a line")]],
        ),
        BindingContext::Bookmarks => (
            &[&[("Enter", "read its log")], PANE],
            &[LIST_MOVES, &[PAGE]],
        ),
        BindingContext::Workspaces => (
            &[&[("Enter", "read its log"), ("d", "its diff")], PANE],
            &[LIST_MOVES, &[PAGE]],
        ),
        BindingContext::CommandHistory => (
            &[
                &[("Enter", "read the output"), ("y", "copy the command")],
                PANE,
            ],
            &[LIST_MOVES, &[PAGE]],
        ),
        BindingContext::OperationLog => (
            &[&[("Enter", "read the operation"), ("d", "its diff")], PANE],
            &[LIST_MOVES, &[PAGE]],
        ),
    }
}

/// The hints of a screen, most useful first. Help comes before them and the way out after them.
const fn hints(context: BindingContext) -> &'static [&'static str] {
    match context {
        BindingContext::Log => &[
            "enter read",
            "d files",
            "space mark",
            "a act",
            "g go",
            "v view",
            "/ find",
            ": jj",
        ],
        BindingContext::Change => &[
            "j/k scroll",
            "J/K next change",
            "[/] file",
            "f files",
            "/ find",
            "g go",
            "v view",
            "a act",
        ],
        BindingContext::Answer => &["j/k scroll", "J/K next row", "/ find", "space page", "g go"],
        BindingContext::AnswerWithDiff => &[
            "j/k scroll",
            "J/K next row",
            "d diff",
            "/ find",
            "space page",
            "g go",
        ],
        BindingContext::Diff => &[
            "j/k scroll",
            "[/] file",
            "f files",
            "/ find",
            "v format",
            "space page",
            "g go",
            "r refresh",
        ],
        BindingContext::Inspection => &["j/k scroll", "/ find", "space page", "g go", "r refresh"],
        BindingContext::CommandOutput => &[
            "e edit",
            "j/k scroll",
            "/ find",
            "space page",
            "g go",
            ": jj",
        ],
        BindingContext::Bookmarks => &["enter read", "a act", "g go", "r refresh"],
        BindingContext::Workspaces => &[
            "enter read",
            "d diff",
            "a act",
            "v view",
            "g go",
            "r refresh",
        ],
        BindingContext::CommandHistory => &[
            "enter output",
            "y copy",
            "v view",
            "space page",
            "g go",
            "r refresh",
        ],
        BindingContext::OperationLog => {
            &["enter read", "d diff", "space page", "g go", "r refresh"]
        }
    }
}

thread_local! {
    static FIRST_SCREEN: Cell<bool> = const { Cell::new(true) };
}

/// Says whether the screen being drawn is the first, which `q` quits from and `Esc` stays on.
pub fn set_first_screen(first: bool) {
    FIRST_SCREEN.set(first);
}

/// The hints of a screen, leaving out the last ones where they don't fit.
#[must_use]
pub fn adaptive_hotbar(context: BindingContext, width: u16) -> String {
    let is_list_over = matches!(
        context,
        BindingContext::Change | BindingContext::Answer | BindingContext::AnswerWithDiff
    );
    let leave = if FIRST_SCREEN.get() && !is_list_over {
        "q quit"
    } else {
        "Esc back"
    };
    let width = usize::from(width);
    let hints = hints(context);
    for shown in (0..=hints.len()).rev() {
        let mut labels = vec!["? help"];
        labels.extend_from_slice(&hints[..shown]);
        if shown < hints.len() {
            labels.push("...");
        }
        labels.push(leave);
        let candidate = labels.join("  ");
        if visible_width(&candidate) <= width {
            return candidate;
        }
    }
    let key = leave.split(' ').next().unwrap_or_default();
    [format!("?  ...  {key}"), format!("? {key}"), "?".to_owned()]
        .into_iter()
        .find(|candidate| visible_width(candidate) <= width)
        .unwrap_or_default()
}

fn visible_width(text: &str) -> usize {
    text.chars().count()
}

/// A help section: its heading, then keys and what they do.
pub type HelpSection = (&'static str, Vec<(String, &'static str)>);

/// Everything the keys do on a screen.
#[must_use]
pub fn help_sections(context: BindingContext) -> Vec<HelpSection> {
    let flat = |parts: &[&[Binding]]| {
        parts
            .iter()
            .flat_map(|part| part.iter())
            .map(|(keys, help)| ((*keys).to_owned(), *help))
            .collect::<Vec<_>>()
    };
    let (here, moves) = bindings(context);
    let mut sections = vec![("This screen", flat(here)), ("Move", flat(moves))];
    for menu in Menu::ALL {
        let rows = menu_rows(menu, context)
            .iter()
            // Help lists it with the other keys that move.
            .filter(|row| row.action != MenuAction::FirstRow)
            .map(|row| (format!("{} {}", menu.key(), row.key), row.label))
            .collect::<Vec<_>>();
        if !rows.is_empty() {
            sections.push((menu.title(), rows));
        }
    }
    sections.push(("Everywhere", flat(&[EVERYWHERE])));
    sections
}

const COLUMN_GAP: usize = 3;

/// Help as rows of text, in two columns where they fit.
#[must_use]
pub fn help_lines(context: BindingContext, width: usize) -> Vec<String> {
    let sections = help_sections(context);
    let widest = |of: fn(&(String, &str)) -> usize| {
        let rows = sections.iter().flat_map(|(_, rows)| rows);
        rows.map(of).max().unwrap_or(0)
    };
    let key_width = widest(|(keys, _)| visible_width(keys));
    let column = key_width + widest(|(_, help)| visible_width(help)) + 4;
    let columns = if column * 2 + COLUMN_GAP <= width {
        2
    } else {
        1
    };
    let mut lines = Vec::new();
    for (title, rows) in &sections {
        if width >= 100 && !lines.is_empty() {
            lines.push(String::new());
        }
        lines.push(format!("{title}:"));
        for pair in rows.chunks(columns) {
            let cells = pair
                .iter()
                .map(|(keys, help)| format!("  {keys:<key_width$}  {help}"))
                .map(|cell| format!("{cell:<column$}"));
            let line = cells.collect::<Vec<_>>().join(&" ".repeat(COLUMN_GAP));
            lines.push(line.trim_end().to_owned());
        }
    }
    lines
}

/// The help rows to show from a scroll offset, which comes back in range.
#[must_use]
pub fn help_page(
    context: BindingContext,
    offset: usize,
    width: usize,
    height: usize,
) -> (Vec<String>, usize) {
    let mut lines = help_lines(context, width);
    let count = lines.len();
    if count <= height {
        return (lines, 0);
    }
    let shown = height.saturating_sub(1).max(1);
    let offset = offset.min(count - shown);
    let end = offset + shown;
    lines.truncate(end);
    lines.drain(..offset);
    let more = match (offset > 0, end < count) {
        (true, true) => "more above and below",
        (true, false) => "more above",
        _ => "more below",
    };
    lines.push(format!("{}-{end} of {count}, {more}", offset + 1));
    (lines, offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_lists_its_keys_on_the_bottom_row() {
        set_first_screen(true);
        assert_eq!(
            adaptive_hotbar(BindingContext::Log, 200),
            "? help  enter read  d files  space mark  a act  g go  v view  / find  : jj  q quit"
        );
        assert_eq!(
            adaptive_hotbar(BindingContext::Log, 60),
            "? help  enter read  d files  space mark  a act  ...  q quit"
        );
    }

    #[test]
    fn the_way_out_is_named_for_the_screen() {
        set_first_screen(false);
        assert!(adaptive_hotbar(BindingContext::Inspection, 80).ends_with("Esc back"));
        set_first_screen(true);
        assert!(adaptive_hotbar(BindingContext::Inspection, 80).ends_with("q quit"));
        // `Esc` leaves a full screen change even over the first list.
        assert!(adaptive_hotbar(BindingContext::Change, 120).ends_with("Esc back"));
    }

    #[test]
    fn hints_never_exceed_the_width_and_keep_help_longest() {
        for context in BindingContext::ALL {
            for width in 0..=140 {
                let hints = adaptive_hotbar(context, width);
                assert!(visible_width(&hints) <= usize::from(width), "{hints:?}");
                assert!(width == 0 || hints.starts_with('?'), "{hints:?}");
            }
        }
    }

    #[test]
    fn menus_only_use_lowercase_letters_and_never_twice() {
        for context in BindingContext::ALL {
            for menu in Menu::ALL {
                let mut keys = menu_rows(menu, context)
                    .iter()
                    .map(|row| row.key)
                    .collect::<Vec<_>>();
                // These move and close the menu itself.
                assert!(
                    keys.iter()
                        .all(|key| key.is_ascii_lowercase() && !"jkq".contains(*key)),
                    "{context:?} {menu:?} {keys:?}"
                );
                let count = keys.len();
                keys.sort_unstable();
                keys.dedup();
                assert_eq!(keys.len(), count, "{context:?} {menu:?}");
            }
        }
    }

    #[test]
    fn undo_and_redo_have_the_same_keys_wherever_they_are() {
        for context in BindingContext::ALL {
            let rows = menu_rows(Menu::Act, context);
            for (action, key) in [(MenuAction::Undo, 'u'), (MenuAction::Redo, 'o')] {
                let found = rows.iter().find(|row| row.action == action);
                assert!(rows.is_empty() || found.is_some_and(|row| row.key == key));
            }
        }
    }

    #[test]
    fn hints_name_keys_that_help_lists() {
        for context in BindingContext::ALL {
            let mut keys = help_sections(context)
                .into_iter()
                .flat_map(|(_, rows)| rows)
                .flat_map(|(keys, _)| keys.split(' ').map(str::to_owned).collect::<Vec<_>>())
                .collect::<Vec<_>>();
            keys.extend(["enter", "space"].map(str::to_owned));
            for hint in hints(context) {
                let key = hint.split(' ').next().unwrap_or_default();
                assert!(keys.iter().any(|known| known == key), "{context:?} {hint}");
            }
        }
    }

    #[test]
    fn help_uses_two_columns_where_they_fit() {
        let wide = help_lines(BindingContext::Log, 76);
        assert!(
            wide.iter()
                .any(|line| line.contains("a d") && line.contains("a n")),
            "{wide:#?}"
        );
        let narrow = help_lines(BindingContext::Log, 40);
        assert!(
            !narrow
                .iter()
                .any(|line| line.contains("a d") && line.contains("a n"))
        );
        for context in BindingContext::ALL {
            for width in [40, 60, 76, 100, 130] {
                for line in help_lines(context, width) {
                    assert!(
                        visible_width(&line) <= width,
                        "{context:?} {width} {line:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn help_scrolls_and_stops_at_the_end() {
        let count = help_lines(BindingContext::Log, 40).len();
        let (top, offset) = help_page(BindingContext::Log, 0, 40, 12);
        assert_eq!((top.len(), offset), (12, 0));
        assert!(top.last().is_some_and(|line| line.ends_with("more below")));
        let (end, offset) = help_page(BindingContext::Log, usize::MAX, 40, 12);
        assert_eq!(offset, count - 11);
        assert!(end.last().is_some_and(|line| line.ends_with("more above")));
        let (all, _) = help_page(BindingContext::Log, 5, 40, 200);
        assert_eq!(all.len(), count);
    }
}
