//! Asks the terminal for its 16 ANSI colors, so jk's surfaces can use the user's own hues.

use std::time::Duration;

type Palette = [(u8, u8, u8); 16];

/// Reads the palette, or nothing when the terminal doesn't report all of it.
///
/// Call before anything else reads input. The last part of the query is one every terminal answers,
/// so a terminal without this feature costs no wait. The terminal goes back to the mode it had
/// before the query, so a caller that already made it raw keeps it raw.
#[cfg(unix)]
pub fn query(timeout: Duration) -> Option<Palette> {
    use std::fmt::Write as _;
    use std::io::Write as _;

    let mut request = String::new();
    for index in 0..16 {
        let _ = write!(request, "\x1b]4;{index};?\x07");
    }
    request.push_str("\x1b[c");
    let mut terminal = uncurses::terminal::Terminal::stdio();
    terminal.make_raw().ok()?;
    let mut out = std::io::stdout();
    let sent = out
        .write_all(request.as_bytes())
        .and_then(|()| out.flush())
        .is_ok();
    let reply = if sent {
        read_reply(timeout)
    } else {
        Vec::new()
    };
    let _ = terminal.restore();
    parse(&String::from_utf8_lossy(&reply))
}

#[cfg(not(unix))]
pub fn query(_timeout: Duration) -> Option<Palette> {
    None
}

/// Reads up to the end of the reply to the query's last part, `ESC [ ? … c`.
#[cfg(unix)]
fn read_reply(timeout: Duration) -> Vec<u8> {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};

    let stdin = std::io::stdin();
    let deadline = std::time::Instant::now() + timeout;
    let mut reply = Vec::new();
    let mut byte = [0; 1];
    loop {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        let Ok(left) = Timespec::try_from(left) else {
            return reply;
        };
        let mut fds = [PollFd::new(&stdin, PollFlags::IN)];
        if !matches!(poll(&mut fds, Some(&left)), Ok(1..)) {
            return reply;
        }
        // One byte at a time, so typing after the reply is left for the app.
        if !matches!(rustix::io::read(&stdin, &mut byte), Ok(1)) {
            return reply;
        }
        reply.push(byte[0]);
        if byte[0] == b'c'
            && reply
                .iter()
                .rposition(|b| *b == 0x1b)
                .is_some_and(|start| reply[start..].starts_with(b"\x1b[?"))
        {
            return reply;
        }
    }
}

fn parse(reply: &str) -> Option<Palette> {
    let mut colors = [None; 16];
    for part in reply.split("\x1b]4;").skip(1) {
        let (index, rest) = part.split_once(";rgb:")?;
        let value = rest.split(['\x07', '\x1b']).next()?;
        let mut channels = value.split('/').map(|channel| {
            // The first two of up to four hex digits are the high byte.
            u8::from_str_radix(channel.get(..2)?, 16).ok()
        });
        let color = (channels.next()??, channels.next()??, channels.next()??);
        *colors.get_mut(index.parse::<usize>().ok()?)? = Some(color);
    }
    let mut palette = [(0, 0, 0); 16];
    for (slot, color) in palette.iter_mut().zip(colors) {
        *slot = color?;
    }
    Some(palette)
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;

    use super::*;

    #[test]
    fn reads_a_whole_palette_and_rejects_a_partial_one() {
        let mut reply = String::new();
        for index in 0..16 {
            let _ = write!(reply, "\x1b]4;{index};rgb:{index:02x}00/7f7f/d4d4\x1b\\");
        }
        reply.push_str("\x1b[?62;22c");
        assert_eq!(parse(&reply).expect("palette")[4], (4, 127, 212));
        assert_eq!(parse("\x1b]4;0;rgb:0000/0000/0000\x07\x1b[?62c"), None);
        assert_eq!(parse("\x1b[?62c"), None);
    }
}
