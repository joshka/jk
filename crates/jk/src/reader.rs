//! The answer beside or below a list: what jj says about the selected row.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use jk_cli::{JjCommandRunner, SystemJjCommandRunner};
use jk_core::JjCommandSpec;
use jk_tui::ansi_text::{fold_case, strip_ansi};
use jk_tui::change::{Change, TEMPLATE};
use jk_tui::chrome::{ViewChrome, render_help_overlay};
use jk_tui::command_discovery::{BindingContext, MenuAction, hints};
use jk_tui::log_view::LogAction;
use jk_tui::split::{self, ListSize};
use jk_tui::styles::TITLE;
use jk_tui::{scrollbar, surface};
use ratatui::Frame;
use ratatui::layout::{Margin, Rect};
use ratatui::prelude::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

use crate::key::AppKey;
use crate::menus::file_list_lines;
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
    /// What [`Change::parse`] reads.
    Change(Vec<String>),
    /// The answer is already here.
    Text(String),
}

#[derive(Debug)]
enum Body {
    Text(String),
    Change(Box<Change>),
}

/// A search in the full screen answer.
#[derive(Debug, Default)]
struct Search {
    query: String,
    /// Whether keys go to the query.
    typing: bool,
    current: Option<usize>,
    matches: usize,
}

/// The answer pane, shared by every list.
#[derive(Debug)]
pub struct Reader {
    repository: Option<PathBuf>,
    hidden: bool,
    shown: Option<Question>,
    asked: Option<Question>,
    body: Body,
    scroll: usize,
    zoomed: bool,
    /// Whether each change opens at its files, as `d` asked, and not at its description.
    at_files: bool,
    /// The rows of the answer that were on screen when it was last drawn.
    page: usize,
    /// The highlighted file while the list of files is open.
    picking: Option<usize>,
    side_by_side: bool,
    search: Option<Search>,
    sender: Sender<(Question, Body)>,
    answers: Receiver<(Question, Body)>,
}

impl Default for Reader {
    fn default() -> Self {
        let (sender, answers) = channel();
        Self {
            repository: None,
            hidden: false,
            shown: None,
            asked: None,
            body: Body::Text(String::new()),
            scroll: 0,
            zoomed: false,
            at_files: false,
            page: 20,
            picking: None,
            side_by_side: false,
            search: None,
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
        let Some(question) = question(view).filter(|_| self.zoomed || !self.hidden) else {
            return;
        };
        if self.asked.as_ref() == Some(&question) {
            return;
        }
        self.asked = Some(question.clone());
        let sender = self.sender.clone();
        let argv = match &question.ask {
            Ask::Text(text) => {
                let body = Body::Text(text.clone());
                let _ = sender.send((question, body));
                return;
            }
            Ask::Jj(argv) | Ask::Change(argv) => argv.clone(),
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
            let body = body.trim_start_matches('\n');
            let change = matches!(question.ask, Ask::Change(_))
                .then(|| Change::parse(body))
                .flatten();
            let body = change.map_or_else(
                || Body::Text(body.replace('\0', "")),
                |change| Body::Change(Box::new(change)),
            );
            let _ = sender.send((question, body));
        });
    }

    /// Takes in answers that have arrived; an answer to an earlier question is dropped.
    pub fn receive(&mut self) -> bool {
        let mut changed = false;
        while let Ok((question, body)) = self.answers.try_recv() {
            if self.asked.as_ref() == Some(&question) {
                // A refresh that finds the same change keeps the reader's place in it.
                let is_same = self.shown.as_ref().is_some_and(|shown| match question.ask {
                    Ask::Text(_) => *shown == question,
                    _ => shown.command == question.command,
                });
                self.body = body;
                if let Body::Change(change) = &mut self.body {
                    change.set_full(self.zoomed);
                }
                self.shown = Some(question);
                self.picking = None;
                if !is_same {
                    self.scroll = self.first_row();
                }
                self.find(false);
                changed = true;
            }
        }
        changed
    }

    /// Whether the answer has the whole screen.
    pub fn zoomed(&self, view: &AppView) -> bool {
        self.zoomed && question(view).is_some()
    }

    /// The kind of screen that the answer is while it has all of it.
    pub fn context(&self, view: &AppView) -> Option<BindingContext> {
        self.zoomed(view).then_some(match view {
            AppView::Log(_) => BindingContext::Change,
            AppView::OperationLog { .. } | AppView::Workspaces { .. } => {
                BindingContext::AnswerWithDiff
            }
            _ => BindingContext::Answer,
        })
    }

    /// Asks again about the same row, because the repository may have changed.
    pub fn forget(&mut self) {
        self.asked = None;
    }

    /// Whether keys are text for a search.
    pub fn is_typing(&self, view: &AppView) -> bool {
        self.zoomed(view) && self.search.as_ref().is_some_and(|search| search.typing)
    }

    /// Handles keys while a search is typed or a file is chosen. Returns whether one was.
    pub fn input(&mut self, view: &AppView, key: KeyEvent) -> bool {
        self.zoomed(view) && (self.search_input(key) || self.pick_input(key))
    }

    /// Leaves the search being typed or the list of files. Returns whether one was open.
    pub fn cancel_input(&mut self, view: &AppView) -> bool {
        if self.is_typing(view) {
            self.clear_search();
            return true;
        }
        self.zoomed(view) && self.picking.take().is_some()
    }

    /// Does what a key asks for, if that is up to the answer. Returns whether it was.
    pub fn act(&mut self, view: &AppView, key: AppKey) -> bool {
        if question(view).is_none() {
            return false;
        }
        if self.zoomed {
            return self.act_full_screen(view, key);
        }
        match key {
            AppKey::Open => self.open(false),
            AppKey::Files if matches!(view, AppView::Log(_)) => self.open(true),
            AppKey::HidePane => self.hidden = !self.hidden,
            AppKey::ScrollPaneDown => self.scroll_by(3),
            AppKey::ScrollPaneUp => self.scroll_by(-3),
            _ => return false,
        }
        true
    }

    /// Gives the answer the whole screen, at its start or its files.
    fn open(&mut self, at_files: bool) {
        self.zoomed = true;
        self.at_files = at_files;
        if let Body::Change(change) = &mut self.body {
            change.set_full(true);
        }
        self.scroll = self.first_row();
    }

    fn act_full_screen(&mut self, view: &AppView, key: AppKey) -> bool {
        let page = isize::try_from(self.page).unwrap_or(isize::MAX).max(1);
        match key {
            AppKey::StartSearch => {
                self.search = Some(Search {
                    typing: true,
                    ..Search::default()
                });
                self.find(false);
            }
            AppKey::SearchNext => self.step_match(true),
            AppKey::SearchPrevious => self.step_match(false),
            // The search was opened last, so it closes first.
            AppKey::Back if self.search.is_some() => self.clear_search(),
            AppKey::Back | AppKey::Close => self.close(),
            // jj's diff of another kind of row opens on top, so closing it comes back here.
            AppKey::Files if matches!(view, AppView::Log(_)) => {
                self.at_files = true;
                self.scroll = self.first_row();
            }
            AppKey::FileList => {
                if let Body::Change(change) = &mut self.body
                    && !change.file_paths().is_empty()
                {
                    self.picking = Some(change.file_at(self.scroll));
                }
            }
            AppKey::SideBySide | AppKey::Menu(MenuAction::SideBySide) => {
                self.side_by_side = !self.side_by_side;
            }
            AppKey::Menu(MenuAction::FirstRow) => self.scroll = 0,
            AppKey::Action(action) => match action {
                LogAction::Next => self.scroll_by(1),
                LogAction::Previous => self.scroll_by(-1),
                LogAction::HalfPageNext => self.scroll_by((page / 2).max(1)),
                LogAction::HalfPagePrevious => self.scroll_by(-(page / 2).max(1)),
                LogAction::PageNext => self.scroll_by(page),
                LogAction::PagePrevious => self.scroll_by(-page),
                LogAction::First => self.scroll = 0,
                LogAction::Last => self.scroll = usize::MAX,
                LogAction::PreviousFile => self.jump('['),
                LogAction::NextFile => self.jump(']'),
                LogAction::PreviousHunk => self.jump('{'),
                LogAction::NextHunk => self.jump('}'),
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    fn jump(&mut self, to: char) {
        if let Body::Change(change) = &mut self.body {
            self.scroll = change.jump(self.scroll, to);
        }
    }

    /// Where a new answer opens.
    fn first_row(&self) -> usize {
        match &self.body {
            Body::Change(change) if self.at_files => change.files_start(),
            _ => 0,
        }
    }

    /// Handles keys while the list of files is open. Returns whether it was.
    fn pick_input(&mut self, key: KeyEvent) -> bool {
        let (Some(file), Body::Change(change)) = (self.picking, &mut self.body) else {
            return false;
        };
        let count = change.file_paths().len();
        match key.code {
            KeyCode::Char('j') | KeyCode::Down => self.picking = Some((file + 1) % count),
            KeyCode::Char('k') | KeyCode::Up => self.picking = Some((file + count - 1) % count),
            KeyCode::Enter => {
                self.scroll = change.file_start(file);
                self.picking = None;
            }
            KeyCode::Esc | KeyCode::Char('f' | 'q') => self.picking = None,
            _ => {}
        }
        true
    }

    /// Looks for the query again, and shows the first match if `reveal` asks for it.
    fn find(&mut self, reveal: bool) {
        let Some(search) = &mut self.search else {
            return;
        };
        search.matches = match &mut self.body {
            Body::Text(text) => matching_lines(text, &search.query).len(),
            Body::Change(change) => change.search(&search.query),
        };
        search.current = None;
        if reveal {
            self.step_match(true);
        }
    }

    /// Goes to the next or previous match, and around at the ends.
    fn step_match(&mut self, forward: bool) {
        let Some(search) = self.search.as_mut().filter(|search| search.matches > 0) else {
            return;
        };
        let count = search.matches;
        let index = match (search.current, forward) {
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(index), true) => (index + 1) % count,
            (Some(index), false) => (index + count - 1) % count,
        };
        search.current = Some(index);
        match &mut self.body {
            // A few lines of context above it.
            Body::Text(text) => {
                self.scroll = matching_lines(text, &search.query)[index].saturating_sub(3);
            }
            Body::Change(change) => {
                if let Some(row) = change.select_match(index) {
                    self.scroll = row.saturating_sub(3);
                }
            }
        }
    }

    /// Handles keys while the query is being typed. Returns whether it was.
    fn search_input(&mut self, key: KeyEvent) -> bool {
        let Some(search) = self.search.as_mut().filter(|search| search.typing) else {
            return false;
        };
        match key.code {
            KeyCode::Esc => self.clear_search(),
            KeyCode::Enter if search.query.is_empty() => self.clear_search(),
            KeyCode::Enter => search.typing = false,
            KeyCode::Backspace => {
                search.query.pop();
                self.find(true);
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                search.query.clear();
                self.find(true);
            }
            KeyCode::Char(character)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                search.query.push(character);
                self.find(true);
            }
            _ => {}
        }
        true
    }

    fn clear_search(&mut self) {
        self.search = None;
        if let Body::Change(change) = &mut self.body {
            change.search("");
        }
    }

    /// The search as the hint row shows it.
    fn search_hints(&self) -> Option<String> {
        let search = self.search.as_ref()?;
        let place = match (search.current, search.matches) {
            _ if search.query.is_empty() => String::new(),
            (_, 0) => "no matches".to_owned(),
            (None, 1) => "1 match".to_owned(),
            (None, count) => format!("{count} matches"),
            (Some(index), count) => format!("{} of {count}", index + 1),
        };
        Some(if search.typing {
            format!("/{}▏  {place}  Enter keep  Esc clear", search.query)
        } else {
            format!(
                "/{}  {place}  n/N match  J/K change  Esc clear",
                search.query
            )
        })
    }

    /// Gives the list its room back.
    pub fn close(&mut self) {
        self.clear_search();
        self.zoomed = false;
        self.at_files = false;
        self.scroll = 0;
    }

    /// Drawing knows how long the answer is, so that is where the end is applied.
    fn scroll_by(&mut self, lines: isize) {
        self.scroll = self.scroll.saturating_add_signed(lines);
    }

    /// Draws the answer below or beside its list. The last one stays until the next arrives, so the
    /// pane never flashes.
    pub fn render(&mut self, frame: &mut Frame<'_>) {
        let Some(area) = split::answer_area() else {
            return;
        };
        self.render_answer(frame, area, true);
    }

    /// Draws the answer as a screen of its own, under the command that prints it.
    pub fn render_zoomed(&mut self, frame: &mut Frame<'_>, context: BindingContext) {
        let command = self
            .shown
            .as_ref()
            .map_or("", |shown| &shown.command)
            .to_owned();
        let areas = ViewChrome::layout(frame.area());
        let status = self
            .search_hints()
            .unwrap_or_else(|| hints(context, areas.status_width()));
        ViewChrome::new(&command, &status)
            .with_literal_title(true)
            .render(frame, areas);
        self.render_answer(frame, areas.content, false);
        if let (Some(picked), Body::Change(change)) = (self.picking, &self.body) {
            let lines = file_list_lines(&change.file_paths(), picked);
            render_help_overlay(frame, areas.content, "Files", &lines);
        }
    }

    fn render_answer(&mut self, frame: &mut Frame<'_>, area: Rect, docked: bool) {
        frame.render_widget(Clear, area);
        frame.render_widget(Block::new().style(surface::preview()), area);
        let Some(shown) = &self.shown else {
            return;
        };
        // The title row names the command of a full screen, so its heading is only the subject.
        let has_heading = docked || !shown.subject.is_empty();
        if has_heading {
            let heading = Rect { height: 1, ..area };
            frame.render_widget(Block::new().style(surface::band()), heading);
            let mut title = vec![Span::raw("   ")];
            if docked {
                // The change ID looks the same here as in the list.
                if let Body::Change(change) = &mut self.body {
                    title.push(Span::styled("show ", surface::supporting()));
                    title.extend(change.id().spans.iter().cloned());
                } else {
                    title.push(Span::styled(shown.command.as_str(), surface::supporting()));
                }
                title.push(Span::raw("  "));
            }
            title.push(Span::styled(shown.subject.as_str(), TITLE));
            let title = Line::from(title);
            let title_width = title.width();
            frame.render_widget(title, heading);
            surface::keep_readable(frame, heading);
            let hint = |key, label| {
                [
                    Span::styled(key, surface::accent()),
                    Span::styled(label, surface::supporting()),
                ]
            };
            let hints = Line::from_iter([hint("J/K", " scroll  "), hint("p", " hide ")].concat());
            if docked && title_width + hints.width() < usize::from(area.width) {
                frame.render_widget(hints.right_aligned(), heading);
            }
        }
        let top = u16::from(has_heading);
        let body = Rect {
            y: area.y + top,
            height: area.height.saturating_sub(top),
            ..area
        };
        // The answer's last column is free on every row, so the scrollbar goes there.
        let body = answer_text(body);
        let beside_bar = Rect {
            x: area.x,
            width: area.width.saturating_sub(1),
            ..body
        };
        let height = usize::from(body.height);
        self.page = height;
        let rows = match &mut self.body {
            Body::Text(text) => {
                let rows = text.lines().count();
                let last = rows.saturating_sub(height);
                self.scroll = self.scroll.min(last);
                let offset = u16::try_from(self.scroll).unwrap_or(u16::MAX);
                let paragraph = Paragraph::new(jk_tui::rendered_text(text)).scroll((offset, 0));
                frame.render_widget(paragraph, body);
                jk_tui::graph::join(frame, body, text, self.scroll);
                surface::band_file_headings(frame, body);
                if let Some(search) = &self.search {
                    let lines = matching_lines(text, &search.query);
                    let current = search
                        .current
                        .and_then(|index| lines.get(index))
                        .and_then(|line| line.checked_sub(self.scroll));
                    surface::mark_matches_in_any_case(frame, body, &search.query, current);
                }
                rows
            }
            Body::Change(change) => {
                change.set_full(!docked);
                self.scroll = change.render(frame, body, self.scroll, self.side_by_side);
                change.row_count()
            }
        };
        scrollbar::beside(frame, beside_bar, rows, self.scroll);
    }
}

/// The part of an answer's area that holds its text.
fn answer_text(area: Rect) -> Rect {
    area.inner(Margin::new(3, 1))
}

/// The lines that contain a query, as they look without color.
fn matching_lines(text: &str, query: &str) -> Vec<usize> {
    if query.is_empty() {
        return Vec::new();
    }
    let query = fold_case(query);
    text.lines()
        .enumerate()
        .filter(|(_, line)| fold_case(&strip_ansi(line)).contains(&query))
        .map(|(index, _)| index)
        .collect()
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
            let argv = ["show", commit, "--git", "-T", TEMPLATE];
            Some(Question {
                command: format!("show {change}"),
                subject: summary,
                ask: Ask::Change(argv.map(str::to_owned).to_vec()),
            })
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
                command: "output".to_owned(),
                subject: String::new(),
                ask: Ask::Text(snapshot.rendered().to_owned()),
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use jk_core::{LogEntry, LogSnapshot};
    use jk_tui::log_view::LogView;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;

    fn press(reader: &mut Reader, keys: &str) {
        let log = log("a");
        for key in keys.chars() {
            let code = match key {
                '\n' => KeyCode::Enter,
                '\u{1b}' => KeyCode::Esc,
                key => KeyCode::Char(key),
            };
            assert!(send(reader, &log, code), "{key:?}");
        }
    }

    /// Sends a key the way the application does, and returns whether the reader took it.
    fn send(reader: &mut Reader, view: &AppView, code: KeyCode) -> bool {
        let key = KeyEvent::new(code, KeyModifiers::NONE);
        if reader.input(view, key) {
            return true;
        }
        let context = reader.context(view).unwrap_or(BindingContext::Log);
        reader.act(view, AppKey::in_context(context, key))
    }

    fn reader() -> Reader {
        let text = (0..50)
            .map(|line| format!("\u{1b}[32mline\u{1b}[0m {line}\n"))
            .collect();
        Reader {
            zoomed: true,
            body: Body::Text(text),
            ..Reader::default()
        }
    }

    #[test]
    fn search_goes_to_each_match_and_around() {
        let mut reader = reader();
        // Neither colors inside the text nor capitals hide it.
        press(&mut reader, "/LINE 4\n");
        assert!(
            reader
                .search_hints()
                .is_some_and(|hints| hints.contains("1 of 11"))
        );
        assert_eq!(reader.scroll, 1);
        press(&mut reader, "n");
        assert_eq!(reader.scroll, 37);
        press(&mut reader, "NN");
        assert_eq!(reader.scroll, 46);
    }

    #[test]
    fn d_opens_a_change_at_its_files() {
        let patch = "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -0,0 +1 @@\n+one\n";
        let change = Change::parse(&format!("id\0header\0Why.\n\0{patch}")).expect("a change");
        let mut reader = Reader {
            body: Body::Change(Box::new(change)),
            ..Reader::default()
        };
        let log = log("a");
        assert!(send(&mut reader, &log, KeyCode::Char('d')));
        // The heading and the description come first, each with an empty row.
        assert!(reader.zoomed && reader.scroll == 4);
        send(&mut reader, &log, KeyCode::Esc);
        send(&mut reader, &log, KeyCode::Enter);
        assert!(reader.zoomed && reader.scroll == 0);
        // The same key goes there from the description.
        send(&mut reader, &log, KeyCode::Char('d'));
        assert!(reader.zoomed && reader.scroll == 4);
    }

    #[test]
    fn the_file_list_takes_keys_until_it_closes() {
        let patch = "diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -0,0 +1 @@\n+one\n\
            diff --git a/b b/b\n--- a/b\n+++ b/b\n@@ -0,0 +1 @@\n+two\n";
        let change = Change::parse(&format!("id\0header\0\0{patch}"));
        let Some(change) = change else {
            unreachable!("the output is a change");
        };
        let mut reader = Reader {
            zoomed: true,
            body: Body::Change(Box::new(change)),
            ..Reader::default()
        };
        press(&mut reader, "f");
        assert_eq!(reader.picking, Some(0));
        press(&mut reader, "jj");
        assert_eq!(reader.picking, Some(0));
        press(&mut reader, "k");
        assert_eq!(reader.picking, Some(1));
        press(&mut reader, "\u{1b}");
        assert!(reader.picking.is_none() && reader.zoomed);
    }

    #[test]
    fn keys_are_text_while_a_search_is_typed() {
        let mut reader = reader();
        press(&mut reader, "/qjJn");
        assert_eq!(
            reader.search.as_ref().map(|search| search.query.as_str()),
            Some("qjJn")
        );
        assert!(reader.zoomed);
    }

    #[test]
    fn escape_closes_the_search_before_the_screen() {
        let mut reader = reader();
        press(&mut reader, "/line\n\u{1b}");
        assert!(reader.search.is_none() && reader.zoomed);
        press(&mut reader, "\u{1b}");
        assert!(!reader.zoomed);
    }

    fn log(name: &str) -> AppView {
        let entry = LogEntry::new(name, format!("commit-{name}"), format!("Do {name}"));
        AppView::Log(LogView::new(LogSnapshot::new("○  row\n", vec![entry])))
    }

    fn press_list(reader: &mut Reader, view: &AppView, key: char) -> bool {
        send(reader, view, KeyCode::Char(key))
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
        assert!(matches!(question.ask, Ask::Change(argv) if argv[..2] == ["show", "commit-one"]));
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
        let _ = reader.sender.send((earlier, Body::Text("old".to_owned())));
        assert!(!reader.receive());
        let _ = reader.sender.send((current, Body::Text("new".to_owned())));
        assert!(reader.receive());
        assert!(matches!(&reader.body, Body::Text(text) if text == "new"));
    }

    /// Draws the full screen answer, 80 by 12.
    fn draw(reader: &mut Reader) -> String {
        let mut terminal = Terminal::new(TestBackend::new(80, 12)).expect("a terminal");
        terminal
            .draw(|frame| reader.render_zoomed(frame, BindingContext::Change))
            .expect("a frame");
        terminal.backend().to_string()
    }

    #[test]
    fn scrolling_stops_at_the_last_line_and_starts_over_with_a_new_answer() {
        let (mut reader, question) = asked(&log("one"));
        let text = Body::Text((0..50).map(|line| format!("line {line}\n")).collect());
        let _ = reader.sender.send((question.clone(), text));
        assert!(reader.receive());
        reader.zoomed = true;
        press(&mut reader, "G");
        assert!(draw(&mut reader).contains("line 49"));
        press(&mut reader, "k");
        let screen = draw(&mut reader);
        assert!(screen.contains("line 48") && !screen.contains("line 49"));

        // The same change after a refresh keeps its place.
        let text = Body::Text((0..60).map(|line| format!("line {line}\n")).collect());
        let _ = reader.sender.send((question, text));
        assert!(reader.receive());
        assert!(draw(&mut reader).contains("line 48"));

        let other = super::question(&log("two")).expect("a question");
        reader.asked = Some(other.clone());
        let _ = reader.sender.send((other, Body::Text("new".to_owned())));
        assert!(reader.receive());
        assert_eq!(reader.scroll, 0);
    }

    #[test]
    fn enter_gives_the_answer_the_whole_screen_and_escape_gives_it_back() {
        let view = log("one");
        let (mut reader, question) = asked(&view);
        let _ = reader
            .sender
            .send((question, Body::Text("the answer".to_owned())));
        assert!(reader.receive());

        assert!(send(&mut reader, &view, KeyCode::Enter));
        assert!(reader.zoomed(&view));
        let screen = draw(&mut reader);
        assert!(screen.contains("show one") && screen.contains("Do one"));
        assert!(screen.contains("the answer"));

        for back in [
            KeyCode::Esc,
            KeyCode::Backspace,
            KeyCode::Enter,
            KeyCode::Char('q'),
        ] {
            reader.zoomed = true;
            assert!(send(&mut reader, &view, back));
            assert!(!reader.zoomed(&view));
        }
    }

    #[test]
    fn capital_j_and_k_move_the_list_only_from_the_full_screen() {
        let view = log("one");
        let (mut reader, _) = asked(&view);
        assert!(send(&mut reader, &view, KeyCode::Char('J')));
        assert_eq!(reader.scroll, 3);

        reader.zoomed = true;
        assert!(
            !send(&mut reader, &view, KeyCode::Char('J')),
            "up to the list"
        );
        press(&mut reader, "/");
        assert!(
            send(&mut reader, &view, KeyCode::Char('J')),
            "text for the search"
        );
    }

    #[test]
    fn half_a_page_is_half_of_what_is_on_screen() {
        let mut reader = reader();
        draw(&mut reader);
        let page = reader.page;
        let view = log("a");
        let half = KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL);
        assert!(reader.act(&view, AppKey::in_context(BindingContext::Change, half)));
        assert_eq!(reader.scroll, page / 2);
        press(&mut reader, " ");
        assert_eq!(reader.scroll, page / 2 + page);
    }

    #[test]
    fn p_hides_the_answer_and_gives_the_list_its_room() {
        let view = log("one");
        let mut reader = Reader::default();
        assert!(reader.list_size(&view).is_some());
        assert!(press_list(&mut reader, &view, 'p'));
        assert!(reader.hides_answer(&view) && reader.list_size(&view).is_none());
        assert!(press_list(&mut reader, &view, 'p'));
        assert!(!reader.hides_answer(&view));
    }

    #[test]
    fn other_keys_stay_with_the_list() {
        let view = log("one");
        assert!(!press_list(&mut Reader::default(), &view, 'j'));
    }
}
