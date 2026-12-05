//! Asking the terminal how wide an ambiguous character is.
//!
//! **This is the asker, not the authority** (#349). What a character measures
//! is [`yumete_cjk::width`](../../yumete_cjk/width/index.html)'s to say, and
//! everything that lays out or draws a line asks it; this module runs once at
//! start-up and tells it the one thing only the terminal knows.
//!
//! East-Asian **Ambiguous** characters — `—` `…` `“” ‘’` `·` `※` `▓` — are one
//! cell in a Latin font and two in a CJK one, and Annex #11 says the
//! environment decides. Every width question in the editor asks one global
//! ([`yumete_cjk::set_ambiguous_wide`]), so getting it wrong does not misplace
//! one character: it shifts the caret, the ground, the wrap and the click map
//! by one cell for **every one of them on the line**, and a Chinese paragraph
//! has dozens.
//!
//! A config answer, wide by default, would leave a writer whose terminal draws them narrow no way to
//! know that was the setting that had the cursor sitting two cells past the character it was on. So
//! the terminal is asked instead — it is the only thing that knows, and it can be asked in a tenth
//! of a second: print one ambiguous character, ask where the cursor ended up (CPR, `\x1b[6n`), and
//! count.

/// The character the question is asked with.
///
/// `—` (U+2014 EM DASH) rather than a box-drawing character or a quote mark:
/// it is the one that appears in every chapter of Chinese prose, so it is the
/// one whose width the writer will actually notice being wrong, and a font
/// that draws it wide draws the rest of the ambiguous block wide too.
const ASK_WITH: &str = "—";

/// **Whether the terminal draws an ambiguous character in two cells**,
/// asked once a run and remembered.
///
/// The probe writes on the screen behind the frame's back: a `—` where the
/// cursor stands, then a wiped row in the terminal's own colour. At start-up
/// that is a scratch line; asked again while the page is up — every `:w` on
/// the settings panel and every `:reload-config` re-applies the settings — it
/// left a dark band across the row the cursor was on, which the next frame
/// did not repaint because as far as it knew nothing there had changed. The
/// font does not change within a run, so the first answer stands.
pub fn ask_the_terminal_about_width() -> Option<bool> {
    static ANSWER: std::sync::OnceLock<Option<bool>> = std::sync::OnceLock::new();
    *ANSWER.get_or_init(probe)
}

/// Ask the terminal whether an ambiguous character takes two cells.
///
/// `None` if there is nothing to ask (not a terminal) or it does not answer.
/// The reply is read straight off the descriptor rather than through the event
/// reader, the way the background is asked in [`crate::theme::ask_the_terminal`]
/// — nothing the writer types can be eaten by it, and a silent terminal costs a
/// tenth of a second at start-up.
///
/// The row is left as it was found: the probe writes at the start of the
/// current line and erases it afterwards. It has to run **before** the
/// alternate screen is entered, while that line is still scratch.
#[cfg(unix)]
fn probe() -> Option<bool> {
    // Column 1, a clean line, the character, and then: where are you?
    let query = [b"\r\x1b[2K", ASK_WITH.as_bytes(), b"\x1b[6n"].concat();
    // Whatever happened, take the line back: a probe that leaves its own `—`
    // on the screen is a probe the writer can see.
    crate::typed_ahead::ask(&query, b"\r\x1b[2K", |reply| {
        cursor_moved_two(reply).map(|wide| (wide, cpr_span(reply)))
    })
}

/// The same question on Windows, asked of the console rather than of a reply.
///
/// The console API answers where the cursor is (`GetConsoleScreenBufferInfo`,
/// which is what crossterm's `position()` calls there), so there is no escape
/// sequence to write, no raw mode to enter, and no reply that could arrive
/// late or not at all. Print the character at the start of the line, ask, and
/// erase what was printed.
#[cfg(windows)]
fn probe() -> Option<bool> {
    use std::io::{IsTerminal, Write};

    let mut out = std::io::stdout();
    if !out.is_terminal() {
        return None;
    }
    write!(out, "\r{ASK_WITH}").ok()?;
    out.flush().ok()?;
    let (column, _) = ratatui::crossterm::cursor::position().ok()?;
    // Put the line back the way it was found — this runs before the alternate
    // screen, on a line the reader can still see.
    write!(out, "\r\x1b[K").ok()?;
    let _ = out.flush();
    // Printed in column 0, so the cursor lands in column 1 for one cell and
    // column 2 for two. Anything else is no answer rather than a guess.
    match column {
        1 => Some(false),
        2 => Some(true),
        _ => None,
    }
}

#[cfg(not(any(unix, windows)))]
fn probe() -> Option<bool> {
    None
}

/// Read `\x1b[row;colR` out of a terminal's reply: is the cursor in column 3?
///
/// The character was printed in column 1, so the cursor lands in column 2 if it
/// took one cell and column 3 if it took two. Anything else — a terminal that
/// wrapped, or answered about a different row — is no answer at all rather than
/// a guess, because a guess here shifts every line on the page.
#[cfg(unix)]
/// Where the `\x1b[row;colR` answer sits inside everything that was read.
///
/// Everything outside it was typed by a person — see [`crate::typed_ahead`].
fn cpr_span(reply: &[u8]) -> std::ops::Range<usize> {
    let Some(end) = reply.iter().position(|&b| b == b'R') else {
        return 0..0;
    };
    let start = reply[..end]
        .windows(2)
        .rposition(|w| w == b"\x1b[")
        .unwrap_or(0);
    start..end + 1
}

#[cfg(unix)]
fn cursor_moved_two(reply: &[u8]) -> Option<bool> {
    let text = std::str::from_utf8(reply).ok()?;
    let rest = text.split(';').nth(1)?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    // Not finished arriving: the column may still be growing a digit.
    if digits.is_empty() || !rest[digits.len()..].starts_with('R') {
        return None;
    }
    match digits.parse::<usize>().ok()? {
        2 => Some(false),
        3 => Some(true),
        _ => None,
    }
}

#[cfg(all(test, unix))]
mod span_tests {
    use super::cpr_span;

    /// What is left when the cursor report is cut out is what a person typed.
    #[test]
    fn the_report_is_cut_out_and_the_typing_is_not() {
        let mixed = b"i\x1b[1;3RHELLO";
        let span = cpr_span(mixed);
        assert_eq!(&mixed[..span.start], b"i");
        assert_eq!(&mixed[span.end..], b"HELLO");
        assert_eq!(cpr_span(b"iHELLO"), 0..0);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::cursor_moved_two;

    #[test]
    fn a_cursor_in_column_two_means_one_cell() {
        assert_eq!(cursor_moved_two(b"\x1b[1;2R"), Some(false));
        assert_eq!(cursor_moved_two(b"\x1b[24;2R"), Some(false));
    }

    #[test]
    fn a_cursor_in_column_three_means_two_cells() {
        assert_eq!(cursor_moved_two(b"\x1b[1;3R"), Some(true));
    }

    #[test]
    fn half_a_reply_is_not_an_answer() {
        // The column is still arriving: `2` here is the first digit of `24`,
        // and answering now would say narrow about a terminal that wrapped.
        assert_eq!(cursor_moved_two(b"\x1b[1;2"), None);
        assert_eq!(cursor_moved_two(b"\x1b[1;"), None);
        assert_eq!(cursor_moved_two(b""), None);
    }

    #[test]
    fn a_cursor_anywhere_else_is_no_answer() {
        // Column 1 (the terminal wrapped, or drew nothing), or column 24 (it is
        // answering about something else entirely).
        assert_eq!(cursor_moved_two(b"\x1b[1;1R"), None);
        assert_eq!(cursor_moved_two(b"\x1b[1;24R"), None);
    }
}
