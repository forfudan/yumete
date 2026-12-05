//! `ye -` and `ye --pager`: text from standard input, and a viewer for it.
//!
//! `ye -` reads standard input to its end and opens it as one nameless
//! buffer, as `vim -` does. `--pager` is a read-only viewer for what a
//! program pipes in (`GIT_PAGER`, `MANPAGER`) or for the files named: the
//! input's escape sequences and man's overstrikes are taken out of the text,
//! and the colours and weights they set are drawn over it ([`Reader`]). A
//! pager on the screen opens before its input ends and takes the rest as it
//! arrives ([`stream_stdin`]).

use std::io::{self, Read, Write};

use yumete_core::ink::{Flow, Ink, InkLines, InkRun, Inlet, Shade};

/// What the command line asks of standard input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    /// Neither `-` nor `--pager`: the editor as it always opens.
    Editor,
    /// Neither flag, and standard input is not the terminal: what is piped
    /// into the editor alone is the text to open, as `-` opens it. Empty, it
    /// is nothing, and the editor opens as it always does.
    Piped,
    /// Open standard input: read to its end, or for a pager on the screen,
    /// shown while it arrives ([`stream_stdin`]).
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
/// standard input is a terminal, whether a frame will be drawn (standard
/// output is a terminal, or `--shot`), and whether this run is the editor
/// `alone`: on a terminal, with no file, picture, search, export or import
/// asked of it.
///
/// **Text piped into the editor alone is opened**, as helix and Neovim open
/// it with no flag: with a pipe on standard input the keys cannot come from
/// it. A run that is not the editor alone leaves its standard input unread,
/// since a script's standard input is nobody's text.
pub fn plan(
    dash: bool,
    pager: bool,
    files: bool,
    stdin_is_terminal: bool,
    drawing: bool,
    alone: bool,
) -> Plan {
    if !dash && !pager {
        return match alone && !stdin_is_terminal {
            true => Plan::Piped,
            false => Plan::Editor,
        };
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

/// **How much of a pager's input is kept**: past this much, reading stops
/// and the command writing it is left to its broken pipe, so `yes | ye
/// --pager` opens, scrolls and quits like any other.
pub const KEEP: usize = 32 * 1024 * 1024;

/// How much is read from the pipe at a time.
const READ: usize = 64 * 1024;

/// A line longer than this is handed over in pieces without waiting for its
/// end.
const LONGEST_WAIT: usize = 1024 * 1024;

/// **Standard input read on a thread of its own**, while the pager is
/// already on the screen ([`stream_stdin`]).
pub struct Stream {
    pub heard: std::sync::mpsc::Receiver<Flow>,
    pub inlet: std::sync::Arc<Inlet>,
}

/// What [`Stream::gather`] found before the screen opens.
pub struct Gathered {
    pub text: String,
    pub ink: InkLines,
    /// Whether the input has ended already, so nothing is left to stream.
    pub ended: bool,
}

impl Stream {
    /// **The start of the input**, to open the screen on: what arrives
    /// within `wait`, or up to `most` bytes of it, or all of it if it ends
    /// sooner. A command that is done in that time is shown exactly as a
    /// whole read would show it; one that is slower opens on what it has
    /// said so far, or on nothing.
    pub fn gather(&self, wait: std::time::Duration, most: usize) -> Gathered {
        let deadline = std::time::Instant::now() + wait;
        let mut got = Gathered {
            text: String::new(),
            ink: Vec::new(),
            ended: false,
        };
        while got.text.len() < most {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            match self.heard.recv_timeout(left) {
                Ok(Flow::Text(text, ink)) => {
                    got.text.push_str(&text);
                    got.ink.extend(ink);
                }
                Ok(Flow::End { .. }) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    got.ended = true;
                    break;
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
            }
        }
        // Two pieces may each hold a part of one line.
        let mut held = yumete_core::ink::HeldInk::default();
        held.extend(std::mem::take(&mut got.ink));
        got.ink = held.lines;
        got
    }
}

/// **Start reading standard input on a thread**, to be shown as it arrives.
///
/// The pipe is taken onto a descriptor of its own first, so that
/// [`take_keys_from_the_terminal`] can then put the terminal on standard
/// input for the keys. The thread reads it in [`Reader`] pieces cut after a
/// newline, sends each as it is read and rings [`Stream::inlet`]; the
/// channel is bounded, so a command faster than the screen waits for it
/// rather than filling memory. It stops at [`KEEP`].
pub fn stream_stdin() -> io::Result<Stream> {
    let pipe = the_pipe()?;
    let (send, heard) = std::sync::mpsc::sync_channel(64);
    let inlet = std::sync::Arc::new(Inlet::default());
    let ring = inlet.clone();
    std::thread::spawn(move || read_into(pipe, send, &ring, KEEP));
    Ok(Stream { heard, inlet })
}

/// Standard input on a descriptor of its own.
#[cfg(unix)]
fn the_pipe() -> io::Result<Box<dyn Read + Send>> {
    use std::os::fd::FromRawFd;
    // Closed on exec, so a program run from the pager (`:!`) does not hold
    // the pipe open after the pager has let it go.
    // SAFETY: duplicating a descriptor this process holds; the new one is
    // owned by the `File` alone.
    let fd = unsafe { libc::fcntl(libc::STDIN_FILENO, libc::F_DUPFD_CLOEXEC, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` was just opened and nothing else holds it.
    Ok(Box::new(unsafe { std::fs::File::from_raw_fd(fd) }))
}

/// On Windows the keys come from the console, and standard input stays the
/// pipe.
#[cfg(not(unix))]
fn the_pipe() -> io::Result<Box<dyn Read + Send>> {
    Ok(Box::new(io::stdin()))
}

/// Read `source` to its end, or to `keep` bytes, into `send` as [`Flow`]s.
fn read_into(
    mut source: impl Read,
    send: std::sync::mpsc::SyncSender<Flow>,
    inlet: &Inlet,
    keep: usize,
) {
    let tell = |flow: Flow| -> bool {
        let sent = send.send(flow).is_ok();
        inlet.ring();
        sent
    };
    let mut reader = Reader::default();
    let mut pending: Vec<u8> = Vec::new();
    let mut buf = vec![0u8; READ];
    let mut kept = 0usize;
    loop {
        let n = match source.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        };
        pending.extend_from_slice(&buf[..n]);
        // A short read is the command pausing: what it has written so far is
        // shown, a line it has not finished included.
        let cut = cut_point(&pending, n < buf.len() || pending.len() >= LONGEST_WAIT);
        if cut == 0 {
            continue;
        }
        let rest = pending.split_off(cut);
        let piece = std::mem::replace(&mut pending, rest);
        kept += piece.len();
        let (text, ink) = reader.read(&String::from_utf8_lossy(&piece));
        if !tell(Flow::Text(text, ink)) {
            return;
        }
        if kept >= keep {
            tell(Flow::End { cut: Some(kept) });
            return;
        }
    }
    if !pending.is_empty() {
        let (text, ink) = reader.read(&String::from_utf8_lossy(&pending));
        if !tell(Flow::Text(text, ink)) {
            return;
        }
    }
    tell(Flow::End { cut: None });
}

/// **Where to cut what has been read**: after its last newline; with none,
/// and when `now`, before an escape sequence that may not be finished and
/// before a character whose bytes have not all come. 0: not yet.
fn cut_point(bytes: &[u8], now: bool) -> usize {
    if let Some(at) = bytes.iter().rposition(|&b| b == b'\n') {
        return at + 1;
    }
    if !now {
        return 0;
    }
    let mut cut = bytes.len();
    let near = cut.saturating_sub(64);
    if let Some(esc) = bytes[near..].iter().rposition(|&b| b == 0x1b) {
        cut = near + esc;
    }
    // The last character's lead byte, and how many bytes it says it has.
    let mut start = cut;
    while start > 0 && cut - start < 3 && bytes[start - 1] & 0xC0 == 0x80 {
        start -= 1;
    }
    if let Some(lead) = start.checked_sub(1).map(|at| bytes[at]) {
        let wants = match lead {
            0xC0..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF7 => 4,
            _ => 1,
        };
        if cut - (start - 1) < wants {
            cut = start - 1;
        }
    }
    cut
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
        quiet_on_a_closed_pipe(io::copy(&mut file, &mut out).map(|_| ()))
            .map_err(|e| (name.clone(), e))?;
    }
    quiet_on_a_closed_pipe(out.flush()).map_err(|e| (String::new(), e))
}

fn quiet_on_a_closed_pipe(done: io::Result<()>) -> io::Result<()> {
    match done {
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        other => other,
    }
}

/// **Text to edit, without the pairs a printer's bold and underline are
/// sent as**: `X`, a backspace and `X` again is `X`, and so is `_`, a
/// backspace and `X`, in either order (`man` writes both into a pipe). A
/// wide character is backed over twice. Each pair says one thing, so nothing
/// written is lost; a backspace that is not in such a pair stays, and so
/// does every other byte: this is a buffer of what came in, not a page of it.
pub fn without_overstrikes(text: &str) -> String {
    let mut out: Vec<char> = Vec::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\x08' {
            out.push(c);
            continue;
        }
        let mut backs = 1;
        while chars.peek() == Some(&'\x08') {
            chars.next();
            backs += 1;
        }
        let over = chars.peek().copied();
        let under = out.last().copied();
        let paired = match (under, over) {
            (Some(under), Some(over)) => {
                // Two backspaces go back over a character two cells wide.
                (backs == 1 || (backs == 2 && !under.is_ascii()))
                    && !under.is_control()
                    && !over.is_control()
                    && (under == over || under == '_' || over == '_')
            }
            _ => false,
        };
        match (paired, under, over) {
            (true, Some(under), Some(over)) => {
                chars.next();
                if under == '_' {
                    out.pop();
                    out.push(over);
                }
            }
            _ => out.extend(std::iter::repeat_n('\x08', backs)),
        }
    }
    out.into_iter().collect()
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
        let found = unsafe {
            libc::isatty(fd) == 1 && libc::ttyname_r(fd, name.as_mut_ptr(), name.len()) == 0
        };
        if !found {
            continue;
        }
        // SAFETY: `ttyname_r` succeeded, so `name` holds a NUL-terminated path.
        let path = unsafe { std::ffi::CStr::from_ptr(name.as_ptr()) };
        let Ok(path) = path.to_str() else { continue };
        if let Ok(terminal) = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
        {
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

/// **The text without the terminal's markup, and what the markup said.**
///
/// Escape sequences come out of the text: SGR colours, the other CSI
/// sequences, OSC such as hyperlinks, and the string and two-character ones.
/// So do backspace overstrikes, man's way of writing bold (`c\bc`) and
/// underline (`_\bc`). What SGR and the overstrikes said is kept as runs over
/// the characters of each line ([`yumete_core::ink`]); the rest is dropped.
///
/// One reader reads one input, in as many pieces as it arrives in: the pen
/// (the colours set and not yet reset) and the place in the current line
/// carry from one piece to the next, so line numbers count from the start of
/// the input. A piece is best cut after a newline; a sequence or an
/// overstrike cut in two is read as two halves.
#[derive(Debug, Default)]
pub struct Reader {
    pen: Ink,
    /// The line being read, counted from the start of the input.
    line: usize,
    /// How many characters of it have been read.
    column: usize,
    /// Its runs not yet handed over.
    runs: Vec<InkRun>,
}

impl Reader {
    /// The text of `piece` and the runs over it.
    pub fn read(&mut self, piece: &str) -> (String, InkLines) {
        let mut out = String::with_capacity(piece.len());
        let mut lines: InkLines = Vec::new();
        let mut chars = piece.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '\x1b' => match chars.next() {
                    Some('[') => self.csi(&mut chars),
                    Some(']' | 'P' | 'X' | '^' | '_') => skip_string(&mut chars),
                    // `ESC ( B` and the like: intermediates, then one final.
                    Some(' '..='/') => {
                        while chars.next_if(|c| matches!(c, ' '..='/')).is_some() {}
                        chars.next();
                    }
                    // Any other two-character sequence, or a lone ESC at the end.
                    _ => {}
                },
                '\u{9b}' => self.csi(&mut chars),
                '\u{9d}' | '\u{90}' | '\u{98}' | '\u{9e}' | '\u{9f}' => skip_string(&mut chars),
                '\x08' => {
                    // A run of backspaces is one overstrike: a wide character
                    // is backed over by as many as it is wide.
                    while chars.next_if_eq(&'\x08').is_some() {}
                    let prev = match out.chars().next_back() {
                        Some(prev) if prev != '\n' => prev,
                        _ => continue,
                    };
                    let Some(&next) = chars.peek() else { continue };
                    if matches!(next, '\n' | '\x1b' | '\x08') {
                        continue;
                    }
                    // What the two strike together: the same character twice
                    // is bold, an underscore with another character is that
                    // character underlined (`_\bc`, or `c\b_` the other way
                    // round), and anything else is the second character.
                    let (keep, strike) = match (prev, next) {
                        _ if next == prev => (prev, Strike::Bold),
                        ('_', c) | (c, '_') => (c, Strike::Underline),
                        (_, c) => (c, Strike::None),
                    };
                    chars.next();
                    out.pop();
                    self.unput();
                    let mut ink = self.pen;
                    match strike {
                        Strike::Bold => ink.bold = true,
                        Strike::Underline => ink.underline = true,
                        Strike::None => {}
                    }
                    out.push(keep);
                    self.put(ink);
                }
                '\n' => {
                    out.push('\n');
                    if !self.runs.is_empty() {
                        lines.push((self.line, std::mem::take(&mut self.runs)));
                    }
                    self.line += 1;
                    self.column = 0;
                }
                c => {
                    out.push(c);
                    self.put(self.pen);
                }
            }
        }
        if !self.runs.is_empty() {
            lines.push((self.line, std::mem::take(&mut self.runs)));
        }
        (out, lines)
    }

    /// One character read, in `ink`.
    fn put(&mut self, ink: Ink) {
        let at = self.column;
        self.column += 1;
        if ink.is_plain() {
            return;
        }
        match self.runs.last_mut() {
            Some(run) if run.ink == ink && run.end == at => run.end += 1,
            _ => self.runs.push(InkRun {
                start: at,
                end: at + 1,
                ink,
            }),
        }
    }

    /// The last character read taken back, for an overstrike.
    fn unput(&mut self) {
        let Some(at) = self.column.checked_sub(1) else {
            return;
        };
        self.column = at;
        if let Some(run) = self.runs.last_mut() {
            if run.end > at {
                run.end = at;
                if run.start >= run.end {
                    self.runs.pop();
                }
            }
        }
    }

    /// A CSI sequence: SGR changes the pen, any other is passed over.
    fn csi(&mut self, chars: &mut std::iter::Peekable<std::str::Chars>) {
        let mut params = String::new();
        for c in chars.by_ref() {
            if c == 'm' {
                self.sgr(&params);
                return;
            }
            if matches!(c, '@'..='~') {
                return;
            }
            if !matches!(c, ' '..='?') {
                // Not a CSI byte: the sequence was cut short; drop what was read.
                return;
            }
            params.push(c);
        }
    }

    /// Select Graphic Rendition: `params` as written between `ESC [` and `m`.
    fn sgr(&mut self, params: &str) {
        // A private or intermediate byte makes it some other sequence.
        if params.contains(|c: char| !matches!(c, '0'..='9' | ';' | ':')) {
            return;
        }
        let codes: Vec<&str> = params.split(';').collect();
        let mut i = 0;
        while i < codes.len() {
            let code = codes[i];
            i += 1;
            // `38:5:n`, `38:2::r:g:b` and `4:3`: the colon form keeps its
            // arguments inside the one parameter.
            if code.contains(':') {
                let parts: Vec<&str> = code.split(':').collect();
                match number(parts[0]) {
                    Some(n @ (38 | 48 | 58)) => self.colour(n, colon_shade(&parts[1..])),
                    Some(4) => self.pen.underline = parts.get(1).and_then(|p| number(p)) != Some(0),
                    _ => {}
                }
                continue;
            }
            let Some(n) = number(code) else { continue };
            match n {
                0 => self.pen = Ink::default(),
                1 => self.pen.bold = true,
                2 => self.pen.dim = true,
                3 => self.pen.italic = true,
                4 | 21 => self.pen.underline = true,
                7 => self.pen.reverse = true,
                22 => {
                    self.pen.bold = false;
                    self.pen.dim = false;
                }
                23 => self.pen.italic = false,
                24 => self.pen.underline = false,
                27 => self.pen.reverse = false,
                30..=37 => self.pen.fg = Some(Shade::Palette((n - 30) as u8)),
                39 => self.pen.fg = None,
                40..=47 => self.pen.bg = Some(Shade::Palette((n - 40) as u8)),
                49 => self.pen.bg = None,
                90..=97 => self.pen.fg = Some(Shade::Palette((n - 90 + 8) as u8)),
                100..=107 => self.pen.bg = Some(Shade::Palette((n - 100 + 8) as u8)),
                38 | 48 | 58 => {
                    // `38;5;n` and `38;2;r;g;b`: the arguments are the next
                    // parameters, and a list cut short ends the sequence.
                    let take = match codes.get(i).and_then(|s| number(s)) {
                        Some(5) => 2,
                        Some(2) => 4,
                        _ => return,
                    };
                    let Some(args) = codes.get(i..i + take) else {
                        return;
                    };
                    i += take;
                    self.colour(n, semicolon_shade(args));
                }
                _ => {}
            }
        }
    }

    /// `38` sets the ink, `48` the paper; `58`, the underline's own colour,
    /// is read and not drawn.
    fn colour(&mut self, which: u16, shade: Option<Shade>) {
        let Some(shade) = shade else { return };
        match which {
            38 => self.pen.fg = Some(shade),
            48 => self.pen.bg = Some(shade),
            _ => {}
        }
    }
}

/// What an overstrike adds to the character it leaves.
enum Strike {
    None,
    Bold,
    Underline,
}

/// An SGR parameter; an empty one is 0.
fn number(s: &str) -> Option<u16> {
    match s {
        "" => Some(0),
        s => s.parse().ok(),
    }
}

/// `5;n` or `2;r;g;b`, the arguments of a `38` or `48`. A value past 255 is
/// no colour.
fn semicolon_shade(args: &[&str]) -> Option<Shade> {
    let byte = |s: &str| -> Option<u8> { number(s).and_then(|n| u8::try_from(n).ok()) };
    match args {
        ["5", n] => byte(n).map(Shade::Palette),
        ["2", r, g, b] => Some(Shade::Rgb(byte(r)?, byte(g)?, byte(b)?)),
        _ => None,
    }
}

/// The same in the colon form: `5:n`, `2:r:g:b`, or `2:space:r:g:b`, with
/// the colour space ITU T.416 puts first and terminals leave empty.
fn colon_shade(args: &[&str]) -> Option<Shade> {
    match args {
        ["5", n] => semicolon_shade(&["5", n]),
        ["2", r, g, b] | ["2", _, r, g, b, ..] => semicolon_shade(&["2", r, g, b]),
        _ => None,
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

    fn strip(text: &str) -> String {
        Reader::default().read(text).0
    }

    /// The runs of `text`'s first line, as `(start, end, ink)`.
    fn runs(text: &str) -> Vec<(usize, usize, Ink)> {
        let (_, lines) = Reader::default().read(text);
        lines
            .into_iter()
            .next()
            .map(|(_, r)| r.into_iter().map(|r| (r.start, r.end, r.ink)).collect())
            .unwrap_or_default()
    }

    fn fg(shade: Shade) -> Ink {
        Ink {
            fg: Some(shade),
            ..Ink::default()
        }
    }

    #[test]
    fn colours_and_links_are_taken_out() {
        assert_eq!(strip("a\x1b[31mred\x1b[0m b"), "ared b");
        assert_eq!(strip("\x1b[1;38;5;208mx\x1b[m"), "x");
        assert_eq!(strip("\x1b[2K\x1b[10;3Hthere"), "there");
        assert_eq!(
            strip("\x1b]8;;https://example.org\x1b\\link\x1b]8;;\x1b\\ text"),
            "link text"
        );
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
    fn a_buffer_of_piped_text_has_no_printing_pairs() {
        assert_eq!(without_overstrikes("N\x08NA\x08AM\x08ME\x08E"), "NAME");
        assert_eq!(without_overstrikes("_\x08g_\x08i_\x08t [-v]"), "git [-v]");
        assert_eq!(without_overstrikes("u\x08_n\x08_"), "un");
        assert_eq!(without_overstrikes("中\x08\x08中文"), "中文");
        assert_eq!(without_overstrikes("_\x08_"), "_");
        // What is not such a pair stays as it came in.
        assert_eq!(without_overstrikes("a\x08b"), "a\x08b");
        assert_eq!(without_overstrikes("\x08start"), "\x08start");
        assert_eq!(without_overstrikes("line\n\x08next"), "line\n\x08next");
        assert_eq!(without_overstrikes("end\x08"), "end\x08");
        assert_eq!(
            without_overstrikes("a\x1b[31mred\x1b[0m\tb\r\n"),
            "a\x1b[31mred\x1b[0m\tb\r\n"
        );
    }

    #[test]
    fn what_to_do_with_standard_input() {
        // (dash, pager, files, stdin is a terminal, drawing, alone)
        assert_eq!(plan(false, false, false, true, true, false), Plan::Editor);
        assert_eq!(plan(true, false, false, false, true, false), Plan::Stdin);
        assert_eq!(
            plan(true, false, false, false, false, false),
            Plan::Stdin,
            "`ye - | cat` previews it"
        );
        assert!(
            matches!(plan(true, false, false, true, true, false), Plan::Refuse(_)),
            "nothing piped"
        );
        assert!(
            matches!(plan(true, false, true, false, true, false), Plan::Refuse(_)),
            "files beside -"
        );
        assert_eq!(plan(false, true, false, false, true, false), Plan::Stdin);
        assert_eq!(
            plan(false, true, false, false, false, false),
            Plan::PassStdin
        );
        assert!(
            matches!(plan(false, true, false, true, true, false), Plan::Refuse(_)),
            "neither"
        );
        assert_eq!(plan(false, true, true, true, true, false), Plan::Files);
        assert_eq!(
            plan(false, true, true, false, true, false),
            Plan::Files,
            "files win over a pipe"
        );
        assert_eq!(plan(false, true, true, true, false, false), Plan::PassFiles);
        assert_eq!(plan(true, true, false, false, true, false), Plan::Stdin);
        assert_eq!(
            plan(false, false, false, false, true, true),
            Plan::Piped,
            "`cmd | ye` opens what is piped"
        );
        assert_eq!(
            plan(false, false, false, true, true, true),
            Plan::Editor,
            "nothing piped"
        );
        assert_eq!(
            plan(false, false, true, false, true, false),
            Plan::Editor,
            "files named: standard input is left alone"
        );
        assert_eq!(
            plan(false, false, false, false, true, false),
            Plan::Editor,
            "a picture or a search reads no standard input"
        );
        assert_eq!(
            plan(true, false, false, false, true, true),
            Plan::Stdin,
            "the flag still says it"
        );
    }

    #[test]
    fn each_attribute_is_a_run() {
        let red = fg(Shade::Palette(1));
        assert_eq!(runs("a\x1b[31mred\x1b[0m b"), vec![(1, 4, red)]);
        assert_eq!(
            runs("\x1b[1mb\x1b[0m"),
            vec![(
                0,
                1,
                Ink {
                    bold: true,
                    ..Ink::default()
                }
            )]
        );
        assert_eq!(
            runs("\x1b[2md\x1b[0m"),
            vec![(
                0,
                1,
                Ink {
                    dim: true,
                    ..Ink::default()
                }
            )]
        );
        assert_eq!(
            runs("\x1b[3mi\x1b[0m"),
            vec![(
                0,
                1,
                Ink {
                    italic: true,
                    ..Ink::default()
                }
            )]
        );
        assert_eq!(
            runs("\x1b[4mu\x1b[0m"),
            vec![(
                0,
                1,
                Ink {
                    underline: true,
                    ..Ink::default()
                }
            )]
        );
        assert_eq!(
            runs("\x1b[7mr\x1b[0m"),
            vec![(
                0,
                1,
                Ink {
                    reverse: true,
                    ..Ink::default()
                }
            )]
        );
        assert_eq!(
            runs("\x1b[42mg"),
            vec![(
                0,
                1,
                Ink {
                    bg: Some(Shade::Palette(2)),
                    ..Ink::default()
                }
            )]
        );
        assert_eq!(runs("\x1b[94mb"), vec![(0, 1, fg(Shade::Palette(12)))]);
        assert_eq!(
            runs("\x1b[103my"),
            vec![(
                0,
                1,
                Ink {
                    bg: Some(Shade::Palette(11)),
                    ..Ink::default()
                }
            )]
        );
        assert_eq!(runs("plain"), vec![], "no colour, no run");
    }

    #[test]
    fn each_reset_takes_back_its_own() {
        let both =
            runs("\x1b[1;3;4;7;31;42mA\x1b[22mB\x1b[23mC\x1b[24mD\x1b[27mE\x1b[39mF\x1b[49mG");
        let full = Ink {
            fg: Some(Shade::Palette(1)),
            bg: Some(Shade::Palette(2)),
            bold: true,
            italic: true,
            underline: true,
            reverse: true,
            ..Ink::default()
        };
        let b = Ink {
            bold: false,
            ..full
        };
        let c = Ink { italic: false, ..b };
        let d = Ink {
            underline: false,
            ..c
        };
        let e = Ink {
            reverse: false,
            ..d
        };
        let f = Ink { fg: None, ..e };
        assert_eq!(
            both,
            vec![
                (0, 1, full),
                (1, 2, b),
                (2, 3, c),
                (3, 4, d),
                (4, 5, e),
                (5, 6, f)
            ],
            "G is plain"
        );
        assert_eq!(
            runs("\x1b[1;2mx\x1b[22my"),
            vec![(
                0,
                1,
                Ink {
                    bold: true,
                    dim: true,
                    ..Ink::default()
                }
            )]
        );
        assert_eq!(
            runs("\x1b[31mx\x1b[my"),
            vec![(0, 1, fg(Shade::Palette(1)))],
            "an empty SGR is 0"
        );
    }

    #[test]
    fn the_256_colours_and_truecolour() {
        assert_eq!(
            runs("\x1b[38;5;208mx"),
            vec![(0, 1, fg(Shade::Palette(208)))]
        );
        assert_eq!(
            runs("\x1b[48;5;17mx"),
            vec![(
                0,
                1,
                Ink {
                    bg: Some(Shade::Palette(17)),
                    ..Ink::default()
                }
            )]
        );
        assert_eq!(
            runs("\x1b[38;2;10;20;30mx"),
            vec![(0, 1, fg(Shade::Rgb(10, 20, 30)))]
        );
        assert_eq!(
            runs("\x1b[48;2;1;2;3mx"),
            vec![(
                0,
                1,
                Ink {
                    bg: Some(Shade::Rgb(1, 2, 3)),
                    ..Ink::default()
                }
            )]
        );
        assert_eq!(runs("\x1b[38:5:99mx"), vec![(0, 1, fg(Shade::Palette(99)))]);
        assert_eq!(
            runs("\x1b[38:2::4:5:6mx"),
            vec![(0, 1, fg(Shade::Rgb(4, 5, 6)))]
        );
        assert_eq!(
            runs("\x1b[38:2:7:8:9mx"),
            vec![(0, 1, fg(Shade::Rgb(7, 8, 9)))]
        );
        assert_eq!(
            runs("\x1b[1;38;5;2;4mx"),
            vec![(
                0,
                1,
                Ink {
                    bold: true,
                    underline: true,
                    ..fg(Shade::Palette(2))
                }
            )]
        );
    }

    #[test]
    fn malformed_sequences_are_passed_over() {
        for text in [
            "\x1b[38;5mx",
            "\x1b[38;2;1;2mx",
            "\x1b[38;9;1mx",
            "\x1b[38;5;300mx",
            "\x1b[99999999999mx",
            "\x1b[38:2mx",
            "\x1b[?25mx",
            "\x1b[31",
            "\x1b[",
            "\x1b",
            "\x08\x08",
            "\x1b[4:0mx",
        ] {
            let (text_out, lines) = Reader::default().read(text);
            assert!(!text_out.contains('\x1b'), "{text:?}");
            assert!(
                lines.iter().all(|(_, r)| r.iter().all(|r| r.start < r.end)),
                "{text:?}: {lines:?}"
            );
        }
        assert_eq!(runs("\x1b[38;5;300mx"), vec![], "no such colour");
        assert_eq!(runs("\x1b[38;5mx"), vec![], "cut short");
        assert_eq!(
            runs("\x1b[4:3mx"),
            vec![(
                0,
                1,
                Ink {
                    underline: true,
                    ..Ink::default()
                }
            )]
        );
    }

    #[test]
    fn overstrikes_are_bold_and_underline() {
        let bold = Ink {
            bold: true,
            ..Ink::default()
        };
        let under = Ink {
            underline: true,
            ..Ink::default()
        };
        assert_eq!(runs("b\x08bo\x08ld"), vec![(0, 1, bold)]);
        assert_eq!(runs("x b\x08bo\x08o"), vec![(2, 4, bold)]);
        assert_eq!(runs("_\x08u_\x08n"), vec![(0, 2, under)]);
        assert_eq!(runs("u\x08_n\x08_"), vec![(0, 2, under)]);
        assert_eq!(runs("中\x08\x08中文"), vec![(0, 1, bold)]);
        assert_eq!(
            runs("\x1b[31mb\x08b"),
            vec![(
                0,
                1,
                Ink {
                    bold: true,
                    ..fg(Shade::Palette(1))
                }
            )]
        );
    }

    /// Columns count characters, so a run after wide characters starts
    /// where the character does, not where its bytes do.
    #[test]
    fn runs_count_characters_on_their_own_line() {
        let green = fg(Shade::Palette(2));
        assert_eq!(runs("中文\x1b[32m綠色\x1b[0m字"), vec![(2, 4, green)]);
        let (text, lines) = Reader::default().read("一\n二\x1b[32m三\n四\x1b[0m五\n");
        assert_eq!(text, "一\n二三\n四五\n");
        assert_eq!(
            lines,
            vec![
                (
                    1,
                    vec![InkRun {
                        start: 1,
                        end: 2,
                        ink: green
                    }]
                ),
                (
                    2,
                    vec![InkRun {
                        start: 0,
                        end: 1,
                        ink: green
                    }]
                )
            ]
        );
    }

    /// Read in pieces, the pen and the place in the line carry over.
    #[test]
    fn pieces_read_as_one() {
        let green = fg(Shade::Palette(2));
        let mut reader = Reader::default();
        let (a, first) = reader.read("plain\nab\x1b[32mc");
        let (b, second) = reader.read("d\x1b[0me\nf\n");
        assert_eq!(a + &b, "plain\nabcde\nf\n");
        assert_eq!(
            first,
            vec![(
                1,
                vec![InkRun {
                    start: 2,
                    end: 3,
                    ink: green
                }]
            )]
        );
        assert_eq!(
            second,
            vec![(
                1,
                vec![InkRun {
                    start: 3,
                    end: 4,
                    ink: green
                }]
            )]
        );
        let mut held = yumete_core::ink::HeldInk::default();
        held.extend(first);
        held.extend(second);
        assert_eq!(held.on_line(1).len(), 2);
        assert!(held.on_line(2).is_empty());
    }

    #[test]
    fn pieces_are_cut_after_a_line_or_where_nothing_is_half_read() {
        assert_eq!(cut_point(b"one\ntwo", false), 4);
        assert_eq!(cut_point(b"one\ntwo", true), 4);
        assert_eq!(cut_point(b"no line yet", false), 0);
        assert_eq!(cut_point(b"no line yet", true), 11);
        assert_eq!(
            cut_point(b"text \x1b[3", true),
            5,
            "a sequence not finished waits"
        );
        let wide = "字".as_bytes();
        assert_eq!(
            cut_point(&[b"ab".as_slice(), &wide[..2]].concat(), true),
            2,
            "half a character waits"
        );
        assert_eq!(cut_point(&[b"ab".as_slice(), wide].concat(), true), 5);
    }

    /// A source that hands over its pieces one read at a time.
    struct Slow(std::collections::VecDeque<Vec<u8>>);

    impl Read for Slow {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let Some(piece) = self.0.pop_front() else {
                return Ok(0);
            };
            buf[..piece.len()].copy_from_slice(&piece);
            Ok(piece.len())
        }
    }

    fn flows(pieces: &[&[u8]], keep: usize) -> Vec<Flow> {
        let source = Slow(pieces.iter().map(|p| p.to_vec()).collect());
        let (send, heard) = std::sync::mpsc::sync_channel(64);
        let inlet = Inlet::default();
        read_into(source, send, &inlet, keep);
        heard.try_iter().collect()
    }

    /// The thread's side of streaming: each read handed over as it comes, a
    /// line cut across two reads put together again, colours carried from
    /// one piece to the next, and an end said.
    #[test]
    fn the_input_is_handed_over_as_it_is_read() {
        let got = flows(
            &[b"first \x1b[32mline\n", b"second ", b"half\x1b[0m\n"],
            KEEP,
        );
        let texts: Vec<String> = got
            .iter()
            .filter_map(|f| match f {
                Flow::Text(t, _) => Some(t.clone()),
                Flow::End { .. } => None,
            })
            .collect();
        assert_eq!(texts.concat(), "first line\nsecond half\n");
        assert_eq!(
            texts.len(),
            3,
            "a short read shows what has come: {texts:?}"
        );
        let green = fg(Shade::Palette(2));
        let mut held = yumete_core::ink::HeldInk::default();
        for flow in &got {
            if let Flow::Text(_, ink) = flow {
                held.extend(ink.clone());
            }
        }
        assert_eq!(
            held.on_line(0),
            &[InkRun {
                start: 6,
                end: 10,
                ink: green
            }]
        );
        assert_eq!(
            held.on_line(1),
            &[
                InkRun {
                    start: 0,
                    end: 7,
                    ink: green
                },
                InkRun {
                    start: 7,
                    end: 11,
                    ink: green
                }
            ]
        );
        assert!(matches!(got.last(), Some(Flow::End { cut: None })));
    }

    /// Past what is kept, reading stops and says where.
    #[test]
    fn endless_input_stops_at_what_is_kept() {
        let line: &[u8] = b"y\n";
        let many = vec![line; 100];
        let got = flows(&many, 10);
        assert!(
            matches!(got.last(), Some(Flow::End { cut: Some(10) })),
            "{got:?}"
        );
        assert_eq!(got.len(), 6, "five lines and the end");
    }
}
