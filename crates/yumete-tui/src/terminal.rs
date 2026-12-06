use super::*;

/// How wide the terminal is, or `None` when there is no terminal to ask — a
/// pipe into `less`, or output redirected to a file.
///
/// Lives here because this is the crate that owns the terminal; the preview
/// wraps at the same width the editor would.
pub fn terminal_width() -> Option<usize> {
    ratatui::crossterm::terminal::size()
        .ok()
        .map(|(w, _)| w as usize)
        .filter(|&w| w > 0)
}

/// **Whether the editor holds the mouse** (`[editor] mouse`), so that a
/// reload turning it off gives the mouse back at once, and a program run
/// in the terminal (`:!`, `C-z`) hands the editor back only what it held.
pub(crate) static MOUSE_HELD: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Take the mouse from the terminal, or give it back, when that changes.
pub(crate) fn hold_the_mouse(on: bool) {
    if MOUSE_HELD.swap(on, std::sync::atomic::Ordering::Relaxed) == on {
        return;
    }
    let _ = match on {
        true => execute!(stdout(), EnableMouseCapture),
        false => execute!(stdout(), DisableMouseCapture),
    };
}

/// Put the terminal back after a panic tore the loop down (#300).
///
/// `run`'s own teardown is at the end of `run`, which a panic goes straight
/// past — so the reader would be left in raw mode, inside the alternate
/// screen, with the mouse captured. Every step is best effort and none of them
/// mind being done twice.
pub fn restore_terminal() {
    let _ = execute!(
        stdout(),
        DisableMouseCapture,
        DisableBracketedPaste,
        DisableFocusChange,
        PopKeyboardEnhancementFlags
    );
    let _ = ratatui::try_restore();
}

/// How long one gesture is swallowed before the page is drawn anyway.
///
/// A trackpad's momentum can go on sending for seconds after the finger has
/// left it. Without a ceiling the page would stay on the frame the flick
/// started at until the terminal's buffer ran dry.
///
/// **A count is the wrong unit.** A notch costs about 20 µs, so a ceiling of
/// 64 notches bounds the work at 1.3 ms while a hard flick queues
/// *thousands* of events, which come back as hundreds of turns of the loop,
/// each drawing a frame, long after the finger has stopped. Measured on this
/// project's own roadmap (`the_cost_of_a_flick`): 1,024 notches is 20 ms of
/// scrolling and 2 ms of drawing, so the work is not the problem — the
/// number of frames is. A time box bounds what matters instead: spend at
/// most this long swallowing what has arrived, then act on all of it at
/// once. Events are unbounded, latency is not.
const WHEEL_DRAIN: std::time::Duration = std::time::Duration::from_millis(12);

/// Read the terminal on a thread of its own, and hand the events over.
///
/// **The deadlock this breaks** (#360). `terminal.draw` *writes* — while
/// scrolling, every row changes, so the diff is the whole screen and that is a
/// hundred thousand characters of escape sequence. A terminal that has fallen
/// behind stops reading it, and the write blocks. Meanwhile the same terminal
/// is trying to write *to us*: a hard trackpad flick sends thousands of mouse
/// reports, and with nobody reading them that write blocks too — so it stops
/// reading ours, and both sides wait for the other. It takes a few gestures to
/// fill both buffers, so it looks like a freeze on the fourth flick, with the
/// heartbeat stopped in `drawing` after a frame that cost 8 ms.
///
/// A reader that never draws cannot be blocked by drawing. The channel is
/// unbounded, so the terminal's write to us always completes and it goes on
/// consuming what we send.
///
/// The same channel carries the language servers' doorbell, the second thing
/// handed back: the loop sleeps on this one channel, so whatever should wake
/// it has to come through here.
pub(crate) fn spawn_reader() -> (std::sync::mpsc::Receiver<Arrival>, crate::server::Doorbell) {
    let (tx, rx) = std::sync::mpsc::channel();
    let bell = tx.clone();
    let doorbell: crate::server::Doorbell = std::sync::Arc::new(move || {
        let _ = bell.send(Arrival::Answer);
    });
    // **What the reader typed before the editor was on screen goes first.**
    // The two start-up probes read the descriptor directly, and throwing away
    // everything that is not the terminal's reply would lose the first four
    // tenths of a second of the session. See [`crate::typed_ahead`] for what
    // is kept and what is deliberately not.
    for event in typed_keys() {
        if tx.send(Arrival::Terminal(Ok(event))).is_err() {
            break;
        }
    }
    catch_hang_ups();
    let watcher = tx.clone();
    // It keeps ringing until the loop is gone: a wait elsewhere (`hand_over`)
    // can take one ring and return to a loop that then blocks on `recv`.
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if hung_up() && watcher.send(Arrival::HungUp).is_err() {
            break;
        }
    });
    // **The lone Shift on the Windows console** ([`crate::console_shift`]):
    // the head of the queue is looked at first, and crossterm, asked with no
    // wait, then reads exactly that one record.
    #[cfg(windows)]
    let console = crate::console_shift::console::Console::open();
    #[cfg(windows)]
    let mut lone_shift = crate::console_shift::LoneShift::default();
    let mut last_cell: Option<(u16, u16)> = None;
    std::thread::spawn(move || loop {
        // **Off the terminal while a program has it** ([`pause_the_reader`]):
        // a reader still reading would take half the keys typed to it.
        if READER_PAUSE.load(std::sync::atomic::Ordering::Acquire) {
            READER_PAUSED.store(true, std::sync::atomic::Ordering::Release);
            #[cfg(windows)]
            lone_shift.reset();
            std::thread::sleep(std::time::Duration::from_millis(10));
            continue;
        }
        READER_PAUSED.store(false, std::sync::atomic::Ordering::Release);
        #[cfg(windows)]
        let wait = match &console {
            Some(console) => {
                use crate::console_shift::console::Head;
                match console.next(std::time::Duration::from_millis(50)) {
                    Head::Empty => continue,
                    Head::Taken(record) => {
                        if let Some(key) = lone_shift.feed(record) {
                            for event in crate::console_shift::as_events(key) {
                                if tx.send(Arrival::Terminal(Ok(event))).is_err() {
                                    return;
                                }
                            }
                        }
                        continue;
                    }
                    Head::Crossterm(record) => {
                        lone_shift.feed(record);
                        std::time::Duration::ZERO
                    }
                }
            }
            None => std::time::Duration::from_millis(50),
        };
        #[cfg(not(windows))]
        let wait = std::time::Duration::from_millis(50);
        // Waited for in slices, so a pause is seen within one.
        match event::poll(wait) {
            Ok(false) => continue,
            Ok(true) => {}
            Err(err) => {
                let _ = tx.send(Arrival::Terminal(Err(err)));
                break;
            }
        }
        let outcome = event::read();
        let hover = HOVER_WANTED.load(std::sync::atomic::Ordering::Relaxed);
        if outcome
            .as_ref()
            .is_ok_and(|event| !worth_a_pass(event, hover, &mut last_cell))
        {
            continue;
        }
        let failed = outcome.is_err();
        // A send that fails means the loop has gone; so does an error, and it
        // is delivered first so the loop can say why.
        if tx.send(Arrival::Terminal(outcome)).is_err() || failed {
            break;
        }
    });
    (rx, doorbell)
}

/// **What was typed while a probe had the terminal**, as key events: the
/// bytes [`crate::typed_ahead`] kept, which are only ever printable
/// characters, `Tab` and `Enter`.
pub(crate) fn typed_keys() -> Vec<Event> {
    crate::typed_ahead::take()
        .into_iter()
        .map(|c| {
            let code = match c {
                '\r' | '\n' => KeyCode::Enter,
                '\t' => KeyCode::Tab,
                c => KeyCode::Char(c),
            };
            Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
        })
        .collect()
}

/// Asked of the key reader: stop reading the terminal ([`pause_the_reader`]).
static READER_PAUSE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The key reader's answer: it has stopped.
static READER_PAUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// **Keep the key reader off the terminal** while a program has it, and
/// return once it has let go, or after half a second.
pub(crate) fn pause_the_reader() {
    READER_PAUSE.store(true, std::sync::atomic::Ordering::Release);
    let start = std::time::Instant::now();
    while !READER_PAUSED.load(std::sync::atomic::Ordering::Acquire)
        && start.elapsed() < std::time::Duration::from_millis(500)
    {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The key reader reads the terminal again.
pub(crate) fn resume_the_reader() {
    READER_PAUSE.store(false, std::sync::atomic::Ordering::Release);
}

/// What wakes the loop: the terminal, or a language server that has answered.
pub(crate) enum Arrival {
    Terminal(io::Result<Event>),
    /// Nothing to carry: the answer itself waits in the server's own channel.
    Answer,
    /// SIGHUP or SIGTERM: the terminal closed, or the system is shutting the
    /// editor down. The loop ends and every dirty buffer gets its recovery
    /// copy on the way out (see [`hung_up`]).
    HungUp,
}

/// **The terminal closed or the editor was told to stop.**
///
/// Closing a terminal window sends SIGHUP, a shutdown sends SIGTERM, and
/// either would end the process on the spot, losing whatever was typed since
/// the last recovery copy (up to five seconds of it). The handler only
/// sets this flag, which is all a signal handler may safely do; a thread
/// watching it wakes the loop, and `main` writes the copies.
static HUNG_UP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether SIGHUP or SIGTERM arrived during this run.
pub fn hung_up() -> bool {
    HUNG_UP.load(std::sync::atomic::Ordering::SeqCst)
}

#[cfg(unix)]
extern "C" fn on_hang_up(_: libc::c_int) {
    HUNG_UP.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// Catch SIGHUP and SIGTERM instead of dying of them.
fn catch_hang_ups() {
    #[cfg(unix)]
    unsafe {
        let handler = on_hang_up as extern "C" fn(libc::c_int) as libc::sighandler_t;
        libc::signal(libc::SIGHUP, handler);
        libc::signal(libc::SIGTERM, handler);
    }
}

/// **把隊列裏的一個 `Esc` 挑走**，有就回 `true`。
///
/// 替換那一趟每做完一批就 `continue`，鍵全排在收件箱裏等着——而「停」這一件
/// 等不得。別的鍵原樣留在隊列裏，次序也不動：挑走的只有 `Esc`。
pub(crate) fn take_an_escape(inbox: &mut std::collections::VecDeque<Event>) -> bool {
    let at = inbox.iter().position(|event| {
        matches!(event, Event::Key(key) if key.code == KeyCode::Esc && key.kind != KeyEventKind::Release)
    });
    match at {
        Some(at) => {
            inbox.remove(at);
            true
        }
        None => false,
    }
}

/// Move everything the reader has ready into the inbox, without waiting.
pub(crate) fn take_what_arrived(
    events: &std::sync::mpsc::Receiver<Arrival>,
    inbox: &mut std::collections::VecDeque<Event>,
) {
    loop {
        match events.try_recv() {
            Ok(Arrival::Terminal(Ok(event))) => inbox.push_back(event),
            // The loop collects from the servers on every turn anyway.
            Ok(Arrival::Answer) => {}
            Ok(Arrival::HungUp) | Ok(Arrival::Terminal(Err(_))) | Err(_) => break,
        }
    }
}

/// Take the rest of a wheel gesture off the queue, and say how many more
/// notches of the same direction it held.
///
/// Anything that is *not* that same scroll is left at the front of the inbox
/// for the next turn of the loop: a burst ends at the first event of any other
/// kind, so a click or a keystroke landing mid-flick is neither swallowed nor
/// reordered.
pub(crate) fn drain_the_flick(
    kind: MouseEventKind,
    events: &std::sync::mpsc::Receiver<Arrival>,
    inbox: &mut std::collections::VecDeque<Event>,
) -> usize {
    let began = std::time::Instant::now();
    let mut more = 0;
    loop {
        take_what_arrived(events, inbox);
        // However much has arrived, only this long is spent taking it. The
        // scroll that follows stops itself at the end of the buffer, so a
        // gesture nobody could have meant costs one document, not one queue.
        if began.elapsed() >= WHEEL_DRAIN {
            break;
        }
        match inbox.front() {
            Some(Event::Mouse(next)) if next.kind == kind => {
                inbox.pop_front();
                more += 1;
            }
            // Nothing waiting, or something that is not this gesture: a
            // gesture that has paused is over as far as the page is concerned.
            _ => break,
        }
    }
    more
}

/// The longest the page may go unrefreshed while input is still arriving (#314).
///
/// Skipping a frame when input is already waiting is what stops a held key from
/// queueing one full redraw per repeat — but skipping *every* frame would hold
/// the screen still for as long as the finger is down. This is the floor: at
/// worst the reader sees the page ten times a second while a key repeats.
///
/// **It is a floor, not the rule** (#360). A frame is not free and it is not
/// even mostly ours: `terminal.draw` computes the page in a millisecond or two
/// and then *writes it to a terminal*, and while scrolling every row changes,
/// so the diff is the whole screen — a hundred thousand characters of escape
/// sequence. If the emulator falls behind, that write **blocks**, and a fixed
/// floor then does exactly the wrong thing: forcing a frame every 100 ms when
/// one costs 200 ms spends the whole loop drawing and never drains the
/// gesture. So the real floor is whichever is longer, this or a multiple of
/// what the last frame actually cost — the page gives way to the backlog when
/// the terminal says it cannot keep up.
pub(crate) const FRAME_FLOOR: std::time::Duration = std::time::Duration::from_millis(100);

/// How many times the last frame's cost must pass before another is forced.
///
/// Four, so at most a quarter of a congested loop goes on drawing and the rest
/// goes on catching up with what the reader is still doing.
pub(crate) const FRAME_SLACK: u32 = 4;

/// …and however slow a frame was, no longer than this between two of them.
///
/// The other half of the same mistake: a frame that blocked for two seconds
/// would buy eight seconds of not drawing, and eight seconds of a page that
/// does not move is 「frozen」 whatever the loop is doing underneath. Half a
/// second is long enough to drain a gesture and short enough to still read as
/// a screen that is alive.
pub(crate) const FRAME_CEILING: std::time::Duration = std::time::Duration::from_millis(500);

/// **Put the file's name in the terminal's own title bar**, as a tab running
/// `hx FILENAME` shows the file rather than a bare `ye`.
///
/// Warning: **helix does not do this** — what is seen there is the terminal naming
/// the tab after the command line it ran. Setting it ourselves is better than
/// matching that: a tab named after the command never changes, and this one
/// follows the buffer, so twelve tabs of one book are twelve chapter names.
///
/// `was` is the last title written. Nothing is sent when it has not changed:
/// an OSC on every frame is a write to the terminal sixty times a second, and
/// some multiplexers redraw their status line for each one.
///
/// Warning: **The name is a file's, so it is untrusted** — a file can be called
/// `\x1b]0;…`. It goes through [`drawable`], the same gate every row of the
/// page goes through, for the reason written there.
pub(crate) fn name_the_window(editor: &Editor, was: &mut String) {
    let buffer = editor.current_buffer();
    let name = buffer.display_name();
    // **The project's folder after the file**: with
    // two tabs each on a `README.md`, the folder is what tells them apart —
    // VS Code's `file - folder - app`, nvim's `file (dir) - Nvim`. Only a
    // project's folder, found by its `.git` or `.yumete`: a lone file opened
    // in the home directory does not get the home directory's name.
    let root = editor.root();
    let marked = [".yumete", ".yumete.toml", ".git", ".jj", ".svn"]
        .iter()
        .any(|m| root.join(m).exists());
    let project = marked
        .then(|| root.file_name().map(|n| n.to_string_lossy().into_owned()))
        .flatten();
    let now = window_title(&name, buffer.is_modified(), project.as_deref());
    if *was == now {
        return;
    }
    let _ = execute!(stdout(), ratatui::crossterm::terminal::SetTitle(&now));
    *was = now;
}

/// `note.md [+] — proj — yumete`: the file first, as every editor's title has
/// it, the project's folder when there is one, and the name the window is
/// found by in a list of tabs. Not the whole path: nvim's gets cut to
/// `<…/scratchpad/ttl/proj` in a narrow tab.
fn window_title(name: &str, modified: bool, project: Option<&str>) -> String {
    let mut out = drawable(name).into_owned();
    if modified {
        out.push_str(" [+]");
    }
    if let Some(project) = project {
        out.push_str(" — ");
        out.push_str(&drawable(project));
    }
    out.push_str(" — yumete");
    out
}

#[cfg(test)]
mod window_title_tests {
    use super::window_title;

    /// **File, project, app**.
    #[test]
    fn the_title_names_the_file_the_project_and_the_app() {
        assert_eq!(
            window_title("note.md", false, Some("proj")),
            "note.md — proj — yumete"
        );
        assert_eq!(
            window_title("note.md", true, Some("proj")),
            "note.md [+] — proj — yumete"
        );
        assert_eq!(
            window_title("note.md", false, None),
            "note.md — yumete",
            "no project, no folder"
        );
        assert_eq!(
            window_title("a\x1b]0;x\x07b", false, None),
            "a]0;xb — yumete",
            "a file's own escapes never reach the title"
        );
    }
}
