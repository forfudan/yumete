//! `ye -` and `ye --pager`: text from standard input, and a viewer for it.
//!
//! `ye -` reads standard input to its end and opens it as one nameless
//! buffer, as `vim -` does. `--pager` is a read-only viewer for what a
//! program pipes in (`GIT_PAGER`, `MANPAGER`) or for the files named: the
//! input's own colours and man's overstrikes are taken out, and the text is
//! drawn the way the editor draws any text.

use std::io::{self, Read, Write};

/// What the command line asks of standard input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    /// Neither `-` nor `--pager`: the editor as it always opens.
    Editor,
    /// Read standard input to its end and open it.
    Stdin,
    /// `--pager` on the files named, read-only.
    Files,
    /// `--pager` writing to something that is not a terminal: standard input
    /// goes through unchanged, as `less` passes it on.
    PassStdin,
    /// The same for the files named.
    PassFiles,
    /// Not something that can be done; the lines say why.
    Refuse(&'static [&'static str]),
}

/// Decide what to do with `-`, `--pager`, whether files were named, whether
/// standard input is a terminal, and whether a frame will be drawn (standard
/// output is a terminal, or `--shot`).
pub fn plan(dash: bool, pager: bool, files: bool, stdin_is_terminal: bool, drawing: bool) -> Plan {
    if !dash && !pager {
        return Plan::Editor;
    }
    if dash && files {
        return Plan::Refuse(&["yumete: '-' reads standard input, so it takes no files beside it"]);
    }
    if pager && files {
        return match drawing {
            true => Plan::Files,
            false => Plan::PassFiles,
        };
    }
    // A terminal on standard input means nothing is piped in, and reading it
    // would wait for the reader to type an end of file they do not know of.
    if stdin_is_terminal {
        return match pager {
            true => Plan::Refuse(&[
                "yumete: --pager reads standard input or the files named, and there is neither",
                "try: COMMAND | ye --pager, or ye --pager FILE",
            ]),
            false => Plan::Refuse(&[
                "yumete: '-' reads standard input, and nothing is piped in",
                "try: COMMAND | ye -",
            ]),
        };
    }
    match (pager, drawing) {
        (true, false) => Plan::PassStdin,
        _ => Plan::Stdin,
    }
}

/// All of standard input, to its end.
pub fn read_stdin() -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    io::stdin().lock().read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Standard input copied to standard output unchanged. A reader that closes
/// the pipe early is not an error.
pub fn pass_stdin() -> io::Result<()> {
    quiet_on_a_closed_pipe(io::copy(&mut io::stdin().lock(), &mut io::stdout().lock()).map(|_| ()))
}

/// The files named, one after another, copied to standard output unchanged.
pub fn pass_files(files: &[String]) -> Result<(), (String, io::Error)> {
    let mut out = io::stdout().lock();
    for name in files {
        let mut file = std::fs::File::open(name).map_err(|e| (name.clone(), e))?;
        quiet_on_a_closed_pipe(io::copy(&mut file, &mut out).map(|_| ())).map_err(|e| (name.clone(), e))?;
    }
    quiet_on_a_closed_pipe(out.flush()).map_err(|e| (String::new(), e))
}

fn quiet_on_a_closed_pipe(done: io::Result<()>) -> io::Result<()> {
    match done {
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        other => other,
    }
}

/// **Keys come from the terminal once standard input is used up.**
///
/// The descriptor the pipe was on is pointed at the terminal that standard
/// error or standard output is on, as vim does after `vim -` (`dup(2)`): the
/// key reader and the start-up questions to the terminal (its background,
/// the width of `—`) read standard input. The device is opened by its own
/// name rather than as `/dev/tty`, which macOS's kqueue cannot watch. With
/// no terminal at either, nothing changes.
#[cfg(unix)]
pub fn take_keys_from_the_terminal() {
    use std::os::fd::AsRawFd;
    for fd in [libc::STDERR_FILENO, libc::STDOUT_FILENO] {
        let mut name = [0 as libc::c_char; 256];
        // SAFETY: `isatty` and `ttyname_r` on descriptors this process holds,
        // the latter writing at most `name.len()` bytes into `name`.
        let found = unsafe { libc::isatty(fd) == 1 && libc::ttyname_r(fd, name.as_mut_ptr(), name.len()) == 0 };
        if !found {
            continue;
        }
        // SAFETY: `ttyname_r` succeeded, so `name` holds a NUL-terminated path.
        let path = unsafe { std::ffi::CStr::from_ptr(name.as_ptr()) };
        let Ok(path) = path.to_str() else { continue };
        if let Ok(terminal) = std::fs::OpenOptions::new().read(true).write(true).open(path) {
            // SAFETY: both descriptors are open; `dup2` closes the pipe on 0.
            unsafe { libc::dup2(terminal.as_raw_fd(), libc::STDIN_FILENO) };
            return;
        }
    }
}

/// On Windows the key reader opens the console itself (`CONIN$`), whatever
/// standard input is.
#[cfg(not(unix))]
pub fn take_keys_from_the_terminal() {}

/// **The text without the terminal's markup**: escape sequences (SGR
/// colours, the other CSI sequences, OSC such as hyperlinks, and the string
/// and two-character ones) and backspace overstrikes, man's way of writing
/// bold (`c\bc`) and underline (`_\bc`). What is left is drawn in the editor's
/// own colours.
pub fn strip(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => match chars.next() {
                Some('[') => skip_csi(&mut chars),
                Some(']' | 'P' | 'X' | '^' | '_') => skip_string(&mut chars),
                // `ESC ( B` and the like: intermediates, then one final.
                Some(' '..='/') => {
                    while chars.next_if(|c| matches!(c, ' '..='/')).is_some() {}
                    chars.next();
                }
                // Any other two-character sequence, or a lone ESC at the end.
                _ => {}
            },
            '\u{9b}' => skip_csi(&mut chars),
            '\u{9d}' | '\u{90}' | '\u{98}' | '\u{9e}' | '\u{9f}' => skip_string(&mut chars),
            '\x08' => {
                // A run of backspaces is one overstrike: a wide character
                // is backed over by as many as it is wide.
                while chars.next_if_eq(&'\x08').is_some() {}
                let prev = match out.chars().next_back() {
                    Some(prev) if prev != '\n' => prev,
                    _ => continue,
                };
                // `c\b_` underlines too, the other way round: keep the `c`.
                if chars.peek() == Some(&'_') && prev != '_' {
                    chars.next();
                    continue;
                }
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

/// Past the parameters, intermediates and final byte of a CSI sequence.
fn skip_csi(chars: &mut std::iter::Peekable<std::str::Chars>) {
    for c in chars.by_ref() {
        if matches!(c, '@'..='~') {
            return;
        }
        if !matches!(c, ' '..='?') {
            // Not a CSI byte: the sequence was cut short; drop what was read.
            return;
        }
    }
}

/// Past an OSC, DCS, SOS, PM or APC string, to BEL or the string terminator.
fn skip_string(chars: &mut std::iter::Peekable<std::str::Chars>) {
    while let Some(c) = chars.next() {
        match c {
            '\x07' | '\u{9c}' => return,
            '\x1b' if chars.peek() == Some(&'\\') => {
                chars.next();
                return;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_and_links_are_taken_out() {
        assert_eq!(strip("a\x1b[31mred\x1b[0m b"), "ared b");
        assert_eq!(strip("\x1b[1;38;5;208mx\x1b[m"), "x");
        assert_eq!(strip("\x1b[2K\x1b[10;3Hthere"), "there");
        assert_eq!(strip("\x1b]8;;https://example.org\x1b\\link\x1b]8;;\x1b\\ text"), "link text");
        assert_eq!(strip("\x1b]0;title\x07after"), "after");
        assert_eq!(strip("\x1b(Bplain\x1b=end"), "plainend");
        assert_eq!(strip("cut\x1b"), "cut");
        assert_eq!(strip("中文\x1b[32m綠\x1b[0m"), "中文綠");
    }

    #[test]
    fn overstrikes_leave_the_character() {
        assert_eq!(strip("b\x08bo\x08ol\x08ld\x08d"), "bold");
        assert_eq!(strip("_\x08u_\x08n"), "un");
        assert_eq!(strip("u\x08_n\x08_"), "un");
        assert_eq!(strip("中\x08\x08中文"), "中文");
        assert_eq!(strip("__\x08_"), "__");
        assert_eq!(strip("\x08start"), "start");
        assert_eq!(strip("line\n\x08next"), "line\nnext");
        assert_eq!(strip("tabs\tand\r\nlines\n"), "tabs\tand\r\nlines\n");
    }

    #[test]
    fn what_to_do_with_standard_input() {
        // (dash, pager, files, stdin is a terminal, drawing)
        assert_eq!(plan(false, false, false, true, true), Plan::Editor);
        assert_eq!(plan(true, false, false, false, true), Plan::Stdin);
        assert_eq!(plan(true, false, false, false, false), Plan::Stdin, "`ye - | cat` previews it");
        assert!(matches!(plan(true, false, false, true, true), Plan::Refuse(_)), "nothing piped");
        assert!(matches!(plan(true, false, true, false, true), Plan::Refuse(_)), "files beside -");
        assert_eq!(plan(false, true, false, false, true), Plan::Stdin);
        assert_eq!(plan(false, true, false, false, false), Plan::PassStdin);
        assert!(matches!(plan(false, true, false, true, true), Plan::Refuse(_)), "neither");
        assert_eq!(plan(false, true, true, true, true), Plan::Files);
        assert_eq!(plan(false, true, true, false, true), Plan::Files, "files win over a pipe");
        assert_eq!(plan(false, true, true, true, false), Plan::PassFiles);
        assert_eq!(plan(true, true, false, false, true), Plan::Stdin);
    }
}
