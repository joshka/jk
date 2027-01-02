//! What each key does on each kind of screen.
//!
//! A key that a screen has no use for does nothing there. `jk_tui::command_discovery` lists the
//! same keys for help and hints, and a test here holds the two together.

use jk_tui::command_discovery::{BindingContext, Menu, MenuAction, menu_rows};
use jk_tui::log_view::LogAction;
use uncurses::event::{Key, KeyModifiers};

/// What a key asks for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppKey {
    /// Move, fold, mark, or refresh on the active screen.
    Action(LogAction),
    /// Open a menu.
    OpenMenu(Menu),
    /// Do what a menu row says.
    Menu(MenuAction),
    /// Read the selected row full screen.
    Open,
    /// Read the files of the selected row.
    Files,
    /// Step back: a search, marks, a full screen change, then the screen itself.
    Back,
    /// Close what is on top, or quit from the first screen.
    Close,
    /// Leave jk from anywhere.
    Quit,
    /// List the keys.
    Help,
    /// Type something to find.
    StartSearch,
    /// Go to the next match.
    SearchNext,
    /// Go to the previous match.
    SearchPrevious,
    /// Scroll the pane beside the list down.
    ScrollPaneDown,
    /// Scroll the pane beside the list up.
    ScrollPaneUp,
    /// Hide or show the pane beside the list.
    HidePane,
    /// Read the next row without leaving full screen.
    NextRow,
    /// Read the previous row without leaving full screen.
    PreviousRow,
    /// Put old and new text next to each other.
    SideBySide,
    /// Choose from the files of a change.
    FileList,
    /// Choose the format of jj's own diff.
    DiffFormat,
    /// Copy the selected command.
    CopyCommand,
    /// Edit the command that made this output.
    EditCommandOutput,
    /// Type a jj command.
    StartCommandMode,
    /// Type another command.
    StartExternalCommandMode,
    /// Nothing.
    Ignore,
}

impl AppKey {
    /// What a key does on a kind of screen.
    pub fn in_context(context: BindingContext, key: &Key) -> Self {
        if key.modifiers.contains(KeyModifiers::ALT) {
            return Self::Ignore;
        }
        let on = Screen::new(context);
        if key.modifiers.contains(KeyModifiers::CTRL) {
            return on.control_key(key);
        }
        on.particular_key(key)
            .or_else(|| on.moving_key(key))
            .or_else(|| on.shared_key(key))
            .unwrap_or(Self::Ignore)
    }
}

/// The value of the first binding that `key` matches. A binding is a pattern that [`Key::matches`]
/// takes, and a value that is `None` where the binding is off.
pub fn bound<T>(
    key: &Key,
    bindings: impl IntoIterator<Item = (&'static str, Option<T>)>,
) -> Option<T> {
    bindings
        .into_iter()
        .find_map(|(pattern, value)| value.filter(|_| key.matches(pattern)))
}

/// What the keys of a screen depend on.
#[derive(Clone, Copy)]
struct Screen {
    context: BindingContext,
    /// A row of a list, read full screen.
    is_full_screen: bool,
    /// Text that isn't about a row of a list.
    is_text: bool,
}

impl Screen {
    const fn new(context: BindingContext) -> Self {
        Self {
            context,
            is_full_screen: matches!(
                context,
                BindingContext::Change | BindingContext::Answer | BindingContext::AnswerWithDiff
            ),
            is_text: matches!(
                context,
                BindingContext::Diff | BindingContext::Inspection | BindingContext::CommandOutput
            ),
        }
    }

    const fn is_list(self) -> bool {
        !self.is_full_screen && !self.is_text
    }

    fn control_key(self, key: &Key) -> AppKey {
        let scrolls_lines = self.is_text || self.context == BindingContext::Log;
        let action = |on: bool, action| on.then_some(AppKey::Action(action));
        bound(
            key,
            [
                ("ctrl+c", Some(AppKey::Quit)),
                ("ctrl+d", action(true, LogAction::HalfPageNext)),
                ("ctrl+u", action(true, LogAction::HalfPagePrevious)),
                ("ctrl+f", action(true, LogAction::PageNext)),
                ("ctrl+b", action(true, LogAction::PagePrevious)),
                ("ctrl+j", action(scrolls_lines, LogAction::ScrollNextLine)),
                (
                    "ctrl+k",
                    action(scrolls_lines, LogAction::ScrollPreviousLine),
                ),
            ],
        )
        .unwrap_or(AppKey::Ignore)
    }

    /// The keys that depend on the kind of screen.
    fn particular_key(self, key: &Key) -> Option<AppKey> {
        use BindingContext as On;
        let is_log = self.context == On::Log;
        let is_diff = self.context == On::Diff;
        let has_files = is_diff || self.context == On::Change;
        let folds = is_log || is_diff;
        let finds = is_log || !self.is_list();
        let lists_files = is_log
            || matches!(
                self.context,
                On::Change | On::AnswerWithDiff | On::Workspaces | On::OperationLog
            );
        let menu = |menu: Menu| {
            (!menu_rows(menu, self.context).is_empty()).then_some(AppKey::OpenMenu(menu))
        };
        let action = |on: bool, action| on.then_some(AppKey::Action(action));
        let list = self.is_list();
        let full_screen = self.is_full_screen;
        bound(
            key,
            [
                ("g", menu(Menu::Go)),
                ("a", menu(Menu::Act)),
                ("v", is_diff.then_some(AppKey::DiffFormat)),
                ("v", menu(Menu::View)),
                ("enter", list.then_some(AppKey::Open)),
                ("enter", full_screen.then_some(AppKey::Close)),
                ("d", lists_files.then_some(AppKey::Files)),
                ("/", finds.then_some(AppKey::StartSearch)),
                ("n", finds.then_some(AppKey::SearchNext)),
                ("N", finds.then_some(AppKey::SearchPrevious)),
                ("J", list.then_some(AppKey::ScrollPaneDown)),
                ("K", list.then_some(AppKey::ScrollPaneUp)),
                ("p", list.then_some(AppKey::HidePane)),
                ("J", full_screen.then_some(AppKey::NextRow)),
                ("K", full_screen.then_some(AppKey::PreviousRow)),
                (
                    "s",
                    (self.context == On::Change).then_some(AppKey::SideBySide),
                ),
                ("f", has_files.then_some(AppKey::FileList)),
                (
                    "y",
                    (self.context == On::CommandHistory).then_some(AppKey::CopyCommand),
                ),
                (
                    "e",
                    (self.context == On::CommandOutput).then_some(AppKey::EditCommandOutput),
                ),
                ("space", action(is_log, LogAction::ToggleMark)),
                ("b", action(full_screen, LogAction::PagePrevious)),
                ("l", action(folds, LogAction::ToggleExpanded)),
                ("right", action(folds, LogAction::ToggleExpanded)),
                ("h", action(folds, LogAction::CollapseExpanded)),
                ("left", action(folds, LogAction::CollapseExpanded)),
                ("[", action(has_files, LogAction::PreviousFile)),
                ("]", action(has_files, LogAction::NextFile)),
                ("{", action(has_files, LogAction::PreviousHunk)),
                ("}", action(has_files, LogAction::NextHunk)),
                ("-", action(is_diff, LogAction::FoldHunk)),
                ("+", action(is_diff, LogAction::UnfoldHunk)),
                ("z", action(is_diff, LogAction::ToggleFoldAll)),
                ("<", action(is_diff, LogAction::HorizontalPrevious)),
                (">", action(is_diff, LogAction::HorizontalNext)),
            ],
        )
    }

    fn moving_key(self, key: &Key) -> Option<AppKey> {
        let action = |action| Some(AppKey::Action(action));
        bound(
            key,
            [
                ("j", action(LogAction::Next)),
                ("down", action(LogAction::Next)),
                ("k", action(LogAction::Previous)),
                ("up", action(LogAction::Previous)),
                ("space", action(LogAction::PageNext)),
                ("pgdown", action(LogAction::PageNext)),
                ("pgup", action(LogAction::PagePrevious)),
                ("home", action(LogAction::First)),
                ("G", action(LogAction::Last)),
                ("end", action(LogAction::Last)),
            ],
        )
    }

    fn shared_key(self, key: &Key) -> Option<AppKey> {
        bound(
            key,
            [
                ("r", Some(AppKey::Action(LogAction::Refresh))),
                (":", Some(AppKey::StartCommandMode)),
                ("!", Some(AppKey::StartExternalCommandMode)),
                ("?", Some(AppKey::Help)),
                ("q", Some(AppKey::Close)),
                ("esc", Some(AppKey::Back)),
                ("backspace", Some(AppKey::Back)),
            ],
        )
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use jk_tui::command_discovery::help_sections;
    use uncurses::event::KeyCode;

    use super::*;
    use crate::test_support::key;

    fn plain(context: BindingContext, code: KeyCode) -> AppKey {
        AppKey::in_context(context, &Key::new(code, KeyModifiers::empty()).normalized())
    }

    /// The name that help gives a key.
    fn name(code: KeyCode) -> String {
        match code {
            KeyCode::Space => "Space".to_owned(),
            KeyCode::Escape => "Esc".to_owned(),
            KeyCode::Char(character) => character.to_string(),
            KeyCode::Up => "↑".to_owned(),
            KeyCode::Down => "↓".to_owned(),
            KeyCode::Left => "←".to_owned(),
            KeyCode::Right => "→".to_owned(),
            KeyCode::PageUp => "PgUp".to_owned(),
            KeyCode::PageDown => "PgDn".to_owned(),
            code => format!("{code:?}"),
        }
    }

    fn accepted(context: BindingContext) -> BTreeSet<String> {
        let special = [
            KeyCode::Space,
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::PageUp,
            KeyCode::PageDown,
            KeyCode::Home,
            KeyCode::End,
            KeyCode::Enter,
            KeyCode::Escape,
            KeyCode::Backspace,
            KeyCode::Tab,
            KeyCode::Delete,
            KeyCode::Insert,
            KeyCode::F(1),
        ];
        let codes = ('!'..='~').map(KeyCode::Char).chain(special);
        codes
            .flat_map(|code| [(code, KeyModifiers::empty()), (code, KeyModifiers::CTRL)])
            .filter(|(code, modifiers)| {
                AppKey::in_context(context, &Key::new(*code, *modifiers).normalized())
                    != AppKey::Ignore
            })
            .map(|(code, modifiers)| match modifiers {
                KeyModifiers::CTRL => format!("Ctrl-{}", name(code)),
                _ => name(code),
            })
            .collect()
    }

    fn listed(context: BindingContext) -> BTreeSet<String> {
        let menus = Menu::ALL.map(Menu::title);
        let mut keys = BTreeSet::new();
        for (title, rows) in help_sections(context) {
            for (text, _) in rows {
                if menus.contains(&title) {
                    // The key that opens the menu, and then one that only counts inside it.
                    keys.extend(text.split(' ').next().map(str::to_owned));
                    continue;
                }
                for part in text.split(' ') {
                    let (prefix, pair) = part
                        .strip_prefix("Ctrl-")
                        .map_or(("", part), |pair| ("Ctrl-", pair));
                    match pair.split_once('/') {
                        Some((first, second)) if !first.is_empty() => {
                            keys.insert(format!("{prefix}{first}"));
                            keys.insert(format!("{prefix}{second}"));
                        }
                        _ => {
                            keys.insert(part.to_owned());
                        }
                    }
                }
            }
        }
        keys
    }

    #[test]
    fn help_lists_every_key_that_works_and_no_other() {
        for context in BindingContext::ALL {
            assert_eq!(accepted(context), listed(context), "{context:?}");
        }
    }

    #[test]
    fn nothing_changes_the_repository_without_the_act_menu() {
        for context in BindingContext::ALL {
            for character in ' '..='~' {
                let action = plain(context, KeyCode::Char(character));
                assert!(
                    !matches!(action, AppKey::Menu(_)),
                    "{context:?} {character}"
                );
            }
        }
    }

    #[test]
    fn capitals_are_only_used_for_known_pairs() {
        for context in BindingContext::ALL {
            let capitals = accepted(context)
                .into_iter()
                .filter(|key| key.len() == 1 && key.as_bytes()[0].is_ascii_uppercase())
                .collect::<Vec<_>>();
            assert!(
                capitals
                    .iter()
                    .all(|key| ["G", "J", "K", "N"].contains(&key.as_str())),
                "{context:?} {capitals:?}"
            );
        }
    }

    #[test]
    fn alt_never_counts_as_the_plain_key() {
        for context in BindingContext::ALL {
            let key = &key("alt+q");
            assert_eq!(AppKey::in_context(context, key), AppKey::Ignore);
        }
    }

    #[test]
    fn d_reads_files_wherever_there_are_some() {
        for context in [
            BindingContext::Log,
            BindingContext::Change,
            BindingContext::OperationLog,
            BindingContext::Workspaces,
        ] {
            assert_eq!(plain(context, KeyCode::Char('d')), AppKey::Files);
        }
        assert_eq!(
            plain(BindingContext::Bookmarks, KeyCode::Char('d')),
            AppKey::Ignore
        );
    }

    #[test]
    fn shift_makes_no_difference_to_a_capital() {
        let key = &key("shift+g");
        assert_eq!(
            AppKey::in_context(BindingContext::Log, key),
            AppKey::Action(LogAction::Last)
        );
    }
}
