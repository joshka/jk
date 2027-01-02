//! When the screen is drawn, and how a drawing reaches the terminal.
//!
//! Drawing also settles state that the next key may need, such as the size of a page, the end of an
//! answer, and whether a question is in view to be confirmed. So every key gets its own drawing,
//! except repeats of a key that only moves by a row, which end in the same place either way.

use std::io::{self, Write};

use crossterm::event::{Event, KeyEvent};
use crossterm::terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate};
use crossterm::{execute, queue};
use jk_tui::log_view::LogAction;
use ratatui::backend::CrosstermBackend;
use ratatui::{Frame, Terminal};

use crate::active_binding_context;
use crate::key::AppKey;
use crate::state::AppState;

/// The most presses that share a drawing, so that a long scroll still shows its way.
const MOST_PRESSES: usize = 64;

/// Draws a frame that the terminal shows all at once, if it knows how to.
pub fn draw<W: Write>(
    terminal: &mut Terminal<CrosstermBackend<W>>,
    render: impl FnOnce(&mut Frame<'_>),
) -> io::Result<()> {
    queue!(terminal.backend_mut(), BeginSynchronizedUpdate)?;
    let drawn = terminal.draw(render).map(|_| ());
    // The terminal shows nothing new until this, so it is sent even if drawing failed.
    let ended = end_frame(terminal.backend_mut());
    drawn.and(ended)
}

/// Lets the terminal show what it has, in case a drawing was cut short.
pub fn end_frame(writer: &mut impl Write) -> io::Result<()> {
    execute!(writer, EndSynchronizedUpdate)
}

/// Whether repeats of a key may share a drawing: it moves the screen by a row or so, and isn't for
/// a question, a menu, or a field.
pub fn can_share_drawing(state: &AppState, key: KeyEvent) -> bool {
    state.modes.active().is_none()
        && !state.reader.is_typing(state.views.active())
        && matches!(
            AppKey::in_context(active_binding_context(state), key),
            AppKey::Action(
                LogAction::Next
                    | LogAction::Previous
                    | LogAction::ScrollNextLine
                    | LogAction::ScrollPreviousLine
            ) | AppKey::ScrollPaneDown
                | AppKey::ScrollPaneUp
        )
}

/// Counts presses of `key`, including the one already read, while `waiting` gives more of the same.
/// Also returns the event that ended them, which is still to be handled.
pub fn count_presses(
    key: KeyEvent,
    mut waiting: impl FnMut() -> io::Result<Option<Event>>,
) -> io::Result<(usize, Option<Event>)> {
    let mut presses = 1;
    while presses < MOST_PRESSES {
        match waiting()? {
            Some(Event::Key(next)) if next == key => presses += 1,
            other => return Ok((presses, other)),
        }
    }
    Ok((presses, None))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    use crossterm::event::{KeyCode, KeyModifiers};
    use jk_tui::command_discovery::{BindingContext, Menu};
    use jk_tui::diff_view::DiffAction;
    use ratatui::backend::TestBackend;
    use ratatui::layout::Rect;
    use ratatui::{TerminalOptions, Viewport};

    use super::*;
    use crate::rendering::render_app;
    use crate::state::{AppView, InputMode};
    use crate::test_support::{diff_query, log_app_view_with_changes, real_diff_view};

    fn press(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn count(key: KeyEvent, events: &mut VecDeque<Event>) -> (usize, Option<Event>) {
        count_presses(key, || Ok(events.pop_front())).expect("count")
    }

    #[test]
    fn repeats_are_counted_up_to_the_next_event_which_is_kept() {
        let down = press(KeyCode::Down);
        for next in [
            Event::Key(press(KeyCode::Enter)),
            Event::Key(press(KeyCode::Up)),
            Event::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT)),
            Event::Paste("text".to_owned()),
            Event::Resize(80, 24),
        ] {
            let mut events = VecDeque::from([
                Event::Key(down),
                Event::Key(down),
                next.clone(),
                Event::Key(down),
            ]);
            assert_eq!(count(down, &mut events), (3, Some(next)));
            assert_eq!(events.len(), 1, "what follows is left for later");
        }
        assert_eq!(count(down, &mut VecDeque::new()), (1, None));
    }

    #[test]
    fn a_long_scroll_is_drawn_on_the_way() {
        let down = press(KeyCode::Down);
        let mut events = VecDeque::from(vec![Event::Key(down); MOST_PRESSES]);
        assert_eq!(count(down, &mut events), (MOST_PRESSES, None));
        assert_eq!(events.len(), 1);
    }

    #[test]
    fn only_moving_by_a_row_shares_a_drawing() {
        let mut state = AppState::new(log_app_view_with_changes(["aaa", "bbb"]));
        for code in ['j', 'k', 'J', 'K'].map(KeyCode::Char) {
            assert!(can_share_drawing(&state, press(code)), "{code:?}");
        }
        for code in [
            KeyCode::Enter,
            KeyCode::Esc,
            KeyCode::PageDown,
            KeyCode::Char(' '),
            KeyCode::Char('a'),
            KeyCode::Char('q'),
            KeyCode::Char('p'),
        ] {
            assert!(!can_share_drawing(&state, press(code)), "{code:?}");
        }
        state.modes.push(InputMode::Menu {
            menu: Menu::Act,
            context: BindingContext::Log,
            selected: 0,
        });
        assert!(!can_share_drawing(&state, press(KeyCode::Char('j'))));
    }

    /// Presses a key on a short screen, and returns what it shows in the end.
    fn screen_after(view: AppView, moves: &[LogAction], draws_each: bool) -> String {
        let mut state = AppState::new(view);
        let mut terminal = Terminal::new(TestBackend::new(60, 6)).expect("terminal");
        let mut draw = |state: &mut AppState| {
            terminal
                .draw(|frame| render_app(frame, state))
                .expect("draw");
            terminal.backend().to_string()
        };
        draw(&mut state);
        for run in moves.chunk_by(|a, b| a == b) {
            for action in run {
                match state.views.active_mut() {
                    AppView::Log(view) => drop(view.apply(*action)),
                    AppView::Diff { view, .. } => drop(view.apply(match action {
                        LogAction::Next | LogAction::ScrollNextLine => DiffAction::ScrollNext,
                        _ => DiffAction::ScrollPrevious,
                    })),
                    _ => unreachable!("the views below are logs and diffs"),
                }
                if draws_each {
                    draw(&mut state);
                }
            }
            draw(&mut state);
        }
        draw(&mut state)
    }

    #[test]
    fn a_shared_drawing_ends_on_the_same_screen() {
        use LogAction::{Next, Previous, ScrollNextLine, ScrollPreviousLine};
        let log = || log_app_view_with_changes(["a", "b", "c", "d", "e", "f", "g", "h", "i"]);
        let diff = || AppView::Diff {
            view: real_diff_view("aaa"),
            query: diff_query("aaa"),
        };
        for view in [log, diff as fn() -> AppView] {
            for (down, up) in [(Next, Previous), (ScrollNextLine, ScrollPreviousLine)] {
                for (downs, ups) in [(1, 0), (5, 2), (30, 3), (30, 30)] {
                    let moves = [vec![down; downs], vec![up; ups]].concat();
                    assert_eq!(
                        screen_after(view(), &moves, false),
                        screen_after(view(), &moves, true),
                        "{downs} {down:?}, {ups} {up:?}"
                    );
                }
            }
        }
    }

    #[derive(Clone, Default)]
    struct Written(Rc<RefCell<Vec<u8>>>);

    impl Write for Written {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.borrow_mut().write(bytes)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_frame_is_shown_all_at_once() {
        let written = Written::default();
        let viewport = Viewport::Fixed(Rect::new(0, 0, 10, 2));
        let backend = CrosstermBackend::new(written.clone());
        let mut terminal =
            Terminal::with_options(backend, TerminalOptions { viewport }).expect("terminal");
        draw(&mut terminal, |frame| {
            frame.render_widget("hello", frame.area());
        })
        .expect("draw");
        let bytes = String::from_utf8(written.0.borrow().clone()).expect("text");
        assert!(bytes.starts_with("\u{1b}[?2026h"), "{bytes:?}");
        assert!(bytes.ends_with("\u{1b}[?2026l"), "{bytes:?}");
        assert!(bytes.contains("hello"), "{bytes:?}");
    }
}
