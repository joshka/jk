//! What each key does on each kind of screen.
//!
//! A key that a screen has no use for does nothing there. `jk_tui::command_discovery` lists the
//! same keys for help and hints, and a test here holds the two together.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use jk_tui::command_discovery::{BindingContext, Menu, MenuAction, menu_rows};
use jk_tui::log_view::LogAction;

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
    pub fn in_context(context: BindingContext, key: KeyEvent) -> Self {
        if key.modifiers.contains(KeyModifiers::ALT) {
            return Self::Ignore;
        }
        let on = Screen::new(context);
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            return on.control_key(key.code);
        }
        on.particular_key(key.code)
            .or_else(|| on.moving_key(key.code))
            .or_else(|| on.shared_key(key.code))
            .unwrap_or(Self::Ignore)
    }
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

    fn control_key(self, code: KeyCode) -> AppKey {
        let scrolls_lines = self.is_text || self.context == BindingContext::Log;
        match code {
            KeyCode::Char('c') => AppKey::Quit,
            KeyCode::Char('d') => AppKey::Action(LogAction::HalfPageNext),
            KeyCode::Char('u') => AppKey::Action(LogAction::HalfPagePrevious),
            KeyCode::Char('f') => AppKey::Action(LogAction::PageNext),
            KeyCode::Char('b') => AppKey::Action(LogAction::PagePrevious),
            KeyCode::Char('j') if scrolls_lines => AppKey::Action(LogAction::ScrollNextLine),
            KeyCode::Char('k') if scrolls_lines => AppKey::Action(LogAction::ScrollPreviousLine),
            _ => AppKey::Ignore,
        }
    }

    /// The keys that depend on the kind of screen.
    fn particular_key(self, code: KeyCode) -> Option<AppKey> {
        use BindingContext as On;
        let is_log = self.context == On::Log;
        let is_diff = self.context == On::Diff;
        let has_files = is_diff || self.context == On::Change;
        let folds = is_log || is_diff;
        let finds = is_log || !self.is_list();
        let menu = |menu: Menu| {
            (!menu_rows(menu, self.context).is_empty()).then_some(AppKey::OpenMenu(menu))
        };
        let action = match code {
            KeyCode::Char('g') => return menu(Menu::Go),
            KeyCode::Char('a') => return menu(Menu::Act),
            KeyCode::Char('v') if is_diff => return Some(AppKey::DiffFormat),
            KeyCode::Char('v') => return menu(Menu::View),
            KeyCode::Enter if self.is_list() => return Some(AppKey::Open),
            KeyCode::Enter if self.is_full_screen => return Some(AppKey::Close),
            KeyCode::Char('d')
                if is_log
                    || matches!(
                        self.context,
                        On::Change | On::AnswerWithDiff | On::Workspaces | On::OperationLog
                    ) =>
            {
                return Some(AppKey::Files);
            }
            KeyCode::Char('/') if finds => return Some(AppKey::StartSearch),
            KeyCode::Char('n') if finds => return Some(AppKey::SearchNext),
            KeyCode::Char('N') if finds => return Some(AppKey::SearchPrevious),
            KeyCode::Char('J') if self.is_list() => return Some(AppKey::ScrollPaneDown),
            KeyCode::Char('K') if self.is_list() => return Some(AppKey::ScrollPaneUp),
            KeyCode::Char('p') if self.is_list() => return Some(AppKey::HidePane),
            KeyCode::Char('J') if self.is_full_screen => return Some(AppKey::NextRow),
            KeyCode::Char('K') if self.is_full_screen => return Some(AppKey::PreviousRow),
            KeyCode::Char('s') if self.context == On::Change => return Some(AppKey::SideBySide),
            KeyCode::Char('f') if has_files => return Some(AppKey::FileList),
            KeyCode::Char('y') if self.context == On::CommandHistory => {
                return Some(AppKey::CopyCommand);
            }
            KeyCode::Char('e') if self.context == On::CommandOutput => {
                return Some(AppKey::EditCommandOutput);
            }
            KeyCode::Char(' ') if is_log => LogAction::ToggleMark,
            KeyCode::Char('b') if self.is_full_screen => LogAction::PagePrevious,
            KeyCode::Char('l') | KeyCode::Right if folds => LogAction::ToggleExpanded,
            KeyCode::Char('h') | KeyCode::Left if folds => LogAction::CollapseExpanded,
            KeyCode::Char('[') if has_files => LogAction::PreviousFile,
            KeyCode::Char(']') if has_files => LogAction::NextFile,
            KeyCode::Char('{') if has_files => LogAction::PreviousHunk,
            KeyCode::Char('}') if has_files => LogAction::NextHunk,
            KeyCode::Char('-') if is_diff => LogAction::FoldHunk,
            KeyCode::Char('+') if is_diff => LogAction::UnfoldHunk,
            KeyCode::Char('z') if is_diff => LogAction::ToggleFoldAll,
            KeyCode::Char('<') if is_diff => LogAction::HorizontalPrevious,
            KeyCode::Char('>') if is_diff => LogAction::HorizontalNext,
            _ => return None,
        };
        Some(AppKey::Action(action))
    }

    const fn moving_key(self, code: KeyCode) -> Option<AppKey> {
        let action = match code {
            KeyCode::Char('j') | KeyCode::Down => LogAction::Next,
            KeyCode::Char('k') | KeyCode::Up => LogAction::Previous,
            KeyCode::Char(' ') | KeyCode::PageDown => LogAction::PageNext,
            KeyCode::PageUp => LogAction::PagePrevious,
            KeyCode::Home => LogAction::First,
            KeyCode::Char('G') | KeyCode::End => LogAction::Last,
            _ => return None,
        };
        Some(AppKey::Action(action))
    }

    const fn shared_key(self, code: KeyCode) -> Option<AppKey> {
        Some(match code {
            KeyCode::Char('r') => AppKey::Action(LogAction::Refresh),
            KeyCode::Char(':') => AppKey::StartCommandMode,
            KeyCode::Char('!') => AppKey::StartExternalCommandMode,
            KeyCode::Char('?') => AppKey::Help,
            KeyCode::Char('q') => AppKey::Close,
            KeyCode::Esc | KeyCode::Backspace => AppKey::Back,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use jk_tui::command_discovery::help_sections;

    use super::*;

    fn plain(context: BindingContext, code: KeyCode) -> AppKey {
        AppKey::in_context(context, KeyEvent::new(code, KeyModifiers::NONE))
    }

    /// The name that help gives a key.
    fn name(code: KeyCode) -> String {
        match code {
            KeyCode::Char(' ') => "Space".to_owned(),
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
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::PageUp,
            KeyCode::PageDown,
            KeyCode::Home,
            KeyCode::End,
            KeyCode::Enter,
            KeyCode::Esc,
            KeyCode::Backspace,
            KeyCode::Tab,
            KeyCode::BackTab,
            KeyCode::Delete,
            KeyCode::Insert,
            KeyCode::F(1),
        ];
        let codes = (' '..='~').map(KeyCode::Char).chain(special);
        codes
            .flat_map(|code| [(code, KeyModifiers::NONE), (code, KeyModifiers::CONTROL)])
            .filter(|(code, modifiers)| {
                AppKey::in_context(context, KeyEvent::new(*code, *modifiers)) != AppKey::Ignore
            })
            .map(|(code, modifiers)| match modifiers {
                KeyModifiers::CONTROL => format!("Ctrl-{}", name(code)),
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
            let key = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::ALT);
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
        let key = KeyEvent::new(KeyCode::Char('G'), KeyModifiers::SHIFT);
        assert_eq!(
            AppKey::in_context(BindingContext::Log, key),
            AppKey::Action(LogAction::Last)
        );
    }
}
