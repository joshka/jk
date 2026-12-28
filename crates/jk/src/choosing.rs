//! Choosing a change in the graph for a command: the choice itself, and the panel that explains it.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use jk_tui::log_view::{LogView, RevisionChoice};
use jk_tui::styles::{TITLE, dialog_accent, dialog_action, dialog_error, dialog_supporting};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::prelude::{Line, Span};
use ratatui::widgets::Paragraph;

/// The changes that can be chosen, a search to narrow them, and the current one.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Picker {
    pub choices: Vec<RevisionChoice>,
    pub query: String,
    pub searching: bool,
    pub selected: usize,
}

impl Picker {
    /// The visible changes other than `sources`, starting at `current` when it is one of them.
    pub fn new(log: &LogView, sources: &[String], current: Option<&str>) -> Self {
        let choices = log
            .revision_choices()
            .into_iter()
            .filter(|choice| !sources.contains(&choice.revision))
            .collect::<Vec<_>>();
        let selected = current
            .and_then(|commit| choices.iter().position(|choice| choice.revision == commit))
            .unwrap_or(0);
        Self {
            choices,
            selected,
            ..Self::default()
        }
    }

    /// Forgets the search. Returns whether there was one.
    pub fn clear_search(&mut self) -> bool {
        let chosen = self.chosen();
        let had_search = !std::mem::take(&mut self.query).is_empty();
        self.selected = chosen
            .and_then(|commit| {
                let mut choices = self.choices.iter();
                choices.position(|choice| choice.revision == commit)
            })
            .unwrap_or(0);
        had_search
    }

    pub fn filtered(&self) -> Vec<&RevisionChoice> {
        let query = self.query.to_lowercase();
        self.choices
            .iter()
            .filter(|choice| {
                query.is_empty()
                    || choice.revision.to_lowercase().contains(&query)
                    || choice.summary.to_lowercase().contains(&query)
            })
            .collect()
    }

    pub fn chosen(&self) -> Option<String> {
        self.filtered()
            .get(self.selected)
            .map(|choice| choice.revision.clone())
    }

    /// Handles moving and searching. Returns whether the key was one of those.
    pub fn input(&mut self, key: KeyEvent) -> bool {
        if self.searching {
            match key.code {
                // The match is found, and choosing it is a decision of its own.
                KeyCode::Enter => self.searching = false,
                KeyCode::Esc => {
                    self.searching = false;
                    self.clear_search();
                }
                KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.query.clear();
                    self.selected = 0;
                }
                KeyCode::Backspace => {
                    self.query.pop();
                    self.selected = 0;
                }
                KeyCode::Up => self.step(false),
                KeyCode::Down => self.step(true),
                KeyCode::Char(character)
                    if !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
                {
                    self.query.push(character);
                    self.selected = 0;
                }
                _ => {}
            }
            return true;
        }
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return true;
        }
        match key.code {
            // A new search, not more of the last one. The change it found stays current until
            // typing.
            KeyCode::Char('/') => {
                self.clear_search();
                self.searching = true;
            }
            KeyCode::Up | KeyCode::Char('k') => self.step(false),
            KeyCode::Down | KeyCode::Char('j') => self.step(true),
            KeyCode::Home | KeyCode::Char('g') => self.selected = 0,
            KeyCode::End | KeyCode::Char('G') => {
                self.selected = self.filtered().len().saturating_sub(1);
            }
            _ => return false,
        }
        true
    }

    fn step(&mut self, forward: bool) {
        let last = self.filtered().len().saturating_sub(1);
        self.selected = if forward {
            self.selected.saturating_add(1).min(last)
        } else {
            self.selected.saturating_sub(1)
        };
    }

    /// The search as a panel line, while there is one.
    pub fn search_line(&self) -> Option<Line<'static>> {
        (self.searching || !self.query.is_empty()).then(|| {
            Line::from(vec![
                Span::styled("/       ", dialog_accent()),
                Span::raw(self.query.clone()),
                Span::raw(if self.searching { "▏" } else { "" }),
            ])
        })
    }
}

pub fn change_of(log: &LogView, commit: &str) -> Option<String> {
    log.entries()
        .iter()
        .find(|entry| entry.commit_id() == commit)
        .map(|entry| entry.change_id().to_owned())
}

/// The short change ID and first description line of a commit.
pub fn label(log: &LogView, commit: &str) -> (String, String) {
    log.commit_label(commit).unwrap_or_else(|| {
        let short = commit.get(..12).unwrap_or(commit);
        (short.to_owned(), String::new())
    })
}

/// A panel line that names a change and its part in the command.
pub fn named_line(log: &LogView, lead: &str, commit: &str) -> Line<'static> {
    let (change, summary) = label(log, commit);
    Line::from(vec![
        lead_span(lead),
        Span::raw(change),
        Span::raw("  "),
        Span::styled(summary, TITLE),
    ])
}

pub fn lead_span(lead: &str) -> Span<'static> {
    Span::styled(format!("{lead:<8}"), dialog_supporting())
}

pub fn command_line(command: String) -> Line<'static> {
    Line::from(vec![lead_span("$"), Span::raw(command)])
}

pub fn nothing_matches() -> Line<'static> {
    Line::from(Span::styled("No visible change matches.", dialog_error()))
}

/// One row of choices, with the current one filled.
pub fn choices_line(
    lead: &str,
    choices: &[(&'static str, &'static str)],
    current: usize,
) -> Line<'static> {
    let mut spans = vec![lead_span(lead)];
    for (index, (key, label)) in choices.iter().enumerate() {
        let style = if index == current {
            dialog_action()
        } else {
            dialog_supporting()
        };
        spans.push(Span::styled(" ", style));
        spans.push(Span::styled(*key, style.patch(dialog_accent())));
        spans.push(Span::styled(format!(" {label} "), style));
        spans.push(Span::raw("  "));
    }
    Line::from(spans)
}

/// Draws the panel below the graph, with its keys on the bottom row.
pub fn render_panel(
    frame: &mut Frame<'_>,
    title: &'static str,
    lines: Vec<Line<'static>>,
    hints: &[(&'static str, &'static str)],
) {
    let screen = frame.area();
    let size = Rect::new(
        0,
        0,
        screen.width.saturating_sub(1).min(84),
        lines.len() as u16 + 3,
    );
    let panel = jk_tui::surface::open_panel(frame, size);
    // The panel is as wide as the screen's part it sits in, so long lines may use all of it.
    let content = Rect::new(
        panel.x + 2,
        panel.y + 2,
        screen.right().saturating_sub(panel.x + 3),
        panel.height.saturating_sub(2),
    );
    let title = Line::from(Span::styled(title, dialog_accent()));
    frame.render_widget(title, Rect::new(content.x, panel.y, content.width, 1));
    frame.render_widget(Paragraph::new(lines), content);
    let hints = hints
        .iter()
        .enumerate()
        .flat_map(|(index, (key, label))| {
            let gap = if index == 0 { "" } else { "   " };
            [
                Span::raw(gap),
                Span::styled(*key, dialog_accent()),
                Span::raw(format!(" {label}")),
            ]
        })
        .collect::<Vec<_>>();
    jk_tui::surface::show_hints(frame, Line::from(hints));
}

#[cfg(test)]
mod tests {
    use jk_core::{LogEntry, LogSnapshot};

    use super::*;

    fn log() -> LogView {
        let entries = ["one", "two", "three"]
            .into_iter()
            .enumerate()
            .map(|(line, name)| {
                LogEntry::new(name, format!("commit-{name}"), format!("Do {name}"))
                    .with_rendered_line(line)
            })
            .collect();
        LogView::new(LogSnapshot::new("○  one\n○  two\n○  three\n", entries))
    }

    fn press(picker: &mut Picker, code: KeyCode) -> bool {
        picker.input(KeyEvent::new(code, KeyModifiers::NONE))
    }

    #[test]
    fn a_source_is_not_a_choice() {
        let picker = Picker::new(&log(), &["commit-one".to_owned()], Some("commit-three"));
        assert_eq!(picker.choices.len(), 2);
        assert_eq!(picker.chosen().as_deref(), Some("commit-three"));
    }

    #[test]
    fn keys_move_and_stop_at_the_ends() {
        let mut picker = Picker::new(&log(), &[], None);
        for (code, expected) in [
            (KeyCode::Char('k'), "commit-one"),
            (KeyCode::Char('j'), "commit-two"),
            (KeyCode::Char('G'), "commit-three"),
            (KeyCode::Char('j'), "commit-three"),
            (KeyCode::Char('g'), "commit-one"),
        ] {
            assert!(press(&mut picker, code));
            assert_eq!(picker.chosen().as_deref(), Some(expected), "{code:?}");
        }
        assert!(!press(&mut picker, KeyCode::Enter));
    }

    #[test]
    fn typing_narrows_the_choices() {
        let mut picker = Picker::new(&log(), &[], None);
        for character in "/THR".chars() {
            press(&mut picker, KeyCode::Char(character));
        }
        assert_eq!(picker.chosen().as_deref(), Some("commit-three"));
        press(&mut picker, KeyCode::Char('x'));
        assert_eq!(picker.chosen(), None);
    }

    #[test]
    fn enter_keeps_the_match_and_only_then_is_free_to_run() {
        let mut picker = Picker::new(&log(), &[], None);
        for character in "/thr".chars() {
            press(&mut picker, KeyCode::Char(character));
        }
        assert!(press(&mut picker, KeyCode::Enter), "ends the search");
        assert_eq!(picker.chosen().as_deref(), Some("commit-three"));
        assert!(!press(&mut picker, KeyCode::Enter), "goes to the command");

        // Leaving the search keeps the change it found.
        assert!(picker.clear_search());
        assert_eq!(picker.chosen().as_deref(), Some("commit-three"));
        assert_eq!(picker.filtered().len(), 3);
        assert!(!picker.clear_search());
    }

    #[test]
    fn slash_after_a_search_starts_a_new_one() {
        let mut picker = Picker::new(&log(), &[], None);
        for character in "/thr".chars() {
            press(&mut picker, KeyCode::Char(character));
        }
        press(&mut picker, KeyCode::Enter);

        press(&mut picker, KeyCode::Char('/'));
        assert!(picker.searching && picker.query.is_empty());
        assert_eq!(picker.chosen().as_deref(), Some("commit-three"));

        for character in "two".chars() {
            press(&mut picker, KeyCode::Char(character));
        }
        assert_eq!(picker.query, "two");
        assert_eq!(picker.chosen().as_deref(), Some("commit-two"));

        // Escape clears the new search. It does not bring the first one back.
        press(&mut picker, KeyCode::Esc);
        assert!(!picker.searching && picker.query.is_empty());
        assert_eq!(picker.chosen().as_deref(), Some("commit-two"));
    }

    #[test]
    fn control_u_starts_the_search_over() {
        let mut picker = Picker::new(&log(), &[], None);
        for character in "/thr".chars() {
            press(&mut picker, KeyCode::Char(character));
        }
        picker.input(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        assert!(picker.searching && picker.query.is_empty());
    }
}
