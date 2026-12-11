//! **Ghost text, the half that talks**: the pause, the one request in
//! flight, and the answer handed back to the editor.
//!
//! The core decides where a guess may stand and what to ask
//! ([`Editor::ghost_request`]), and draws the answer
//! ([`Editor::offer_ghost`]); it has no clock and no socket. Here, after
//! `[ghost_text] pause` without a key, the request goes to a worker thread
//! that speaks [`yumete_core::ghost_wire`] to `llama-server` or Ollama, and
//! the answer comes back through the same bell the language servers ring.
//!
//! **An answer is kept for the text it answers**: the last [`KEPT`], by
//! the prompt, what follows the caret and the suffix. Back at the same spot,
//! or undone back to a state asked about before, the guess comes at once and
//! nothing is sent. Another server, address or model forgets them all.
//!
//! **One request at a time, and only the newest.** A key puts away whatever
//! is wanted or in flight: the socket is shut, which is also how
//! `llama-server` learns to stop writing. An answer that still arrives is
//! for a state the writer has left, and the core drops it by its key.
//!
//! Warning: **the input method is checked here**, as the core asks: a
//! guess requested under a half-typed code would stand beside the
//! candidate.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use yumete_config::{Config, GhostServer};
use yumete_core::editor::ghost::{cut_ghost, GHOST_PROMPT_CHARS, GHOST_SUFFIX_CHARS};
use yumete_core::editor::{Editor, GhostAsk};
use yumete_core::ghost_wire::{self, Endpoint, Query, Server};
use yumete_core::say;

/// How long a connection may take: the model is meant to be on this
/// machine, where a refusal is immediate and a second is a dead host.
const CONNECT: Duration = Duration::from_secs(1);

/// How long the whole answer may take. The server stops itself after
/// [`ghost_wire::MODEL_MS`] of writing; this covers reading a long prompt
/// the first time.
const ANSWER: Duration = Duration::from_secs(5);

/// The most an answer may be: a sentence of JSON is a few hundred bytes.
const MOST: usize = 1 << 20;

/// How many answers are kept to give again without asking.
const KEPT: usize = 32;

/// **Whom a request goes to**: the server, its address and the model, as
/// `[ghost_text]` says them.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Asking {
    server: Server,
    endpoint: String,
    model: String,
}

impl Asking {
    fn of(config: &Config) -> Asking {
        let ghost = &config.ghost_text;
        Asking {
            server: match ghost.server {
                GhostServer::Llama => Server::Llama,
                GhostServer::Ollama => Server::Ollama,
            },
            endpoint: ghost.endpoint.clone(),
            model: ghost.model.clone(),
        }
    }

    /// Whether no request can go: Ollama runs no model it is not named.
    fn wants_a_model(&self) -> bool {
        self.server == Server::Ollama && self.model.is_empty()
    }
}

/// The suffix's length a request carries, as `[ghost_text] infill` says.
fn suffix_chars(config: &Config) -> Option<usize> {
    config.ghost_text.infill.then_some(GHOST_SUFFIX_CHARS)
}

/// A request for the worker: whom, what, and which want it answers.
struct Job {
    serial: u64,
    to: Asking,
    ask: GhostAsk,
}

/// What came back for the newest want.
enum Reply {
    /// The model's words, for [`Editor::offer_ghost`], and whom they came
    /// from.
    Guess {
        to: Asking,
        ask: GhostAsk,
        raw: String,
    },
    /// The server could not be reached or answered with something else —
    /// or `said` what was wrong, in its own words.
    Failed {
        endpoint: String,
        said: Option<String>,
    },
}

/// Why an exchange gave no words: `Some` with the server's own, when it
/// answered with an error of its own.
type Fault = Option<String>;

struct Desk {
    /// Raised by every want and every cancel: a reply for any other number
    /// is for a state the writer has left.
    serial: u64,
    wanted: Option<Job>,
    /// The connection of the request in flight, to shut when it is no
    /// longer wanted.
    line: Option<(u64, TcpStream)>,
    replies: Vec<Reply>,
    started: bool,
}

fn desk() -> &'static (Mutex<Desk>, Condvar) {
    static DESK: OnceLock<(Mutex<Desk>, Condvar)> = OnceLock::new();
    DESK.get_or_init(|| {
        (
            Mutex::new(Desk {
                serial: 0,
                wanted: None,
                line: None,
                replies: Vec::new(),
                started: false,
            }),
            Condvar::new(),
        )
    })
}

static BELL: OnceLock<crate::server::Doorbell> = OnceLock::new();

/// Wake the loop this way when an answer lands — the same bell the
/// language servers ring.
pub fn ring_on_answers(bell: crate::server::Doorbell) {
    let _ = BELL.set(bell);
}

/// Shut the connection in flight, if there is one.
fn hang_up(desk: &mut Desk) {
    if let Some((_, line)) = desk.line.take() {
        let _ = line.shutdown(Shutdown::Both);
    }
}

/// **Send `ask` to the model `to` names**, in place of anything wanted or
/// in flight.
fn send(to: &Asking, ask: GhostAsk) {
    let (lock, wake) = desk();
    let mut desk = lock.lock().unwrap_or_else(|e| e.into_inner());
    desk.serial += 1;
    hang_up(&mut desk);
    desk.replies.clear();
    desk.wanted = Some(Job {
        serial: desk.serial,
        to: to.clone(),
        ask,
    });
    if !desk.started {
        desk.started = std::thread::Builder::new()
            .name("ghost-text".into())
            .spawn(work)
            .is_ok();
    }
    wake.notify_one();
}

/// **Nothing is wanted any more**: the request waiting is dropped, the one
/// in flight is hung up on, and an answer not yet taken is thrown away.
fn cancel() {
    let (lock, _) = desk();
    let mut desk = lock.lock().unwrap_or_else(|e| e.into_inner());
    // Raised even with nothing to see: the worker may be connecting, with
    // no line lent yet.
    desk.serial += 1;
    desk.wanted = None;
    hang_up(&mut desk);
    desk.replies.clear();
}

/// What came back since the last look.
fn take() -> Vec<Reply> {
    let (lock, _) = desk();
    std::mem::take(&mut lock.lock().unwrap_or_else(|e| e.into_inner()).replies)
}

/// Clears [`Desk::started`] when the worker ends, so that the next want
/// starts another instead of waiting on one that is gone.
struct Started;

impl Drop for Started {
    fn drop(&mut self) {
        let (lock, _) = desk();
        lock.lock().unwrap_or_else(|e| e.into_inner()).started = false;
    }
}

/// The worker: the newest want, one at a time.
///
/// Warning: **a panic in one exchange is that exchange's failure**, said as
/// any other and kept off the screen: the worker is the only one, and dead
/// it would leave every later want waiting.
fn work() {
    let _started = Started;
    let (lock, wake) = desk();
    loop {
        let job = {
            let mut desk = lock.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                match desk.wanted.take() {
                    Some(job) => break job,
                    None => desk = wake.wait(desk).unwrap_or_else(|e| e.into_inner()),
                }
            }
        };
        // The connection is lent to the desk as soon as there is one, so a
        // key can hang up while the model is still writing.
        let answer = crate::tex::catch_quietly(|| {
            exchange(&job.to, &job.ask, |line| {
                let mut desk = lock.lock().unwrap_or_else(|e| e.into_inner());
                if desk.serial != job.serial {
                    return false;
                }
                desk.line = line.try_clone().ok().map(|line| (job.serial, line));
                true
            })
        })
        .unwrap_or(Err(None));
        let mut desk = lock.lock().unwrap_or_else(|e| e.into_inner());
        if desk.line.as_ref().is_some_and(|(n, _)| *n == job.serial) {
            desk.line = None;
        }
        if desk.serial != job.serial {
            continue;
        }
        desk.replies.push(match answer {
            Ok(raw) => Reply::Guess {
                to: job.to,
                ask: job.ask,
                raw,
            },
            Err(said) => Reply::Failed {
                endpoint: job.to.endpoint,
                said,
            },
        });
        drop(desk);
        if let Some(ring) = BELL.get() {
            ring();
        }
    }
}

/// **One request and its answer**: connect, write, read until the answer is
/// whole or the server closes, and take the model's words out of it. `lent`
/// sees the connection first and may call the whole thing off. A [`Fault`]
/// for anything that went wrong: the server's own words when it gave some,
/// and otherwise nothing, which the writer is told about the same way.
fn exchange(
    to: &Asking,
    ask: &GhostAsk,
    lent: impl FnOnce(&TcpStream) -> bool,
) -> Result<String, Fault> {
    let endpoint = Endpoint::parse(&to.endpoint).ok_or(None)?;
    let mut line = connect(&endpoint).ok_or(None)?;
    if !lent(&line) {
        return Err(None);
    }
    line.set_read_timeout(Some(ANSWER)).map_err(|_| None)?;
    line.set_write_timeout(Some(ANSWER)).map_err(|_| None)?;
    let query = Query {
        server: to.server,
        model: &to.model,
        prompt: &ask.prompt,
        suffix: ask.suffix.as_deref(),
    };
    line.write_all(&ghost_wire::request(&endpoint, &query))
        .map_err(|_| None)?;
    let deadline = Instant::now() + ANSWER;
    let mut got = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        match line.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                got.extend_from_slice(&buf[..n]);
                if ghost_wire::complete(&got) {
                    break;
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return Err(None),
        }
        if got.len() > MOST || Instant::now() > deadline {
            return Err(None);
        }
    }
    ghost_wire::answer(&got, to.server).map_err(|_| ghost_wire::refusal(&got))
}

/// What the writer is told when a request failed.
fn failure(endpoint: &str, said: Option<String>) -> String {
    match said {
        Some(said) => say!("edit.ghost-text-refused", endpoint, said.as_str()),
        None => say!("edit.ghost-text-unreachable", endpoint),
    }
}

/// **The text an answer is for**: two requests with the same are the same
/// question.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Asked {
    prompt: String,
    after: String,
    suffix: Option<String>,
}

impl Asked {
    fn of(ask: &GhostAsk) -> Asked {
        Asked {
            prompt: ask.prompt.clone(),
            after: ask.after.clone(),
            suffix: ask.suffix.clone(),
        }
    }
}

/// A connection to the first of the endpoint's addresses that takes one.
fn connect(endpoint: &Endpoint) -> Option<TcpStream> {
    endpoint
        .address()
        .to_socket_addrs()
        .ok()?
        .find_map(|at| TcpStream::connect_timeout(&at, CONNECT).ok())
}

/// The pause, as the config says it.
fn pause(config: &Config) -> Duration {
    Duration::from_millis(config.ghost_text.pause as u64)
}

/// **The loop's half**: when the keys went still, and whether the writer has
/// been told the model cannot be reached.
#[derive(Default)]
pub struct Ghosts {
    /// The last key, while a pause after it is still to ask.
    still_since: Option<Instant>,
    /// The failure has been said, and is not said again until an answer
    /// comes or the settings change.
    warned: bool,
    /// Whether it is on and whom it asks, as last seen.
    seen: Option<(bool, Asking)>,
    /// The answers that gave a guess, the most recently used last.
    kept: VecDeque<(Asked, String)>,
}

impl Ghosts {
    /// **A key**: the pause starts again, and nothing asked before it is
    /// wanted any more.
    pub fn heard_a_key(&mut self) {
        self.still_since = Some(Instant::now());
        cancel();
    }

    /// **The mouse**: a click, a drag or the wheel counts as a key; the
    /// pointer only passing over the page does not.
    pub fn heard_the_mouse(&mut self, kind: ratatui::crossterm::event::MouseEventKind) {
        if kind != ratatui::crossterm::event::MouseEventKind::Moved {
            self.heard_a_key();
        }
    }

    /// How long until the pause is long enough to ask, while one is being
    /// waited for.
    pub fn due_in(&self, editor: &Editor, config: &Config) -> Option<Duration> {
        let since = self.still_since?;
        editor
            .ghost_text_on()
            .then(|| pause(config).saturating_sub(since.elapsed()))
    }

    /// **Once a turn round the loop**: the answers that came, then a request
    /// if the writer asked for one or paused long enough. `held` is true
    /// while no request may go — a code being composed, or a page such as
    /// the settings panel holding the keys. Whether the editor changed.
    ///
    /// `queued` is true while events from the terminal wait to be read: an
    /// answer stays on the desk until they are, so a `Tab` pressed before the
    /// guess was drawn cannot take it — a key among them puts it away.
    pub fn turn(&mut self, editor: &mut Editor, config: &Config, held: bool, queued: bool) -> bool {
        let (on, asking) = (editor.ghost_text_on(), Asking::of(config));
        if self
            .seen
            .as_ref()
            .is_none_or(|(was, to)| *was != on || *to != asking)
        {
            self.warned = false;
            if self.seen.as_ref().is_some_and(|(_, to)| *to != asking) {
                self.kept.clear();
            }
            self.seen = Some((on, asking.clone()));
        }
        let mut changed = false;
        let replies = match queued {
            true => Vec::new(),
            false => take(),
        };
        for reply in replies {
            match reply {
                Reply::Guess { to, ask, raw } => {
                    self.warned = false;
                    if to == asking {
                        self.keep(&ask, &raw);
                    }
                    changed |= editor.offer_ghost(&ask, &raw);
                }
                Reply::Failed { endpoint, said } if !self.warned => {
                    self.warned = true;
                    editor.set_status(failure(&endpoint, said));
                    changed = true;
                }
                Reply::Failed { .. } => {}
            }
        }
        let wished = editor.take_ghost_wish();
        let paused = editor.ghost_text_on()
            && self
                .still_since
                .is_some_and(|since| since.elapsed() >= pause(config));
        if wished || paused {
            self.still_since = None;
            let ask = match held {
                true => None,
                false => editor.ghost_request(GHOST_PROMPT_CHARS, suffix_chars(config)),
            };
            if let Some(ask) = ask {
                if let Some(raw) = self.recall(&ask) {
                    changed |= editor.offer_ghost(&ask, &raw);
                } else if asking.wants_a_model() {
                    if !self.warned {
                        self.warned = true;
                        editor.set_status(say!("edit.ghost-text-no-model"));
                        changed = true;
                    }
                } else {
                    send(&asking, ask);
                }
            }
        }
        changed
    }

    /// Keep `raw` as the answer to `ask`, if it gave a guess: one that gave
    /// none is asked again, for a model may answer otherwise.
    fn keep(&mut self, ask: &GhostAsk, raw: &str) {
        if cut_ghost(raw, &ask.after).is_none() {
            return;
        }
        let asked = Asked::of(ask);
        self.kept.retain(|(had, _)| *had != asked);
        self.kept.push_back((asked, raw.to_string()));
        if self.kept.len() > KEPT {
            self.kept.pop_front();
        }
    }

    /// The answer kept for `ask`, made the most recently used.
    fn recall(&mut self, ask: &GhostAsk) -> Option<String> {
        let asked = Asked::of(ask);
        let at = self.kept.iter().position(|(had, _)| *had == asked)?;
        let kept = self.kept.remove(at)?;
        let raw = kept.1.clone();
        self.kept.push_back(kept);
        Some(raw)
    }

    /// How many answers are kept: for the tests.
    #[cfg(test)]
    pub(crate) fn kept(&self) -> usize {
        self.kept.len()
    }
}

/// **A guess asked for by hand, answered before the next frame** — for the
/// keys `--keys` presses, which have no loop to wait in. Bounded by the
/// same timeouts as the worker's.
pub fn answer_at_once(editor: &mut Editor, config: &Config, composing: bool) {
    if !editor.take_ghost_wish() || composing {
        return;
    }
    let Some(ask) = editor.ghost_request(GHOST_PROMPT_CHARS, suffix_chars(config)) else {
        return;
    };
    let to = Asking::of(config);
    if to.wants_a_model() {
        editor.set_status(say!("edit.ghost-text-no-model"));
        return;
    }
    match exchange(&to, &ask, |_| true) {
        Ok(raw) => {
            editor.offer_ghost(&ask, &raw);
        }
        Err(said) => editor.set_status(failure(&to.endpoint, said)),
    }
}
