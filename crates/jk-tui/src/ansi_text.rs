//! ANSI text helpers used when rendered terminal output must be inspected.
//!
//! The TUI normally preserves `jj` output as terminal-styled text. These helpers are for narrow
//! cases where state logic needs to reason about visible characters without carrying terminal
//! escape sequences into graph checks.

/// Removes CSI-style ANSI escape sequences from terminal text.
#[must_use]
pub fn strip_ansi(text: &str) -> String {
    let mut stripped = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch != '\u{1b}' {
            stripped.push(ch);
            continue;
        }

        if chars.next_if_eq(&'[').is_none() {
            continue;
        }

        for code in chars.by_ref() {
            if ('@'..='~').contains(&code) {
                break;
            }
        }
    }

    stripped
}

/// Text to compare in any case, with every character at the byte it was at.
///
/// A character keeps its case if its lowercase has another length, so a place found in the result
/// is the same place in the text.
#[must_use]
pub fn fold_case(text: &str) -> String {
    text.chars()
        .map(|character| {
            let mut lower = character.to_lowercase();
            match (lower.next(), lower.next()) {
                (Some(lower), None) if lower.len_utf8() == character.len_utf8() => lower,
                _ => character,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folding_case_keeps_every_place() {
        assert_eq!(fold_case("Parser É ß"), "parser é ß");
        // Lowercase would be a byte longer or shorter.
        for kept in ["İ", "\u{212a}"] {
            assert_eq!(fold_case(kept), kept);
        }
    }
}
