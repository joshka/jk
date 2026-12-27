//! The answer beside or below a list: what jj says about the selected row.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use crossterm::event::{KeyCode, KeyEvent};
use jk_cli::{JjCommandRunner, SystemJjCommandRunner};
use jk_core::JjCommandSpec;
use jk_tui::split::{self, ListSize};
use jk_tui::styles::TITLE;
use jk_tui::surface;
use ratatui::Frame;
use ratatui::layout::{Margin, Rect};
use ratatui::prelude::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::state::AppView;

/// What a list asks about its selected row.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Question {
    /// The command, as the title row would show it.
    command: String,
    /// What the row is, when it has a name.
    subject: String,
    ask: Ask,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Ask {
    Jj(Vec<String>),
    /// The answer is already here.
    Text(String),
}

/// The answer pane, shared by every list.
#[derive(Debug)]
pub struct Reader {
    repository: Option<PathBuf>,
    hidden: bool,
    shown: Option<Question>,
    asked: Option<Question>,
    body: String,
    scroll: u16,
    sender: Sender<(Question, String)>,
    answers: Receiver<(Question, String)>,
}

impl Default for Reader {
    fn default() -> Self {
        let (sender, answers) = channel();
        Self {
            repository: None,
            hidden: false,
            shown: None,
            asked: None,
            body: String::new(),
            scroll: 0,
            sender,
            answers,
        }
    }
}

impl Reader {
    pub fn set_repository(&mut self, repository: Option<PathBuf>) {
        self.repository = repository;
    }

    /// Whether this list has an answer that `p` hid.
    pub fn hides_answer(&self, view: &AppView) -> bool {
        self.hidden && question(view).is_some()
    }

    /// The size of a list that takes an answer, unless answers are hidden.
    pub fn list_size(&self, view: &AppView) -> Option<ListSize> {
        if self.hidden {
            return None;
        }
        question(view)?;
        match view {
            AppView::Log(view) => Some(view.list_size()),
            AppView::OperationLog { view } => Some(view.list_size()),
            AppView::Bookmarks { view } => Some(view.list_size()),
            AppView::Workspaces { view } => Some(view.list_size()),
            AppView::CommandHistory { view } => Some(view.list_size()),
            _ => None,
        }
    }

    /// Asks about the selected row. Call when the selection rests, so moving never waits for jj.
    pub fn ask(&mut self, view: &AppView) {
        let Some(question) = question(view).filter(|_| !self.hidden) else {
            return;
        };
        if self.asked.as_ref() == Some(&question) {
            return;
        }
        self.asked = Some(question.clone());
        let sender = self.sender.clone();
        let argv = match &question.ask {
            Ask::Text(text) => {
                let text = text.clone();
                let _ = sender.send((question, text));
                return;
            }
            Ask::Jj(argv) => argv.clone(),
        };
        let mut spec = JjCommandSpec::render_read_only(argv);
        if let Some(repository) = &self.repository {
            spec = spec.with_repository(repository);
        }
        std::thread::spawn(move || {
            let body = match SystemJjCommandRunner.run(&spec) {
                Ok(output) if output.status.success() => output.stdout,
                Ok(output) => output.stderr,
                Err(error) => error.to_string().into_bytes(),
            };
            let body = String::from_utf8_lossy(&body);
            let _ = sender.send((question, body.trim_start_matches('\n').to_owned()));
        });
    }

    /// Takes in answers that have arrived; an answer to an earlier question is dropped.
    pub fn receive(&mut self) -> bool {
        let mut changed = false;
        while let Ok((question, body)) = self.answers.try_recv() {
            if self.asked.as_ref() == Some(&question) {
                self.shown = Some(question);
                self.body = body;
                self.scroll = 0;
                changed = true;
            }
        }
        changed
    }

    /// Handles the pane's own keys, which help lists from the shared key table.
    pub fn input(&mut self, view: &AppView, key: KeyEvent) -> bool {
        if question(view).is_none() {
            return false;
        }
        let last = u16::try_from(self.body.lines().count()).unwrap_or(u16::MAX);
        match key.code {
            KeyCode::Char('p') => self.hidden = !self.hidden,
            KeyCode::Char('J') => {
                self.scroll = self.scroll.saturating_add(3).min(last.saturating_sub(1));
            }
            KeyCode::Char('K') => self.scroll = self.scroll.saturating_sub(3),
            _ => return false,
        }
        true
    }

    /// Draws the answer. The last one stays until the next arrives, so the pane never flashes.
    pub fn render(&self, frame: &mut Frame<'_>) {
        let Some(area) = split::answer_area() else {
            return;
        };
        frame.render_widget(Clear, area);
        frame.render_widget(Block::new().style(surface::preview()), area);
        let heading = Rect { height: 1, ..area };
        frame.render_widget(Block::new().style(surface::band()), heading);
        let Some(shown) = &self.shown else {
            return;
        };
        let title = Line::from(vec![
            Span::styled(format!("   {}  ", shown.command), surface::supporting()),
            Span::styled(shown.subject.as_str(), TITLE),
        ]);
        frame.render_widget(title, heading);
        let hints = Line::from(vec![
            Span::styled("J/K", surface::accent()),
            Span::styled(" scroll  ", surface::supporting()),
            Span::styled("p", surface::accent()),
            Span::styled(" hide ", surface::supporting()),
        ]);
        frame.render_widget(hints.right_aligned(), heading);

        let body = Rect {
            y: area.y + 1,
            height: area.height.saturating_sub(1),
            ..area
        }
        .inner(Margin::new(3, 1));
        let text = jk_tui::rendered_text(&self.body);
        frame.render_widget(Paragraph::new(text).scroll((self.scroll, 0)), body);
        jk_tui::graph::join(frame, body, &self.body, usize::from(self.scroll));
        surface::band_file_headings(frame, body);
    }
}

/// What each list asks. An answer leaves out what the selected row already says.
fn question(view: &AppView) -> Option<Question> {
    let jj = |command: String, subject: String, argv: &[&str]| Question {
        command,
        subject,
        ask: Ask::Jj(argv.iter().map(|arg| (*arg).to_owned()).collect()),
    };
    match view {
        AppView::Log(view) => {
            let commit = view.selected_commit_id()?;
            let (change, summary) = view.commit_label(commit)?;
            let rest = "description.lines().skip(1).join(\"\\n\") ++ \"\\n\\n\"";
            Some(jj(
                format!("show {change}"),
                summary,
                &["show", commit, "-T", rest],
            ))
        }
        AppView::OperationLog { view } => {
            let row = view.selected_row()?;
            Some(jj(
                format!("op show {}", row.display_id),
                String::new(),
                &["op", "show", &row.operation_id, "-T", "\"\""],
            ))
        }
        AppView::Bookmarks { view } => {
            let row = view.selected_row()?;
            let target = row.normal_target()?;
            let remote = row.remote.iter().map(|remote| format!("@{remote}"));
            let remote = remote.collect::<String>();
            Some(jj(
                format!("log -r trunk()..{}{remote}", row.name),
                String::new(),
                &["log", "-r", &format!("trunk()..{target} | {target}")],
            ))
        }
        AppView::Workspaces { view } => {
            let row = view.selected_row()?;
            let commit = row.commit_id.as_deref()?;
            Some(jj(
                format!("log -r trunk()..{}@", row.name),
                String::new(),
                &["log", "-r", &format!("trunk()..{commit} | {commit}")],
            ))
        }
        AppView::CommandHistory { view } => {
            let row = view.selected_row()?;
            let snapshot = row.details.clone().into_snapshot();
            Some(Question {
                command: snapshot.title().to_lowercase(),
                subject: String::new(),
                ask: Ask::Text(snapshot.rendered().to_owned()),
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use crossterm::event::KeyModifiers;
    use jk_core::{LogEntry, LogSnapshot};
    use jk_tui::log_view::LogView;

    use super::*;

    fn log(name: &str) -> AppView {
        let entry = LogEntry::new(name, format!("commit-{name}"), format!("Do {name}"));
        AppView::Log(LogView::new(LogSnapshot::new("○  row\n", vec![entry])))
    }

    fn press(reader: &mut Reader, view: &AppView, key: char) -> bool {
        reader.input(view, KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE))
    }

    /// A reader that has asked about `view`, without running jj.
    fn asked(view: &AppView) -> (Reader, Question) {
        let question = question(view).expect("the log asks about its selected row");
        let reader = Reader {
            asked: Some(question.clone()),
            ..Reader::default()
        };
        (reader, question)
    }

    #[test]
    fn the_log_asks_jj_to_show_the_selected_commit() {
        let question = question(&log("one")).expect("a question");
        assert_eq!(question.command, "show one");
        assert_eq!(question.subject, "Do one");
        assert!(matches!(question.ask, Ask::Jj(argv) if argv[..2] == ["show", "commit-one"]));
    }

    #[test]
    fn a_remote_bookmark_is_named_with_its_remote() {
        use jk_tui::bookmark_view::{BookmarkRow, BookmarkView, BookmarkViewSnapshot};

        let row = BookmarkRow::new("main", vec!["abc".to_owned()]).with_remote("origin");
        let view = BookmarkView::new(BookmarkViewSnapshot::new(vec![row]));
        let question = question(&AppView::Bookmarks { view }).expect("a question");
        assert_eq!(question.command, "log -r trunk()..main@origin");
    }

    #[test]
    fn an_answer_to_an_earlier_question_is_dropped() {
        let (mut reader, current) = asked(&log("two"));
        let earlier = question(&log("one")).expect("a question");
        let _ = reader.sender.send((earlier, "old".to_owned()));
        assert!(!reader.receive());
        let _ = reader.sender.send((current, "new".to_owned()));
        assert!(reader.receive());
        assert_eq!(reader.body, "new");
    }

    #[test]
    fn scrolling_stops_at_the_last_line_and_starts_over_with_a_new_answer() {
        let view = log("one");
        let (mut reader, question) = asked(&view);
        reader.body = "line\n".repeat(5);
        for _ in 0..4 {
            assert!(press(&mut reader, &view, 'J'));
        }
        assert_eq!(reader.scroll, 4);
        assert!(press(&mut reader, &view, 'K'));
        assert_eq!(reader.scroll, 1);
        let _ = reader.sender.send((question, String::new()));
        assert!(reader.receive());
        assert_eq!(reader.scroll, 0);
    }

    #[test]
    fn p_hides_the_answer_and_gives_the_list_its_room() {
        let view = log("one");
        let mut reader = Reader::default();
        assert!(reader.list_size(&view).is_some());
        assert!(press(&mut reader, &view, 'p'));
        assert!(reader.hides_answer(&view) && reader.list_size(&view).is_none());
        assert!(press(&mut reader, &view, 'p'));
        assert!(!reader.hides_answer(&view));
    }

    #[test]
    fn other_keys_stay_with_the_list() {
        let view = log("one");
        assert!(!press(&mut Reader::default(), &view, 'j'));
    }
}
