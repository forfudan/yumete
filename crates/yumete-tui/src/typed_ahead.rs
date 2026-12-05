//! Keys the reader typed before the editor was on screen.
//!
//! Two start-up probes ask the terminal a question and read the answer
//! **straight off the descriptor** — `theme::ask_the_terminal` (「你的底色是
//! 什麼」) and `ambiguous::ask_the_terminal_about_width` (「這個字佔幾格」).
//! Reading a descriptor takes whatever is in it, and what is in it at that
//! moment is the terminal's reply *and anything the reader has already typed*.
//!
//! Warning: **That was thrown away, and it is the first four tenths of a second of a
//! session.** `yumete 第三章.md` followed straight away by `iHELLO` left the
//! file untouched and the editor still in Normal mode: measured at 0.0 s, 0.1,
//! 0.2 and 0.3 (gone) against 0.4 (kept). The comment above the probe claimed
//! the opposite — 「the reply is read straight off the descriptor rather than
//! through the event reader, so nothing the reader types can be eaten by it」 —
//! and reading the descriptor is exactly how it was eaten.
//!
//! So the probes hand the bytes that were **not** part of the reply to
//! [`keep`], and the front end plays them back through the same door `--keys`
//! uses before it enters the loop.
//!
//! # What is kept, and what is not
//!
//! Only what a person types: printable characters, `Tab`, `Enter`. **An `\x1b`
//! ends the batch** — everything from it on is dropped. A terminal answers
//! with escape sequences, and a session that replayed one as keystrokes would
//! be worse than the bug: `\x1b[2;3R` is `Esc [ 2 ; 3 R`, and `R` in Normal
//! mode opens a replace. Losing a typed `Esc` costs nothing; guessing at one
//! costs the manuscript.

use std::sync::Mutex;

static PENDING: Mutex<Vec<char>> = Mutex::new(Vec::new());

/// Keep the part of `seen` that lies outside `reply`, as far as it is plainly
/// something a person typed.
///
/// `reply` is the byte range the probe recognised as the terminal's answer;
/// pass an empty range when nothing was recognised, and the whole buffer is
/// considered — a probe that timed out was very likely reading a person.
pub fn keep(seen: &[u8], reply: std::ops::Range<usize>) {
    let mut typed: Vec<u8> = Vec::new();
    typed.extend_from_slice(&seen[..reply.start.min(seen.len())]);
    if reply.end < seen.len() {
        typed.extend_from_slice(&seen[reply.end..]);
    }
    let chars = readable(&typed);
    if chars.is_empty() {
        return;
    }
    if let Ok(mut pending) = PENDING.lock() {
        pending.extend(chars);
    }
}

/// Write `query` to the terminal and read its reply straight off the
/// descriptor, handing every byte that was not the reply to [`keep`].
///
/// `answer` looks at everything read so far and, once it recognises a whole
/// reply, returns what it means and the byte range the reply took up. The
/// terminal gets 120 ms; a silent one, a closed descriptor, or 256 bytes with
/// no answer among them is `None`, and everything read is taken to be typing.
/// `after` is written once the question is over, answered or not, while the
/// terminal is still in raw mode. `None` straight away if stdin or stdout is
/// not a terminal.
///
/// Warning: **還原原來那個狀態，不是無條件關掉**。`enable_raw_mode()` 開、結束
/// `disable_raw_mode()` 關只在啓動時對（那會兒編輯器還沒進 raw mode），而這一支
/// **在循環跑起來之後還會被叫**：`settings.rs` 的「每一項設定，推一遍」在
/// `ambiguous_width = auto`／`theme mode = auto` 底下就走到這裏——無條件關的話，
/// `:settings` 裏改一項再 `:w`，探針問完就把正在用的 raw mode 關了。症狀是
/// **終端開始回顯，而 Kitty 鍵盤協議那一層還挂着**，於是每一鍵顯示成 `^[[104u`、鼠標點擊顯示成一
/// 串報告，看着像輸入法壞了。`enable_raw_mode` 不計數，所以配對只能靠自己先問一句。
#[cfg(unix)]
pub(crate) fn ask<T>(
    query: &[u8],
    after: &[u8],
    answer: impl Fn(&[u8]) -> Option<(T, std::ops::Range<usize>)>,
) -> Option<T> {
    use std::io::{IsTerminal, Read, Write};
    use std::os::fd::AsRawFd;
    use std::time::{Duration, Instant};

    let mut out = std::io::stdout();
    if !out.is_terminal() || !std::io::stdin().is_terminal() {
        return None;
    }
    // Raw, or the terminal echoes the reply onto the screen and hands it over a
    // line at a time — which is to say, never.
    let was_raw = ratatui::crossterm::terminal::is_raw_mode_enabled().unwrap_or(false);
    let raw = was_raw || ratatui::crossterm::terminal::enable_raw_mode().is_ok();
    let answered = (|| {
        out.write_all(query).ok()?;
        out.flush().ok()?;
        let deadline = Instant::now() + Duration::from_millis(120);
        let fd = std::io::stdin().as_raw_fd();
        let mut reply = Vec::new();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                // Nothing came that was an answer, so all of it was a person.
                keep(&reply, 0..0);
                return None;
            }
            let mut watch = libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: one initialised `pollfd` describing a descriptor this
            // process owns, and a timeout in milliseconds.
            if unsafe { libc::poll(&mut watch, 1, left.as_millis() as libc::c_int) } <= 0 {
                // Warning: **The common path, and the one that drops keystrokes.**
                // A terminal that does not answer times out here, and
                // everything read on the way — which is the reader typing —
                // would be thrown away with the buffer.
                keep(&reply, 0..0);
                return None;
            }
            let mut chunk = [0u8; 64];
            match std::io::stdin().read(&mut chunk) {
                Ok(0) | Err(_) => {
                    keep(&reply, 0..0);
                    return None;
                }
                Ok(n) => reply.extend_from_slice(&chunk[..n]),
            }
            if let Some((value, span)) = answer(&reply) {
                keep(&reply, span);
                return Some(value);
            }
            // A terminal that is answering something else entirely.
            if reply.len() > 256 {
                keep(&reply, 0..0);
                return None;
            }
        }
    })();
    if !after.is_empty() {
        let _ = out.write_all(after);
        let _ = out.flush();
    }
    if raw && !was_raw {
        let _ = ratatui::crossterm::terminal::disable_raw_mode();
    }
    answered
}

/// Everything kept so far, and the buffer is empty afterwards.
pub fn take() -> Vec<char> {
    match PENDING.lock() {
        Ok(mut pending) => std::mem::take(&mut *pending),
        Err(_) => Vec::new(),
    }
}

/// The leading run of `bytes` that reads as typing, as characters.
///
/// Stops at the first `\x1b` — see the module note — and at any other control
/// byte apart from `\t` and the two newlines. Invalid UTF-8 stops it too: a
/// half-arrived multibyte character is not a keystroke yet.
fn readable(bytes: &[u8]) -> Vec<char> {
    let text = match std::str::from_utf8(bytes) {
        Ok(text) => text,
        // Up to the bad byte, which is where a partially read character sits.
        Err(err) => std::str::from_utf8(&bytes[..err.valid_up_to()]).unwrap_or(""),
    };
    text.chars()
        .take_while(|&c| c == '\t' || c == '\r' || c == '\n' || !c.is_control())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::readable;

    #[test]
    fn what_a_person_typed_is_kept_and_what_a_terminal_said_is_not() {
        assert_eq!(readable(b"iHELLO"), "iHELLO".chars().collect::<Vec<_>>());
        assert_eq!(readable("i那年冬天".as_bytes()).len(), 5);
        assert_eq!(readable(b":w\r"), vec![':', 'w', '\r']);
        // **The batch ends at the first escape.** Replaying `\x1b[2;3R` as
        // keys would press `R` in Normal mode, which opens a replace.
        assert_eq!(readable(b"ab\x1b[2;3R"), vec!['a', 'b']);
        assert_eq!(
            readable(b"\x1b]11;rgb:1c1c/1c1c/1c1c\x1b\\"),
            Vec::<char>::new()
        );
        // A character that has only half arrived is not a keystroke yet.
        assert_eq!(readable(&[b'a', 0xE4, 0xB8]), vec!['a']);
    }
}
