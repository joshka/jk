//! The terminal that jk draws on and reads input from while it runs.

use std::sync::{Arc, Mutex, PoisonError};
use std::{io, thread};

use color_eyre::config::PanicHook;
use uncurses::event::{Event, Key, KeyCode, KeyModifiers};
use uncurses_ratatui::{DefaultTerminal, KittyKeyboardFlags, UncursesBackend};

/// Puts the terminal on standard input and output in raw mode and on the alternate screen. It asks
/// the terminal to mark pasted text, and a terminal with the Kitty keyboard protocol to tell
/// Shift-Enter and repeats from a new Enter press. The backend gives the terminal back when it is
/// restored or dropped.
pub fn start() -> io::Result<DefaultTerminal> {
    let mut backend = UncursesBackend::stdio()?;
    backend.init()?;
    backend.enter_alt_screen()?;
    backend.enable_bracketed_paste()?;
    // Enter stays a legacy carriage return unless the terminal reports every key.
    backend.set_kitty_keyboard(Some(
        KittyKeyboardFlags::DISAMBIGUATE_ESCAPE_CODES
            | KittyKeyboardFlags::REPORT_EVENT_TYPES
            | KittyKeyboardFlags::REPORT_ALL_KEYS_AS_ESCAPE
            | KittyKeyboardFlags::REPORT_ASSOCIATED_TEXT,
    ))?;
    ratatui::Terminal::new(backend)
}

/// Holds back the report of a panic on this thread until it is dropped. On the alternate screen a
/// report would disappear, so it waits until unwinding drops the backend, which gives the terminal
/// back. A panic on another thread is reported at once, and the UI keeps going.
pub struct PanicReports(Arc<Mutex<Option<String>>>);

impl PanicReports {
    pub fn hold(hook: PanicHook) -> Self {
        let held = Arc::new(Mutex::new(None));
        let slot = Arc::clone(&held);
        let owner = thread::current().id();
        std::panic::set_hook(Box::new(move |info| {
            let report = hook.panic_report(info).to_string();
            if thread::current().id() == owner {
                *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(report);
            } else {
                eprintln!("{report}");
            }
        }));
        Self(held)
    }
}

impl Drop for PanicReports {
    fn drop(&mut self) {
        if let Some(report) = self.0.lock().unwrap_or_else(PoisonError::into_inner).take() {
            eprintln!("{report}");
        }
    }
}

/// The key that screens act on, if `event` is one.
///
/// Two quick presses of Escape arrive as one `ESC ESC`, which uncurses reads as `Alt-Escape`. jk
/// reads it as a plain Escape.
pub fn screen_key(event: Event) -> Option<Key> {
    let Event::KeyPress(mut key) = event else {
        return None;
    };
    if key.code == KeyCode::Escape {
        key.modifiers.remove(KeyModifiers::ALT);
    }
    Some(key)
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::Write;
    use std::time::Duration;

    use uncurses::event::EventSource;

    use super::*;
    use crate::test_support::key;

    #[test]
    fn two_quick_escapes_read_as_one_plain_escape() {
        let (reader, mut writer) = std::io::pipe().expect("pipe");
        writer.write_all(b"\x1b\x1b").expect("write");
        let mut source = EventSource::new(reader).expect("event source");
        let mut keys = Vec::new();
        while let Some(event) = source
            .read_timeout(Duration::from_millis(200))
            .expect("read")
        {
            keys.extend(screen_key(event));
        }
        assert_eq!(keys, [key("esc")]);
    }
}
