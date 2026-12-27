//! The answer beside or below a list: what jj says about the selected row.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use jk_cli::{JjCommandRunner, SystemJjCommandRunner};
use jk_core::JjCommandSpec;
use jk_tui::change::{Change, SIDE_BY_SIDE, TEMPLATE};
use jk_tui::chrome::{ViewChrome, render_help_overlay};
use jk_tui::split::{self, ListSize};
use jk_tui::styles::TITLE;
use jk_tui::surface;
use ratatui::Frame;
use ratatui::layout::{Margin, Rect};
use ratatui::prelude::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};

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
    /// Whether jj is set up to draw diffs with another program, which `d` then shows.
    diff_tool: Arc<AtomicBool>,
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
            diff_tool: Arc::default(),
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
        let mut spec = JjCommandSpec::render_read_only(
            ["config", "list", "ui.diff-formatter", "ui.diff.tool"].map(str::to_owned),
        );
        if let Some(repository) = &self.repository {
            spec = spec.with_repository(repository);
        }
        let diff_tool = Arc::clone(&self.diff_tool);
        std::thread::spawn(move || {
            if let Ok(output) = SystemJjCommandRunner.run(&spec) {
                let config =
                    jk_tui::ansi_text::strip_ansi(&String::from_utf8_lossy(&output.stdout));
                diff_tool.store(names_diff_tool(&config), Ordering::Relaxed);
            }
        });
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
                self.body = body;
                if let Body::Change(change) = &mut self.body {
                    change.set_full(self.zoomed);
                }
                self.shown = Some(question);
                self.picking = None;
                self.scroll = self.first_row();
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

    /// Handles the pane's own keys. Help lists them from the shared key table.
    pub fn input(&mut self, view: &AppView, key: KeyEvent) -> bool {
        if question(view).is_none() {
            return false;
        }
        if self.zoomed {
            return self.zoomed_input(key);
        }
        match key.code {
            KeyCode::Enter => self.zoomed = true,
            KeyCode::Char('d') if self.reads_diff(view) => {
                self.zoomed = true;
                self.at_files = true;
                if let Body::Change(change) = &mut self.body {
                    change.set_full(true);
                }
                self.scroll = self.first_row();
            }
            KeyCode::Char('p') => self.hidden = !self.hidden,
            KeyCode::Char('J') => self.scroll_by(3),
            KeyCode::Char('K') => self.scroll_by(-3),
            _ => return false,
        }
        true
    }

    /// Whether `d` opens the change here, and not as another program draws it.
    fn reads_diff(&self, view: &AppView) -> bool {
        matches!(view, AppView::Log(_)) && !self.diff_tool.load(Ordering::Relaxed)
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

    /// The list key for one that moves the list behind a full screen answer: `J` and `K`.
    ///
    /// Beside a list, `j` moves the list and `J` the answer. Full screen, it is the reverse.
    pub fn list_key(&self, view: &AppView, key: KeyEvent) -> Option<KeyEvent> {
        let typing = self.search.as_ref().is_some_and(|search| search.typing);
        if !self.zoomed(view) || typing || self.picking.is_some() {
            return None;
        }
        let code = match key.code {
            KeyCode::Char('J') => KeyCode::Down,
            KeyCode::Char('K') => KeyCode::Up,
            _ => return None,
        };
        Some(KeyEvent::new(code, KeyModifiers::NONE))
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

    /// The same movement keys as every other full screen of text.
    fn zoomed_input(&mut self, key: KeyEvent) -> bool {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        if !(control && key.code == KeyCode::Char('c')) && self.search_input(key) {
            return true;
        }
        if !(control && key.code == KeyCode::Char('c')) && self.pick_input(key) {
            return true;
        }
        match (key.code, &mut self.body) {
            (KeyCode::Char('c'), _) if control => return false,
            (KeyCode::Char(':' | 'q'), _) => return false,
            (KeyCode::Char('d'), _) if control => self.scroll_by(10),
            (KeyCode::Char('u'), _) if control => self.scroll_by(-10),
            (KeyCode::Char('/'), _) => {
                self.search = Some(Search {
                    typing: true,
                    ..Search::default()
                });
                self.find(false);
            }
            (KeyCode::Char('n'), _) => self.step_match(true),
            (KeyCode::Char('N'), _) => self.step_match(false),
            // The search was opened last, so it closes first.
            (KeyCode::Esc, _) if self.search.is_some() => self.clear_search(),
            (KeyCode::Esc | KeyCode::Enter | KeyCode::Backspace, _) => {
                self.close();
            }
            // Keys that open another list, as they do from this one.
            (KeyCode::Char('H' | 'L' | 'B' | 'C' | 'W' | 'o'), _) => {
                self.close();
                return false;
            }
            // jj's own diff opens on top, so closing it comes back here.
            (KeyCode::Char('d'), _) => return false,
            (KeyCode::Char('f'), Body::Change(change)) if !change.file_paths().is_empty() => {
                self.picking = Some(change.file_at(self.scroll));
            }
            (KeyCode::Char('j') | KeyCode::Down, _) => self.scroll_by(1),
            (KeyCode::Char('k') | KeyCode::Up, _) => self.scroll_by(-1),
            (KeyCode::Char(' ') | KeyCode::PageDown, _) => self.scroll_by(20),
            (KeyCode::Char('b') | KeyCode::PageUp, _) => self.scroll_by(-20),
            (KeyCode::Char('g') | KeyCode::Home, _) => self.scroll = 0,
            (KeyCode::Char('G') | KeyCode::End, _) => self.scroll = usize::MAX,
            (KeyCode::Char('s'), _) => self.side_by_side = !self.side_by_side,
            (KeyCode::Char(jump @ ('[' | ']' | '{' | '}')), Body::Change(change)) => {
                self.scroll = change.jump(self.scroll, jump);
            }
            _ => {}
        }
        true
    }

    /// Gives the list its room back.
    fn close(&mut self) {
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
    pub fn render_zoomed(&mut self, frame: &mut Frame<'_>) {
        let command = self
            .shown
            .as_ref()
            .map_or("", |shown| &shown.command)
            .to_owned();
        let has_two_sides = answer_text(frame.area()).width >= SIDE_BY_SIDE;
        let hints = match &self.body {
            Body::Change(_) if has_two_sides => {
                "j/k scroll  J/K next change  / search  [/] file  f files  {/} hunk  s side by side  \
                 d jj diff  Esc back"
            }
            Body::Change(_) => {
                "j/k scroll  J/K next change  / search  [/] file  f files  {/} hunk  d jj diff  \
                 Esc back"
            }
            Body::Text(_) => "j/k scroll  J/K next row  / search  space page  g/G ends  Esc back",
        };
        let areas = ViewChrome::layout(frame.area());
        let search = self.search_hints();
        ViewChrome::new(&command, search.as_deref().unwrap_or(hints))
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
                if let Body::Change(change) = &self.body {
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
        let body = answer_text(body);
        let height = usize::from(body.height);
        match &mut self.body {
            Body::Text(text) => {
                let last = text.lines().count().saturating_sub(height);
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
                    surface::mark_matches(frame, body, &search.query, current);
                }
            }
            Body::Change(change) => {
                change.set_full(!docked);
                self.scroll = change.render(frame, body, self.scroll, self.side_by_side);
            }
        }
    }
}

/// The part of an answer's area that holds its text.
fn answer_text(area: Rect) -> Rect {
    area.inner(Margin::new(3, 1))
}

/// Whether `jj config list` names a program for diffs. Names of jj's own formats start with `:`.
fn names_diff_tool(config: &str) -> bool {
    config
        .lines()
        .filter_map(|line| line.split_once('='))
        .any(|(_, value)| !value.trim().trim_matches(['"', '\'']).starts_with(':'))
}

/// The lines that contain a query, as they look without color.
fn matching_lines(text: &str, query: &str) -> Vec<usize> {
    if query.is_empty() {
        return Vec::new();
    }
    text.lines()
        .enumerate()
        .filter(|(_, line)| jk_tui::ansi_text::strip_ansi(line).contains(query))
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
        for key in keys.chars() {
            let code = match key {
                '\n' => KeyCode::Enter,
                '\u{1b}' => KeyCode::Esc,
                key => KeyCode::Char(key),
            };
            assert!(reader.zoomed_input(KeyEvent::new(code, KeyModifiers::NONE)));
        }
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
        // Colors inside the text don't hide it.
        press(&mut reader, "/line 4\n");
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
    fn only_a_program_counts_as_a_diff_tool() {
        assert!(!names_diff_tool(""));
        assert!(!names_diff_tool("ui.diff-formatter = \":git\"\n"));
        assert!(names_diff_tool(
            "ui.diff-formatter = [\"difft\", \"$left\"]\n"
        ));
        assert!(names_diff_tool("ui.diff.tool = 'delta'\n"));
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
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        assert!(reader.input(&log, key(KeyCode::Char('d'))));
        // The heading and the description come first, each with an empty row.
        assert!(reader.zoomed && reader.scroll == 4);
        reader.input(&log, key(KeyCode::Esc));
        reader.input(&log, key(KeyCode::Enter));
        assert!(reader.zoomed && reader.scroll == 0);

        reader.input(&log, key(KeyCode::Esc));
        reader.diff_tool.store(true, Ordering::Relaxed);
        assert!(!reader.input(&log, key(KeyCode::Char('d'))) && !reader.zoomed);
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
        // `d` goes on to jj's own diff.
        let key = KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE);
        assert!(!reader.zoomed_input(key));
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
            .draw(|frame| reader.render_zoomed(frame))
            .expect("a frame");
        terminal.backend().to_string()
    }

    #[test]
    fn scrolling_stops_at_the_last_line_and_starts_over_with_a_new_answer() {
        let (mut reader, question) = asked(&log("one"));
        let text = Body::Text((0..50).map(|line| format!("line {line}\n")).collect());
        let _ = reader.sender.send((question.clone(), text));
        assert!(reader.receive());
        press(&mut reader, "G");
        assert!(draw(&mut reader).contains("line 49"));
        press(&mut reader, "k");
        let screen = draw(&mut reader);
        assert!(screen.contains("line 48") && !screen.contains("line 49"));

        let _ = reader.sender.send((question, Body::Text("new".to_owned())));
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
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);

        assert!(reader.input(&view, key(KeyCode::Enter)));
        assert!(reader.zoomed(&view));
        let screen = draw(&mut reader);
        assert!(screen.contains("show one") && screen.contains("Do one"));
        assert!(screen.contains("the answer"));

        for back in [KeyCode::Esc, KeyCode::Backspace] {
            reader.zoomed = true;
            assert!(reader.input(&view, key(back)));
            assert!(!reader.zoomed(&view));
        }

        // Quitting is up to the application.
        reader.zoomed = true;
        assert!(!reader.input(&view, key(KeyCode::Char('q'))));
    }

    #[test]
    fn keys_for_other_screens_still_open_them() {
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        for list in ['H', 'L', 'B', 'C', 'W', 'o'] {
            let mut reader = reader();
            assert!(!reader.zoomed_input(key(KeyCode::Char(list))));
            assert!(!reader.zoomed, "{list} opens a list, not its answer");
        }
        let mut reader = reader();
        assert!(!reader.zoomed_input(key(KeyCode::Char('d'))));
        assert!(reader.zoomed);
        assert!(reader.zoomed_input(key(KeyCode::Backspace)));
        assert!(!reader.zoomed);
    }

    #[test]
    fn side_by_side_is_offered_where_it_fits() {
        let patch = "id\0header\0\0diff --git a/a b/a\n--- a/a\n+++ b/a\n@@ -1 +1 @@\n-old\n+new\n";
        for (width, fits) in [(105, false), (106, true)] {
            let mut reader = reader();
            reader.body = Body::Change(Box::new(Change::parse(patch).expect("a change")));
            let mut terminal = Terminal::new(TestBackend::new(width, 12)).expect("a terminal");
            terminal
                .draw(|frame| reader.render_zoomed(frame))
                .expect("a frame");
            let screen = terminal.backend().to_string();
            assert_eq!(screen.contains("side by side"), fits, "{width} columns");
        }
    }

    #[test]
    fn capital_j_and_k_move_the_list_only_from_the_full_screen() {
        let view = log("one");
        let (mut reader, _) = asked(&view);
        let key = |character| KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE);
        assert_eq!(reader.list_key(&view, key('J')), None);

        reader.zoomed = true;
        let moved = |reader: &Reader, character| {
            reader
                .list_key(&view, key(character))
                .map(|moved| moved.code)
        };
        assert_eq!(moved(&reader, 'J'), Some(KeyCode::Down));
        assert_eq!(moved(&reader, 'K'), Some(KeyCode::Up));
        assert_eq!(moved(&reader, 'j'), None);

        press(&mut reader, "/");
        assert_eq!(moved(&reader, 'J'), None);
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
