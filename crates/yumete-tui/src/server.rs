//! **Running a language server** — the process half of #53/#54 (L2).
//!
//! [`yumete_core::lsp`] is the wire: pure functions over strings, every one of
//! them tested without a server. This is everything that is *not* pure — a
//! child process, two threads, and the rule about when a file is told about.
//!
//! ## The shape
//!
//! One server per language, started the first time a file of that language is
//! really opened. Each one owns:
//!
//! - **a writer thread**, because a pipe can block, and blocking the editor on
//!   a server that has stopped reading would freeze the page under the cursor;
//! - **a reader thread**, which frames what comes back and hands over
//!   [`Notice`]s;
//! - **a stderr thread**, whose only job is to keep reading. Warning: Leaving stderr
//!   unread wedges the server the moment its pipe fills — and `rust-analyzer`
//!   is chatty. This is the failure that looks like 「it worked for a minute
//!   and then stopped」.
//!
//! ## What the editor does about it
//!
//! Two calls, both cheap, both on the event loop:
//!
//! - [`Servers::follow`] after the page has settled: start what is needed,
//!   `didOpen` a file the server has not heard of, `didChange` one that moved.
//! - [`Servers::collect`] on the way round: drain what came back into
//!   [`yumete_core::editor::Editor::set_problems`].
//!
//! Warning: **Nothing here ever blocks.** `try_recv`, `try_wait`, and a channel for
//! everything that could wait. An editor that stops because another program
//! stopped is the one outcome not worth any number of diagnostics.

use std::collections::{HashMap, HashSet};
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, TryRecvError};

use yumete_core::editor::{Editor, LspControl};
use yumete_core::lsp::{self, Notice};
use yumete_core::say;

use crate::trust::Trust;

/// How long after a change a changed file is sent (milliseconds).
///
/// The same 300 ms the 改動條 waits (`Editor::VCS_IDLE`), and for the same
/// reason: sending on every keystroke would have `rust-analyzer` re-analysing
/// a crate per character.
///
/// Warning: **這是節流，不是防抖。** 計時從「發現正文變了」那一刻起算，按鍵不重置它
/// （全樹寫 `touched` 的只有清和設兩處）——所以連續打字是**每 300 毫秒發一次，
/// 發在詞的中間**，不是「停手 300 毫秒」。這樣更好而不是更差：補全那一半正是靠
/// 打字中間發出去的那一條 `didChange` 纔問得出東西；真正的語言服務器客戶端多半連節流都沒有，
/// 每一次改動都發。
const SETTLE: std::time::Duration = std::time::Duration::from_millis(300);

/// How often the loop looks in while an answer is owed.
///
/// Warning: **Only while one is owed.** The event loop blocks on the terminal, so
/// something has to give it a deadline or a diagnostic that arrives while
/// nobody is typing waits for the next keypress to be drawn. `due_in` returns
/// `None` the moment nothing is outstanding, and an idle editor goes back to
/// blocking forever — the same bargain `vcs_due_in` makes.
const LOOK_IN: std::time::Duration = std::time::Duration::from_millis(120);

/// The `id` of the `initialize` request. One per server, and always this.
const HELLO: i64 = 1;

/// The `id` of the `shutdown` request, and always this.
///
/// Warning: **Not [`FIRST_ASK`],** nor any id a `gd`/hover/completion of the
/// session can wear: two requests must never wear the same one. Nobody reads
/// the answer at exit, so a clash would never show; the rule is the point.
const GOODBYE: i64 = 0;

/// Where the ids for everything else start.
///
/// Warning: **Not 1, and not shared with the handshake.** An answer is matched by
/// its id and nothing else, so two requests must never wear the same one —
/// and [`HELLO`] is the one id whose meaning is fixed.
const FIRST_ASK: i64 = 2;

/// One running server.
struct Server {
    /// Warning: **`None` in a test, and only there.** Everything interesting about
    /// this module is the rule 「when is a file told about」, and that rule has
    /// nothing to do with a process — so the tests hand over a pair of plain
    /// channels and read what would have gone down the pipe. A test that
    /// needed a real `rust-analyzer` would be a test nobody runs.
    child: Option<Child>,
    /// Messages out. The writer thread owns the pipe.
    to: Sender<String>,
    /// Notices in.
    from: Receiver<Notice>,
    /// Has the handshake finished? Until it has, everything else waits.
    ready: bool,
    /// What was said before the handshake finished.
    queued: Vec<String>,
    /// Which files this server has been told about.
    open: HashSet<PathBuf>,
    /// The version number `didChange` counts up.
    version: i64,
    /// **Whether a fresh round of diagnostics is still owed.**
    ///
    /// Warning: **Only diagnostics.** A request's answer is owed as long as its id
    /// is in one of the three slots below — that is what [`Server::owed`]
    /// reads. Putting both in this one flag would make `gd` wait for the
    /// next keypress: diagnostics arrive unasked, all the time, and the first
    /// one to land after the question would clear the flag, so [`Servers::due_in`]
    /// would say 「nothing outstanding」 and the loop would go back to blocking
    /// while the answer sat in the channel.
    waiting: bool,
    /// The next id to put on a request.
    next_ask: i64,
    /// **Which id was `gd`**, so its answer is told apart from every other.
    asked_where: Option<i64>,
    /// The id of the 「what comes next?」 now out, if one is (#53 ④).
    asked_next: Option<i64>,
    /// The id of the 「what is this?」 now out, if one is (#53 ③).
    ///
    /// Warning: **Its own slot, not a second use of `asked_where`.** Both questions
    /// are about the same spot and can be asked one after the other, and an
    /// answer carries only an id — one slot would make a hover answer look
    /// like a definition that had somehow lost its place.
    asked_what: Option<i64>,
    /// The id of the 「what is this?」 asked for the word the mouse pointer
    /// rests on (`[editor] mouse_hover_text`). Its own slot, so its answer
    /// goes to the pointer's panel and `Space k`'s goes where `Space k`
    /// put it.
    asked_pointer: Option<i64>,
    /// **簽名那一問發出去的號碼**。同 `asked_what`：答案回來要對得上
    /// 號，不然是上一問的殘響。
    asked_signature: Option<i64>,
    /// 簽名回空之後那一句補問的 hover。
    asked_signature_doc: Option<i64>,
    /// `gr`, `:lsp-rename` and `空格 a` now out, and a code action's command
    /// (#54). Each its own slot, for the reason `asked_what` has one.
    asked_refs: Option<i64>,
    /// `Space h`'s question.
    asked_highlights: Option<i64>,
    /// `空格 s`/`S`'s question.
    asked_symbols: Option<i64>,
    asked_rename: Option<i64>,
    /// `=`'s question.
    asked_format: Option<i64>,
    asked_actions: Option<i64>,
    /// **What this server last said was wrong, as it wrote it**, by file: a
    /// code action is asked with the ones over its span.
    raw: HashMap<PathBuf, Vec<(usize, usize, String)>>,
    /// **這一個服務器此刻開着幾件活**（`$/progress`）。
    ///
    /// Warning: **數的是服務器自己說的，不是我們猜的。** 不能問「我告訴過它的檔裏
    /// 還有沒回診斷的」——一個**工作區之外**的檔（homebrew、rustup 裏的源碼）
    /// rust-analyzer 根本不檢查，那一格會永遠不清，點就一直轉。`$/progress` 的 `begin` 與 `end`
    /// 是成對的（量過：起一次 rust-analyzer，15 開 15 關，兩秒四收場），所以它
    /// 不會卡住。
    working: HashSet<String>,
    /// 這個進程是什麽時候起來的——`ready` 之前，「忙」就是「還在啓動」。
    started: std::time::Instant,
    /// `working` 從空變成非空的那一刻，空了就清。
    working_since: Option<std::time::Instant>,
    /// **The entry's `config` as a `workspace/didChangeConfiguration`**
    /// said right after `initialized`, as helix does. The
    /// `initialize` and the reader thread have the table itself.
    configured: Option<String>,
    /// **What it said it is** (`serverInfo`): `None` until the
    /// handshake, then its name and version, either of which it may leave
    /// out. The page window asks this of tinymist.
    said_it_is: Option<(Option<String>, Option<String>)>,
    /// **The pixi environment it was started in**, by the name of its
    /// directory under `.pixi/envs/`; `None` for a program outside one
    /// ([`in_its_environment`]).
    environment: Option<String>,
    /// The commands asked for the page window whose answers are still out
    /// (`workspace/executeCommand`): the id each was asked under, and the
    /// ticket [`Servers::execute`] handed out for it.
    asked_exec: HashMap<i64, i64>,
    /// **How many times it has been handed a buffer's text** (`didOpen` and
    /// `didChange`), so a new count is new text in its hands: the page window
    /// asks for the page again when this moves.
    told: u64,
    /// **The last lines it wrote to stderr**, kept by its stderr thread and
    /// read only when it is lost: why a server died is usually the last thing
    /// it said, and nobody was looking.
    stderr_tail: Tail,
}

/// [`Server::stderr_tail`]: shared with the thread that empties the pipe.
type Tail = std::sync::Arc<std::sync::Mutex<std::collections::VecDeque<String>>>;

/// How many of a server's stderr lines are kept for the log.
const TAIL_LINES: usize = 20;

/// **一個服務器是怎麼走的**——說出口的那一句不一樣。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Gone {
    /// 管子斷了，或者進程自己退了。
    Died,
    /// 進程還活着，只是從頭到尾沒回過 `initialize`。
    Mute,
}

impl Server {
    /// **此刻在不在忙，從什麽時候起**。
    ///
    /// 兩段：握手完成之前是「啓動中」；之後看服務器自己報的 `$/progress`。
    /// 兩段都一定會結束，所以那八個點不會卡住。
    fn busy_since(&self) -> Option<std::time::Instant> {
        match self.ready {
            false => Some(self.started),
            true => self.working_since,
        }
    }
}

/// **One server watching the current file, as its hover tells it**
/// ([`Servers::facts`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    /// The command the config names it by.
    pub command: String,
    /// Its name and version as it said them (`serverInfo`), when it said
    /// more than the command already says.
    pub said: Option<String>,
    /// Whether the handshake is done.
    pub ready: bool,
    /// The program that was started.
    pub path: Option<PathBuf>,
    /// The pixi environment it runs in.
    pub environment: Option<String>,
}

/// **How the one server a language had stopped being there**, kept per
/// language for `:info` until one of its servers starts again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lost {
    /// The program would not start: its command, and what the system said.
    CannotStart { command: String, why: String },
    /// It started and never answered the handshake.
    NoAnswer(String),
    /// It exited, or its pipe broke.
    Exited(String),
    /// `:lsp-stop` put it down: the commands, as one line.
    Stopped(String),
}

impl Lost {
    /// The words `:info` and `:lsp-info` both say for it.
    pub fn in_words(&self) -> String {
        match self {
            Lost::CannotStart { command, why } => say!("file.server-cannot-start", command, why),
            Lost::NoAnswer(command) => say!("file.server-no-answer", command),
            Lost::Exited(command) => say!("file.server-exited", command),
            Lost::Stopped(command) => say!("file.server-stopped", command),
        }
    }
}

/// **Where the current file stands with its language servers**: the status
/// line's cell and `:info` both read this, so the mark and the words come
/// from one judgement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    /// No server is expected here and none runs: a language nobody
    /// configured one for, or prose with only the factory's list (a
    /// manuscript is not told its spelling checker is missing; Typst is not
    /// prose here, since its preview needs tinymist).
    Unserved,
    /// The buffer has no file yet, and a server answers about files.
    Unsaved,
    /// These run for it, in the config's order: the command, and whether the
    /// handshake is done.
    Serving(Vec<(String, bool)>),
    /// Configured, and not one of them is on this machine: the commands
    /// looked for, as the reader would type them.
    NotFound(String),
    /// Found and tried, and gone.
    Lost(Lost),
}

impl Standing {
    /// **A server belongs here and none is running** — the `?` in the cell.
    pub fn is_missing(&self) -> bool {
        matches!(self, Standing::NotFound(_) | Standing::Lost(_))
    }
}

/// Every server, and the one rule about when to talk to them.
/// **這一輪各服務器答了什麽**，攢着，等迴圈走完再一起交給編輯器（#425）。
///
/// Warning: **一個問題發給這種語言的每一個服務器。** 於是「沒什麽可說的」
/// 這句話不能誰先答空誰說——**ruff 宣稱 `hoverProvider: true` 而實際回
/// `null`**，誰先答空誰說的話它每次都搶在 pylsp 前面把「沒有」說出口。
/// 規矩是 helix 那一條：**第一個非空的答案算數，全都答空了纔說沒有。**
#[derive(Default)]
struct Heard {
    /// `Some(Some(…))` 有東西，`Some(None)` 答了說沒有，`None` 這一輪沒人答。
    told: Option<Option<lsp::Told>>,
    /// The same, of the word the mouse pointer rests on.
    pointed: Option<Option<lsp::Told>>,
    /// `gd` `gD` `gy` `gi`'s places, the first server's that found any.
    place: Option<Vec<lsp::Place>>,
    /// The items, and whether any server said its list is incomplete.
    offers: Option<(Vec<lsp::Offer>, bool)>,
    signature: Option<Option<lsp::SignatureHelp>>,
    /// 簽名回空之後那一句補問的 hover。
    signature_doc: Option<Option<lsp::Told>>,
    /// `gr`'s places, the first server's that found any (#54).
    refs: Option<Vec<lsp::Place>>,
    /// `Space h`'s spans, the first server's that found any.
    highlights: Option<Vec<lsp::Span>>,
    /// The symbol pickers' answer, the first server's that named any.
    symbols: Option<Vec<lsp::Symbol>>,
    /// A rename's edits, or what the server said in refusing.
    rename: Option<(Vec<lsp::TextEdit>, Option<String>)>,
    /// `=`'s edits, or what the server said in refusing.
    format: Option<(Vec<lsp::TextEdit>, Option<String>)>,
}

impl Heard {
    fn what_is_it(&mut self, told: Option<lsp::Told>) {
        // 已經收到一個有東西的了，後來的空答案不許蓋掉它。
        if matches!(self.told, Some(Some(_))) {
            return;
        }
        self.told = Some(told);
    }

    fn what_is_pointed_at(&mut self, told: Option<lsp::Told>) {
        if matches!(self.pointed, Some(Some(_))) {
            return;
        }
        self.pointed = Some(told);
    }

    fn where_is_it(&mut self, places: Vec<lsp::Place>) {
        if self.place.as_ref().is_some_and(|had| !had.is_empty()) {
            return;
        }
        self.place = Some(places);
    }

    fn signature(&mut self, one: Option<lsp::SignatureHelp>) {
        if matches!(self.signature, Some(Some(_))) {
            return;
        }
        self.signature = Some(one);
    }

    fn signature_doc(&mut self, told: Option<lsp::Told>) {
        if matches!(self.signature_doc, Some(Some(_))) {
            return;
        }
        self.signature_doc = Some(told);
    }

    fn references(&mut self, places: Vec<lsp::Place>) {
        if self.refs.as_ref().is_some_and(|had| !had.is_empty()) {
            return;
        }
        self.refs = Some(places);
    }

    fn highlights(&mut self, spans: Vec<lsp::Span>) {
        if self.highlights.as_ref().is_some_and(|had| !had.is_empty()) {
            return;
        }
        self.highlights = Some(spans);
    }

    fn symbols(&mut self, symbols: Vec<lsp::Symbol>) {
        if self.symbols.as_ref().is_some_and(|had| !had.is_empty()) {
            return;
        }
        self.symbols = Some(symbols);
    }

    fn renamed(&mut self, edits: Vec<lsp::TextEdit>, error: Option<String>) {
        if self.rename.as_ref().is_some_and(|(had, _)| !had.is_empty()) {
            return;
        }
        self.rename = Some((edits, error));
    }

    fn formatted(&mut self, edits: Vec<lsp::TextEdit>, error: Option<String>) {
        if self.format.as_ref().is_some_and(|(had, _)| !had.is_empty()) {
            return;
        }
        self.format = Some((edits, error));
    }

    fn next_up(&mut self, offers: Vec<lsp::Offer>, incomplete: bool) {
        if self.offers.as_ref().is_some_and(|(had, _)| !had.is_empty()) {
            return;
        }
        self.offers = Some((offers, incomplete));
    }

    /// 交給編輯器。**還有人沒回話的那一種就先不說**——再等一輪。
    fn settle(self, servers: &Servers, editor: &mut Editor) {
        let waiting = |pick: fn(&Server) -> Option<i64>| {
            servers
                .running
                .values()
                .any(|server| pick(server).is_some())
        };
        match self.told {
            Some(Some(text)) => editor.show_hover(text),
            Some(None) if !waiting(|s| s.asked_what) => editor.no_hover(),
            _ => {}
        }
        match self.place {
            Some(places) if !places.is_empty() => {
                editor.take_definition_query();
                editor.show_places(places);
            }
            Some(_) if !waiting(|s| s.asked_where) => {
                // **還在建索引的時候那句空答案不算數**。
                // rust-analyzer 在 `rustAnalyzer/Fetching` 期間對
                // `textDocument/definition` 回的是一個**空數組**，而它和「這個
                // 東西哪兒都沒寫」長得一模一樣。`ask` 那一頭的閘攔不住第一問：
                // 問話發出去的那一趟，服務器的 `$/progress begin` 還躺在管子裏
                // 沒收上來，於是那一刻它看上去並不忙。
                //
                // 所以判準挪到這裏——答案回來的時候忙不忙是知道的。忙就把問話
                // 留着，`ask` 等它閒下來自己再問一次。
                match servers.busy_since(editor).is_some() {
                    true => editor.set_status(say!("lsp.server-starting")),
                    false => {
                        editor.take_definition_query();
                        editor.no_definition();
                    }
                }
            }
            _ => {}
        }
        match self.offers {
            Some((offers, incomplete)) if !offers.is_empty() => {
                editor.show_offers(offers, incomplete)
            }
            Some(_) if !waiting(|s| s.asked_next) => editor.show_offers(Vec::new(), false),
            _ => {}
        }
        match self.signature {
            Some(Some(one)) => editor.show_signature(Some(one)),
            Some(None) if !waiting(|s| s.asked_signature) => editor.show_signature(None),
            _ => {}
        }
        // **回退那一句**：只取正文第一段，答空就什麼都不畫。
        if let Some(Some(told)) = self.signature_doc {
            editor.show_signature_from_doc(told);
        }
        match self.refs {
            Some(places) if !places.is_empty() => editor.show_references(places),
            Some(_) if !waiting(|s| s.asked_refs) => editor.show_references(Vec::new()),
            _ => {}
        }
        match self.highlights {
            Some(spans) if !spans.is_empty() => editor.show_highlights(spans),
            Some(_) if !waiting(|s| s.asked_highlights) => editor.show_highlights(Vec::new()),
            _ => {}
        }
        match self.symbols {
            Some(symbols) if !symbols.is_empty() => editor.show_symbols(symbols),
            Some(_) if !waiting(|s| s.asked_symbols) => editor.show_symbols(Vec::new()),
            _ => {}
        }
        match self.rename {
            Some((edits, _)) if !edits.is_empty() => editor.renamed(edits, None),
            Some((_, error)) if !waiting(|s| s.asked_rename) => editor.renamed(Vec::new(), error),
            _ => {}
        }
        match self.format {
            Some((edits, _)) if !edits.is_empty() => editor.formatted(edits, None),
            Some((_, error)) if !waiting(|s| s.asked_format) => editor.formatted(Vec::new(), error),
            _ => {}
        }
    }
}

pub struct Servers {
    /// **The code actions gathered so far** (#54): every server is asked, and
    /// the picker opens once the last one has answered, with all of them.
    gathered: Vec<lsp::Action>,
    /// The prose kinds the config names a server for.
    prose: HashSet<&'static str>,
    /// A `空格 a` is out and its picker not yet shown.
    asking_actions: bool,
    /// **命令名 → 那個服務器**（#425），不是語言名。
    ///
    /// 一種語言跑得了好幾個：Python 常見的是 `ruff` 挑毛病、`pylsp` 講文檔。
    /// 哪幾個歸哪一種語言記在 [`Servers::serving`]。
    running: HashMap<String, Server>,
    /// **一種語言此刻跑着哪幾個**，按配置裏寫的次序（#425）。
    serving: HashMap<String, Vec<String>>,
    /// Languages that could not be started, so the editor says so once.
    failed: HashSet<String>,
    /// **Programs written off**: one that never answered, exited before it
    /// answered, or kept exiting soon after it started. Not started again
    /// for any language until `:lsp-restart`.
    ///
    /// Why a language has no server asks this too ([`Servers::none_can_start`]).
    ///
    /// Warning: **By program as well as by language.** A language that still
    /// has another server is not in `failed`, and a shared checker
    /// (`[lsp."*"]`) stands beside every language's own, so without this a
    /// broken one would be started again on every turn of the loop.
    written_off: HashSet<String>,
    /// How many times running each program has ended within [`Servers::SOON`]
    /// of starting, having answered.
    short_lived: HashMap<String, u32>,
    /// **Which running servers are a project folder's own copy**, and the
    /// folder: the ones that go down when the folder may no longer run its
    /// programs. One found on `PATH` is not here, wherever it lies.
    theirs: HashMap<String, PathBuf>,
    /// **Languages `:lsp-stop` put down**: not started again by opening a
    /// file, only by `:lsp-restart`. A stop that the next keystroke undid
    /// would be no stop at all.
    stopped: HashSet<String>,
    /// **Languages whose configured servers are on nobody's path**, as
    /// [`Servers::follow`] last found: it looks every turn, so a server
    /// installed mid-session clears its language here.
    missing: HashSet<String>,
    /// How each language's last server went, until one starts again
    /// ([`Standing::Lost`]).
    gone: HashMap<String, Lost>,
    /// **哪幾個語言已經說過「這臺機器上沒有」了**——一個語言只說一次。
    told_about: HashSet<String>,
    /// 每個起來了的服務器，那個可執行檔到底在哪——`:diagnostics-all` 頂上那一行要說。
    found: HashMap<String, PathBuf>,
    /// **Which project folders may run their own copy of a server**
    /// ([`crate::trust`]): this session's answers over the kept record.
    trust: crate::trust::Answers,
    /// Whether git's reading calls have been told the folders the record
    /// trusts ([`Servers::mind_the_filters`]): once, at the first turn.
    told_git: bool,
    /// The buffer revision each open file was last sent at, so a file is not
    /// re-sent for a keystroke that changed nothing.
    sent: HashMap<PathBuf, u64>,
    /// **How many times each open file had been saved when we last said so.**
    ///
    /// A save is news the text alone does not carry: rust-analyzer answers out
    /// of two mouths, its own analysis (which follows every keystroke) and
    /// `cargo check` (which runs on `didSave` and nothing else). Without the
    /// save the second mouth is never woken, and a deleted line's `(rustc)`
    /// diagnostic stays on the page as the last check's stale answer.
    saved: HashMap<PathBuf, u64>,
    /// **Which server each file was told to.**
    ///
    /// Warning: `sent`/`saved`/`waiting_on` 是全局的，而 `running` 是按語言分的——
    /// 少了這一格，rust-analyzer 一崩就會把 `.go` 的診斷也從頁面上抹掉，把
    /// gopls 的 `sent` 也清空（於是下一趟白發一條 `didSave`，讓它整跑一次
    /// 檢查），而 `waiting_on` 裏那個死掉的服務器的路徑永遠清不掉——「分析中」
    /// 這一整場就再也收不回去了。
    whose: HashMap<PathBuf, &'static str>,
    /// What the servers said of the word the mouse pointer rests on, until
    /// the loop takes it ([`Servers::take_pointed`]).
    pointed: Option<Option<lsp::Told>>,
    /// When the current buffer last changed, for the settle above.
    touched: Option<std::time::Instant>,
    /// **Which files have been told to a server but never answered about.**
    ///
    /// That gap is the cold start: `rust-analyzer` reads the whole crate
    /// before it says anything, which on a real project is ten or twenty
    /// seconds of an editor that looks broken, so the status line says so
    /// while it waits.
    ///
    /// Warning: **Only until the first answer**, and per file. After that a re-read
    /// is milliseconds, and a line that flickered 「分析中」 on every keystroke
    /// would be noise where a status line is the scarcest thing on the page.
    waiting_on: HashSet<PathBuf>,
    /// **從什麽時候起在等**——轉圈那八個點要它（`spinner::frame`）。
    ///
    /// `waiting_on` 空了就清掉。Warning: **不是每次加一個檔都重設**：一直在等的
    /// 時候重設會讓那幾個點停在第一格上，而它要說的正是「還在轉」。
    /// How long that settle is. A field rather than the constant so a test can
    /// take it to zero instead of sleeping.
    settle: std::time::Duration,
    /// What to put on the status line, once.
    pub says: Option<String>,
    /// **The editor was given something to draw without a server's answer**:
    /// a symbol picker's fallback rows. The loop draws again,
    /// as it does after an answer, or they wait for the next key.
    pub filled: bool,
    /// **Rung by a server's reader thread when an answer arrives.**
    ///
    /// Looking only every [`LOOK_IN`] while something is owed would bring a
    /// completion list up as much as 120 ms after the server had sent it.
    /// Only answers ring: `$/progress` and diagnostics can come by the hundred
    /// a second, and those still wait for the next look.
    doorbell: Option<Doorbell>,
    /// **The page window's answers**, by the ticket it asked under, until it
    /// takes them ([`Servers::take_executed`]): what the command answered,
    /// or what the server said in refusing. At most [`EXECUTED_KEPT`], the
    /// oldest let go: a window closed while its page was being made never
    /// takes its answer, and each is a page's picture.
    executed: HashMap<i64, Result<Option<lsp::Executed>, String>>,
    /// The next ticket [`Servers::execute`] hands out. Not the request's id,
    /// which starts again with each server: a ticket is never handed out
    /// twice, so an answer kept from a server that has since restarted
    /// cannot answer a request made of the new one.
    next_ticket: i64,
}

/// How many of the page window's answers are kept untaken.
const EXECUTED_KEPT: usize = 8;

/// See [`Servers::ring_on_answers`].
pub type Doorbell = std::sync::Arc<dyn Fn() + Send + Sync>;

impl Default for Servers {
    fn default() -> Servers {
        Servers {
            gathered: Vec::new(),
            prose: HashSet::new(),
            asking_actions: false,
            doorbell: None,
            running: HashMap::new(),
            serving: HashMap::new(),
            failed: HashSet::new(),
            written_off: HashSet::new(),
            short_lived: HashMap::new(),
            theirs: HashMap::new(),
            stopped: HashSet::new(),
            missing: HashSet::new(),
            gone: HashMap::new(),
            told_about: HashSet::new(),
            found: HashMap::new(),
            trust: crate::trust::Answers::default(),
            told_git: false,
            sent: HashMap::new(),
            saved: HashMap::new(),
            whose: HashMap::new(),
            touched: None,
            waiting_on: HashSet::new(),
            settle: SETTLE,
            says: None,
            filled: false,
            executed: HashMap::new(),
            next_ticket: 1,
            pointed: None,
        }
    }
}

/// **問不出去的理由，以及它會不會自己過去。**
///
/// `for_now` ＝ 再等一下就問得出去（服務器正在起）。這一種的問話要**留着**，不然
/// 人在握手那一兩秒裏按的 `空格 k` 就永遠沒有答案。
struct Cannot {
    word: String,
    for_now: bool,
}

impl Servers {
    /// **Only the factory's list for this language, and nothing from
    /// `[lsp."*"]`** — the reader asked for no server here.
    fn factory_only(config: &yumete_config::Config, language: &str) -> bool {
        config.lsp.get(language) == yumete_config::factory_servers().get(language)
            && !config.every_language_serves(language)
    }

    /// **Which program answers for this language**, or `None` for 「none」.
    ///
    /// A language may name several candidates and **the first one installed
    /// wins** — python has no single obvious answer (helix lists five), so
    /// filling one in would be guessing on the reader's behalf and making them
    /// pay for the guess every time they open a `.py`.
    ///
    /// Warning: **An empty command is 「not this language」**, which is how a reader
    /// turns off one of the ones that come filled in — so it is not the same
    /// as a missing entry.
    fn named<'a>(
        config: &'a yumete_config::Config,
        language: &str,
        from: Option<&Path>,
    ) -> Option<&'a yumete_config::Server> {
        Self::all_named(config, language, from).into_iter().next()
    }

    /// **這臺機器上，這種語言配了而且找得到的**那幾個，按配置的次序（#425）。
    ///
    /// Warning: **不是「頭一個」。** 一種語言跑得了好幾個，各答各的一半：
    /// Python 常見的是 `ruff` 挑毛病、`pylsp` 講文檔。只取第一個的話，配了兩個
    /// 也只起得來一個。
    fn all_named<'a>(
        config: &'a yumete_config::Config,
        language: &str,
        from: Option<&Path>,
    ) -> Vec<&'a yumete_config::Server> {
        config
            .servers(language)
            .into_iter()
            .filter(|s| on_the_path(&s.command, from))
            .collect()
    }

    /// 這種語言此刻跑着的那幾個命令名，按配置的次序。
    fn serving(&self, language: &str) -> Vec<String> {
        self.serving.get(language).cloned().unwrap_or_default()
    }

    /// 這種語言的頭一個服務器。
    ///
    /// Warning: **問話這幾支眼下只問它**（#425 第一步）。診斷是服務器自己推過來
    /// 的，每一個都推，所以那一半已經齊了；而問話要等答案，一個問題發給兩個服
    /// 務器就有兩個答案要對——那一半分開做，見 §5.43。
    fn first_for(&self, language: &str) -> Option<String> {
        self.serving.get(language)?.first().cloned()
    }

    /// **從哪個目錄開始往上爬**——被編輯的那個檔所在的地方。
    ///
    /// 沒有檔（還沒存盤）就從項目根起：那時服務器本來也起不來（見
    /// [`Servers::why_it_cannot_ask`] 的第三條），但別的問話還要一個答案。
    fn look_from(editor: &Editor) -> PathBuf {
        editor
            .current_buffer()
            .path()
            .and_then(|p| p.parent())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| editor.lsp_root())
    }

    /// The language a buffer is, as LSP spells it — `None` for prose.
    ///
    /// Warning: **Only real code.** Markdown, Typst and 文本 have language servers in
    /// the world, but this editor *is* the tool for those, and starting a
    /// second opinion about a manuscript is not what anybody asked for.
    fn language_of(&self, editor: &Editor) -> Option<&'static str> {
        use yumete_core::syntax::Syntax;
        match editor.current_buffer().syntax() {
            Syntax::Code(language) => Some(language.name()),
            // **Prose only when asked for**: a writer who names a
            // server for Markdown, Typst or plain text — harper-ls, ltex —
            // gets its spelling and grammar; nobody else hears a word about
            // servers on a manuscript.
            Syntax::Markdown if self.prose.contains("markdown") => Some("markdown"),
            Syntax::Typst if self.prose.contains("typst") => Some("typst"),
            Syntax::Text if self.prose.contains("text") => Some("text"),
            _ => None,
        }
    }

    /// **Whether this file's language has a server on this machine**: the
    /// language when one of its servers is found, `None` when the file wants
    /// none or none is installed — marked missing then, and said once.
    ///
    /// Split from [`Servers::follow`] so the frame drawn before `follow` first
    /// runs can carry the `?` too: at launch that frame stays up while the
    /// language data loads, and a cell that is blank there and `?` a second
    /// later says something it does not mean. It looks and starts nothing.
    pub fn find(
        &mut self,
        editor: &Editor,
        config: &yumete_config::Config,
    ) -> Option<&'static str> {
        self.prose = ["markdown", "typst", "text"]
            .into_iter()
            .filter(|kind| !config.servers(kind).is_empty())
            .collect();
        let language = self.language_of(editor)?;
        if Self::named(config, language, Some(&Self::look_from(editor))).is_some() {
            self.missing.remove(language);
            return Some(language);
        }
        self.missing.insert(language.to_string());
        // **打開的那一刻就說，別等人問**。默默 `return` 的話，讀者打開 `.py`
        // 什麽都不知道，一直到按 `空格 k` 纔撞上。
        //
        // Warning: **每個語言只說一次**。這是一件關於這臺機器的事實，
        // 不是一個事件——一個項目裏切五個 `.py` 就罵五遍，會把狀態欄上別的話
        // 全蓋掉。同 `lsp.cannot-start` 那一條的理由。
        // A text file with only the factory's list says nothing: a writer
        // never asked for a server, and every chapter would open with
        // 「not installed」.
        if self.told_about.insert(language.to_string())
            && !(matches!(language, "markdown" | "typst" | "text")
                && Self::factory_only(config, language))
        {
            // The factory's list is nobody's spelling to check.
            let factory = Self::factory_only(config, language);
            let wanted = config.servers(language);
            self.says = Some(match wanted.is_empty() {
                false if factory => {
                    say!("lsp.not-installed-factory", Self::the_names(&wanted))
                }
                false => say!("lsp.not-installed", Self::the_names(&wanted)),
                true => say!("lsp.no-server-configured", language),
            });
        }
        None
    }

    /// **One turn of the loop**: what the reader said about the servers
    /// (`:lsp-restart`, `:lsp-stop`, `:lsp-info`, an answer about a folder),
    /// then what the current file needs.
    ///
    /// Warning: **The word before the look.** An answer about a folder is
    /// kept before [`Servers::follow`] looks at that folder again, or it
    /// would find the folder still unanswered for and put the question
    /// straight back over the answer, to be answered by the next key typed.
    pub fn turn(&mut self, editor: &mut Editor, config: &yumete_config::Config) {
        if let Some(control) = editor.take_lsp_control() {
            self.obey(control, editor, config);
        }
        self.follow(editor, config);
        self.mind_the_filters(editor);
        self.forget_closed_files(editor);
    }

    /// **The folders answering for settings that have git run a filter**,
    /// of the repositories the editor reads for the current file: the one the file is in,
    /// and the one the working directory is in (the changed-files list and
    /// the commit list are asked of that one).
    fn filters_here(editor: &Editor) -> Vec<yumete_core::vcs::OwnFilters> {
        let mut found: Vec<yumete_core::vcs::OwnFilters> = Vec::new();
        for dir in [Self::look_from(editor), editor.working_dir()] {
            for own in yumete_core::vcs::own_filters(&dir) {
                if !found.iter().any(|known| known.folder == own.folder) {
                    found.push(own);
                }
            }
        }
        found
    }

    /// **A repository's own git filters wait for the word about its
    /// folder** ([`yumete_core::vcs::OwnFilters`]): git's reading calls are
    /// told what has been said about each folder they read here, and a
    /// folder nobody has spoken about is asked about, with the question a
    /// project's own server is asked with.
    ///
    /// The core holds the filters back until it is told otherwise, so
    /// nothing runs before this has looked. What it read under an older
    /// word (the marks beside the lines, who committed each) is read again
    /// when the word changes.
    fn mind_the_filters(&mut self, editor: &mut Editor) {
        let record = editor.kept_file(crate::trust::FILE);
        if !std::mem::replace(&mut self.told_git, true) {
            for folder in record
                .iter()
                .flat_map(|file| crate::trust::trusted_in(file))
            {
                yumete_core::vcs::let_filters_run(&folder, true);
            }
        }
        let mut changed = false;
        for own in Self::filters_here(editor) {
            let said = self.trust.of(&own.folder, record.as_deref());
            changed |= yumete_core::vcs::let_filters_run(&own.folder, said == Trust::Trusted);
            if said == Trust::Unknown {
                editor.ask_about_a_repositorys_filters(
                    &own.programs,
                    &own.folder,
                    &crate::trust::shown(&own.folder),
                );
            }
        }
        if changed {
            editor.refresh_vcs(true);
            editor.refresh_blame(true);
        }
    }

    /// **The folders `:workspace-trust` and its two siblings speak about**
    /// when typed with no question standing: the one that keeps a program
    /// of the current file's, then each whose settings have git run a
    /// filter.
    fn folders_here(&mut self, editor: &Editor, config: &yumete_config::Config) -> Vec<PathBuf> {
        let mut folders: Vec<PathBuf> = self
            .project_program(editor, config)
            .map(|(_, folder)| folder)
            .into_iter()
            .collect();
        for own in Self::filters_here(editor) {
            if !folders.contains(&own.folder) {
                folders.push(own.folder);
            }
        }
        folders
    }

    /// Start, open, and update — everything that depends on where the cursor
    /// is. Called once a turn, after the keys have been handled.
    pub fn follow(&mut self, editor: &mut Editor, config: &yumete_config::Config) {
        let found = self.find(editor, config);
        let Some(path) = editor.current_buffer().path().map(Path::to_path_buf) else {
            // An unsaved buffer has no URI, and a server answers about files.
            return;
        };
        // **A file whose language changed (`:syntax`) is closed wherever it
        // was open**, and opened again below under its new name by whoever
        // serves that, if anybody does.
        if self.whose.get(&path).is_some_and(|was| Some(*was) != found) {
            for (name, server) in self.running.iter_mut() {
                if server.open.remove(&path) {
                    server.say(lsp::did_close(&path));
                    // What it said about the file goes with the close: few
                    // servers take their own complaints back on it.
                    editor.set_problems(path.clone(), name.clone(), Vec::new());
                }
            }
            self.whose.remove(&path);
            self.sent.remove(&path);
            self.saved.remove(&path);
            self.waiting_on.remove(&path);
        }
        let Some(language) = found else {
            return;
        };
        // A prose file with a server gets the diagnostics lane.
        if matches!(language, "markdown" | "typst" | "text") {
            editor.mark_served(path.clone());
        }
        // **配了幾個就起幾個**（#425）：一種語言跑得了好幾個，各答各的一半。
        if !self.failed.contains(language) && !self.stopped.contains(language) {
            let here = Self::look_from(editor);
            for named in Self::all_named(config, language, Some(&here)) {
                // **One program, one process**: a server already running for
                // another language (`[lsp."*"]`'s checker, or `asm-lsp` for
                // both assemblers) is told this language's files too.
                if self.running.contains_key(&named.command) {
                    let mine = self.serving.entry(language.to_string()).or_default();
                    if !mine.contains(&named.command) {
                        mine.push(named.command.clone());
                    }
                    continue;
                }
                if self.written_off.contains(&named.command) {
                    continue;
                }
                let from = Some(here.as_path());
                let record = editor.kept_file(crate::trust::FILE);
                let trust = |folder: &Path| self.trust.of(folder, record.as_deref());
                let at = match locate(&named.command, from, trust) {
                    Located::At(at) => at,
                    Located::Missing => continue,
                    // **Asked before it starts, never after**: nothing of the
                    // project's runs until the reader has said it may. The
                    // answer comes back as an `LspControl` ([`Servers::obey`]).
                    Located::Ask {
                        at,
                        folder,
                        fallback,
                    } => {
                        editor.ask_about_a_project_program(
                            &named.command,
                            &crate::trust::shown(&at),
                            &folder,
                            &crate::trust::shown(&folder),
                            || crate::trust::tracked(&at),
                            fallback.is_some(),
                        );
                        continue;
                    }
                };
                // **用的是項目裏那一個就說一句**。Warning: 不
                // 寫目錄——狀態欄那一行很貴，完整路徑在 `:diagnostics-all` 頂上
                // 那一行。
                let mine = !std::env::var_os("PATH")
                    .map(|path| {
                        std::env::split_paths(&path).any(|dir| dir.join(&named.command) == at)
                    })
                    .unwrap_or(false);
                match start(named, editor, &at, self.doorbell.clone()) {
                    Ok(server) => {
                        self.gone.remove(language);
                        self.running.insert(named.command.clone(), server);
                        self.serving
                            .entry(language.to_string())
                            .or_default()
                            .push(named.command.clone());
                        // `:diagnostics-all` 頂上那一行：名字　路徑　狀態。路徑
                        // 相對項目根，同那張單子上檔名的規矩——絕對路徑九十個
                        // 字符，讀不了。
                        let root = editor.project_root();
                        let short = at.strip_prefix(&root).unwrap_or(&at);
                        editor.note_the_server(Some(say!(
                            "lsp.where-it-is",
                            named.command,
                            short.display(),
                            say!("lsp.ready")
                        )));
                        if let Some((copy, folder)) =
                            in_the_project(&named.command, from).filter(|(copy, _)| *copy == at)
                        {
                            if !is_paths_own(&named.command, &copy) {
                                self.theirs.insert(named.command.clone(), folder);
                            }
                        }
                        self.found.insert(named.command.clone(), at);
                        if mine {
                            self.says = Some(say!("lsp.from-the-project", named.command));
                        }
                    }
                    Err(why) => {
                        // Warning: **Said once, and never again.** A missing
                        // `rust-analyzer` is a fact about the machine, not an
                        // event, and repeating it every keystroke would bury
                        // every other thing the status line has to say.
                        //
                        // Warning: **記在語言上，所以一個起不來就不再試這一種語言的任何一個**——多服
                        // 務器下它偏保守：寧可少起一個，也不要每一幀重試一個起不來的。
                        self.failed.insert(language.to_string());
                        self.gone.insert(
                            language.to_string(),
                            Lost::CannotStart {
                                command: named.command.clone(),
                                why: why.to_string(),
                            },
                        );
                        yumete_core::diag::note(
                            "lsp",
                            &format!(
                                "{} ({language}) could not start: {why}\n{}",
                                named.command,
                                at.display()
                            ),
                        );
                        self.says = Some(say!("lsp.cannot-start", named.command, why));
                    }
                }
            }
        }
        // **正文發給這種語言的每一個服務器**（#425）：它們各自守着自己那份
        // 副本，少發一個，那一個就按舊正文去數行列。
        let revision = editor.current_buffer().revision();
        let known = self.sent.get(&path).copied();
        let saves = editor.current_buffer().saves();
        let mine = self.serving(language);
        if mine.is_empty() {
            return;
        }
        if known == Some(revision) {
            // **A server that came later is told the file as it stands**: one
            // started again, or a shared one only now serving this language,
            // has never had this file opened, whatever the others know.
            let untold: Vec<&String> = mine
                .iter()
                .filter(|name| {
                    self.running
                        .get(*name)
                        .is_some_and(|server| !server.open.contains(&path))
                })
                .collect();
            if !untold.is_empty() {
                let text = editor.current_buffer().rope().to_string();
                for name in untold {
                    let Some(server) = self.running.get_mut(name) else {
                        continue;
                    };
                    server.version += 1;
                    server.open.insert(path.clone());
                    server.say(lsp::did_open(
                        &path,
                        language_id(language),
                        server.version,
                        &text,
                    ));
                    server.told += 1;
                    server.waiting = true;
                }
            }
            // The text is as told. **A save still has to be told**, and told
            // *after* the text it saved — so it waits here, one turn behind
            // the `didChange` above, rather than racing it.
            if self.saved.get(&path).copied() != Some(saves) {
                self.saved.insert(path.clone(), saves);
                for name in &mine {
                    if let Some(server) = self.running.get_mut(name) {
                        server.say(lsp::did_save(&path));
                        server.waiting = true;
                    }
                }
            }
            return;
        }
        // **Wait for the typing to stop.** `touched` is reset by every change,
        // so this fires once, 300 ms after the last one.
        //
        // Warning: **有一句補全的問題等著的時候不節流**：補全要即時出來，不能像
        // 文檔那樣晚三百毫秒。
        // 補全與簽名那兩問要等服務器先收到剛打的那一個字母（見 [`Self::ask_next`]），
        // 所以節流的那三百毫秒整條加在單子前面。這一句是「人剛打了一個字母、
        // 正等著單子」的唯一時刻，而真正的語言服務器客戶端本來就每一次改動都發
        // （見 [`SETTLE`] 那段）——打字中那一暫不節流，其餘照舊。
        let urgent = editor.completion_is_waiting() || editor.signature_is_waiting();
        match known {
            None => {}
            Some(_) if urgent => self.touched = None,
            Some(_) => {
                let now = std::time::Instant::now();
                match self.touched {
                    Some(at) if now.duration_since(at) >= self.settle => self.touched = None,
                    Some(_) => return,
                    None => {
                        self.touched = Some(now);
                        return;
                    }
                }
            }
        }
        let text = editor.current_buffer().rope().to_string();
        for name in &mine {
            let Some(server) = self.running.get_mut(name) else {
                continue;
            };
            server.version += 1;
            let message = match server.open.contains(&path) {
                false => {
                    server.open.insert(path.clone());
                    lsp::did_open(&path, language_id(language), server.version, &text)
                }
                true => lsp::did_change(&path, server.version, &text),
            };
            server.say(message);
            server.told += 1;
            server.waiting = true;
        }
        // 第一次告訴它們這個檔，就開始等；答過一次之後不再說（見 `waiting_on`）。
        if known.is_none() {
            // Opened, not saved by us — so the first save the reader makes is
            // the first one that counts.
            self.saved.insert(path.clone(), saves);
            self.waiting_on.insert(path.clone());
            // Warning: **這裏不給那八個點開「在忙」**：那一格要等這個檔的診斷纔清，
            // 而工作區之外的檔永遠等不到。見 [`Servers::busy_since`]。
        }
        self.whose.insert(path.clone(), language);
        self.sent.insert(path, revision);
    }

    /// **這個緩衝區的服務器此刻在不在忙**，`None` ＝ 沒在忙，或者這種語言根本
    /// 沒有服務器（那時一個點都不該畫）。
    ///
    /// 給轉圈那八個點用（`crate::spinner`）。
    ///
    /// Warning: **不能問「我告訴過服務器的檔裏還有沒回診斷的」，也不能是全局一格。**
    /// 兩個毛病：
    ///
    /// 1. **永遠不清。** 一個**工作區之外**的檔（`gd` 跳進 homebrew 或 rustup
    ///    裏的源碼）rust-analyzer 根本不檢查，它那一份診斷永遠不來——那一格
    ///    於是永遠開着，點一直轉。
    /// 2. **串到每一個緩衝區。** 一格全局的旗子，一個檔卡住，別的檔全跟着轉。
    ///
    /// 所以問的是服務器自己說的 `$/progress`（helix 也是這一條），外加「握手還
    /// 沒完成」那一小段；兩段都一定會結束。而且只算**這個緩衝區那種語言**的服
    /// 務器。
    /// **哪幾個服務器在看着眼前這一份**，以及各自起來了沒有（`:info`）。
    ///
    /// 名字是**命令名**，不是語言名：一種語言跑得了好幾個（#425），而「誰在服務
    /// 這一份」問的就是那幾個程序。`ready` ＝ 握完手了，問得了問題。
    pub fn watching(&self, editor: &Editor) -> Vec<(String, bool)> {
        let Some(language) = self.language_of(editor) else {
            return Vec::new();
        };
        self.serving(language)
            .into_iter()
            .map(|name| {
                let ready = self.running.get(&name).is_some_and(|s| s.ready);
                (name, ready)
            })
            .collect()
    }

    /// **What is known of each server watching the current file**, for the
    /// status line's hover: what it said it is, whether the handshake is
    /// done, the program that was started and the environment it runs in.
    pub fn facts(&self, editor: &Editor) -> Vec<Facts> {
        let Some(language) = self.language_of(editor) else {
            return Vec::new();
        };
        self.serving(language)
            .into_iter()
            .filter_map(|command| {
                let server = self.running.get(&command)?;
                let said = server.said_it_is.as_ref().and_then(|(name, version)| {
                    let name = name.as_deref().unwrap_or(&command);
                    match version.as_deref().filter(|v| !v.is_empty()) {
                        Some(version) => Some(format!("{name} {version}")),
                        None => name.ne(&command).then(|| name.to_string()),
                    }
                });
                Some(Facts {
                    path: self.found.get(&command).cloned(),
                    said,
                    ready: server.ready,
                    environment: server.environment.clone(),
                    command,
                })
            })
            .collect()
    }

    /// **Where the current file stands** ([`Standing`]).
    ///
    /// Nothing here looks at the disk: whether a command is installed is what
    /// [`Self::follow`] last found, so this is cheap enough to ask every turn.
    pub fn standing(&self, editor: &Editor, config: &yumete_config::Config) -> Standing {
        let Some(language) = self.language_of(editor) else {
            return Standing::Unserved;
        };
        let running = self.watching(editor);
        if !running.is_empty() {
            return Standing::Serving(running);
        }
        let wanted = config.servers(language);
        if wanted.is_empty() {
            return Standing::Unserved;
        }
        // The rule `follow` keeps for its 「not installed」: a manuscript with
        // only the factory's list was never promised a server.
        if matches!(language, "markdown" | "text") && Self::factory_only(config, language) {
            return Standing::Unserved;
        }
        if self.missing.contains(language) {
            return Standing::NotFound(Self::the_names(&wanted));
        }
        if editor.current_buffer().path().is_none() {
            return Standing::Unsaved;
        }
        if let Some(lost) = self.gone.get(language) {
            return Standing::Lost(lost.clone());
        }
        if self.none_can_start(editor, &wanted) {
            return Standing::NotFound(Self::the_names(&wanted));
        }
        // Found and not yet started: `follow` starts it this turn.
        Standing::Serving(
            wanted
                .iter()
                .filter(|s| !s.command.is_empty())
                .map(|s| (s.command.clone(), false))
                .take(1)
                .collect(),
        )
    }

    pub fn busy_since(&self, editor: &Editor) -> Option<std::time::Instant> {
        let language = self.language_of(editor)?;
        self.serving(language)
            .iter()
            .filter_map(|name| self.running.get(name))
            .filter_map(Server::busy_since)
            .min()
    }

    /// **握手等這麼久就不等了**。見 `collect` 裏那一段的理由。
    ///
    /// Warning: **這個數寫進了 `lsp.no-answer` 那句話裏**（當參數傳，不是另寫一遍），
    /// 所以改它不會讓屏幕上那句話說謊。
    const HANDSHAKE_GRACE: std::time::Duration = std::time::Duration::from_secs(10);

    /// **A file that is not open any more is not our business any more.**
    ///
    /// Warning: 關掉的檔要 `lsp::did_close`。不說的話，服務器照舊分析它、照舊
    /// 推它的診斷，而 `Problems` 是按路徑存的——`:diagnostics-all` 會一直列着
    /// 一個早就關掉的檔。
    ///
    /// 走在 [`Self::follow`] 之後：那一支剛把當前這個檔說出去，這一支再看還有
    /// 誰不在了。
    pub fn forget_closed_files(&mut self, editor: &mut Editor) {
        let open: HashSet<PathBuf> = editor.buffer_paths().into_iter().collect();
        let gone: Vec<PathBuf> = self
            .whose
            .keys()
            .filter(|path| !open.contains(*path))
            .cloned()
            .collect();
        for path in gone {
            if let Some(language) = self.whose.remove(&path) {
                // 開的時候告訴了每一個，關的時候也得告訴每一個（#425）。
                for name in self.serving(language) {
                    if let Some(server) = self.running.get_mut(&name) {
                        server.open.remove(&path);
                        server.say(lsp::did_close(&path));
                    }
                }
            }
            editor.forget_problems(&path);
            self.sent.remove(&path);
            self.saved.remove(&path);
            self.waiting_on.remove(&path);
        }
    }

    /// **Send the `gd` question, if the editor has one waiting** (#53 ②).
    ///
    /// Separate from [`Self::follow`] because it is a *request*: it wants an
    /// answer, and the answer has to be told from every other one the server
    /// sends. The id is remembered here; [`Self::collect`] matches on it.
    ///
    /// Warning: **The file has to have been sent first.** A server asked about a
    /// position in a document it has never been told about answers `null` —
    /// which reads exactly like 「this is written nowhere」. `follow` runs
    /// first on the same turn, so by the time this asks, `didOpen` is out.
    pub fn ask(&mut self, editor: &mut Editor, config: &yumete_config::Config) {
        let Some(language) = self.language_of(editor) else {
            // `空格 s`/`S` on a file no server serves: what yumete reads itself.
            if let Some(ask) = editor.take_symbols_query() {
                editor.symbols_without_a_server(ask);
                self.filled = true;
            }
            // `gr`, a rename or `空格 a` on a file no server serves.
            let dropped = editor.take_references_query().is_some()
                | editor.take_rename_query().is_some()
                | editor.take_actions_query().is_some()
                | editor.take_command_query().is_some();
            if dropped {
                editor.set_status(say!("lsp.not-served"));
            }
            return;
        };
        if self.first_for(language).is_none() {
            if let Some(ask) = editor.take_symbols_query() {
                editor.symbols_without_a_server(ask);
                self.filled = true;
            }
            // 服務器没起來，就照實說——而不是讓那句問話一直掛着。
            if editor.take_definition_query().is_some() {
                editor.no_definition();
            }
            let dropped = editor.take_references_query().is_some()
                | editor.take_rename_query().is_some()
                | editor.take_actions_query().is_some()
                | editor.take_command_query().is_some();
            if dropped {
                if let Some(cannot) = self.why_it_cannot_ask(editor, config, language) {
                    editor.set_status(cannot.word);
                }
            }
            return;
        }
        // Warning: **問的是行列號，答的是服務器手上那份正文。** 打完字還沒過
        // settle（300 毫秒）時 `follow` 一個字都還沒發出去，這時候問，服務器
        // 按**上一版**正文去數第幾行第幾列——指到的是別的東西，或者乾脆說
        // 「哪兒都沒寫」。所以問題**留着不取**，下一輪正文發出去了再問，同
        // [`Self::ask_next`] 一個道理。
        // **服務器還在忙就先別問**（#431）。rust-analyzer 讀項目要兩秒多，而這
        // 期間它對 `textDocument/definition` 回的是 `null`——當場把話說死
        // （「未查到定義位置」）而問話被取走，就**再也不會重問**。所以留着那句
        // 問話，等它忙完（`$/progress` 的最後一個 `end`）再發出去，期間照實說
        // 一句「啓動中」。
        if self.busy_since(editor).is_some() {
            if editor.definition_query_is_pending() {
                editor.set_status(say!("lsp.server-starting"));
            }
            return;
        }
        if !self.told_the_latest(editor) {
            return;
        }
        self.ask_the_other_questions(language, editor);
        // **已經發出去、還沒回話的時候別再發一遍。** 問話留在編輯器手上直到答案
        // 說得準為止（見 `Editor::definition_query`），所以這一道閘是它的另一半。
        if self
            .running
            .values()
            .any(|server| server.asked_where.is_some())
        {
            return;
        }
        let Some((path, line, column)) = editor.definition_query() else {
            return;
        };
        let kind = editor.definition_kind();
        self.ask_them_all(
            language,
            |server, id| server.asked_where = Some(id),
            |id| lsp::goto(id, kind, &path, line, column),
        );
    }

    /// **`gr`, `:lsp-rename`, `空格 a` and a picked action's command**
    /// (#54). Taken when sent: their answers are not retried, as
    /// a definition's is, because none of them is asked while typing.
    fn ask_the_other_questions(&mut self, language: &str, editor: &mut Editor) {
        // A live query typed while the last is still out waits its turn, in
        // the editor; only the newest is asked then.
        if !self.running.values().any(|s| s.asked_symbols.is_some()) {
            if let Some(ask) = editor.take_symbols_query() {
                self.ask_them_all(
                    language,
                    |server, id| server.asked_symbols = Some(id),
                    |id| match &ask {
                        yumete_core::editor::SymbolAsk::Document(path) => {
                            lsp::document_symbol(id, path)
                        }
                        yumete_core::editor::SymbolAsk::Workspace(query) => {
                            lsp::workspace_symbol(id, query)
                        }
                    },
                );
            }
        }
        if !self.running.values().any(|s| s.asked_refs.is_some()) {
            if let Some((path, line, column)) = editor.take_references_query() {
                self.ask_them_all(
                    language,
                    |server, id| server.asked_refs = Some(id),
                    |id| lsp::references(id, &path, line, column),
                );
            }
        }
        if !self.running.values().any(|s| s.asked_highlights.is_some()) {
            if let Some((path, line, column)) = editor.take_highlights_query() {
                self.ask_them_all(
                    language,
                    |server, id| server.asked_highlights = Some(id),
                    |id| lsp::document_highlight(id, &path, line, column),
                );
            }
        }
        if !self.running.values().any(|s| s.asked_format.is_some()) {
            if let Some((path, from, to, tab_size, spaces)) = editor.take_format_query() {
                self.ask_them_all(
                    language,
                    |server, id| server.asked_format = Some(id),
                    |id| lsp::range_formatting(id, &path, from, to, tab_size, spaces),
                );
            }
        }
        if !self.running.values().any(|s| s.asked_rename.is_some()) {
            if let Some((path, line, column, name)) = editor.take_rename_query() {
                self.ask_them_all(
                    language,
                    |server, id| server.asked_rename = Some(id),
                    |id| lsp::rename(id, &path, line, column, &name),
                );
            }
        }
        if !self.asking_actions {
            if let Some((path, from, to)) = editor.take_actions_query() {
                self.gathered.clear();
                self.asking_actions = true;
                for name in self.serving(language) {
                    let Some(server) = self.running.get_mut(&name) else {
                        continue;
                    };
                    // The server's own complaints over the span, word for word.
                    let over: Vec<String> = server
                        .raw
                        .get(&path)
                        .into_iter()
                        .flatten()
                        .filter(|(first, last, _)| *first <= to.0 && *last >= from.0)
                        .map(|(_, _, json)| json.clone())
                        .collect();
                    let id = server.next_ask;
                    server.next_ask += 1;
                    server.asked_actions = Some(id);
                    server.say(lsp::code_action(id, &path, from, to, &over));
                }
                // Nobody to ask is an answer too: there is nothing on offer.
                if !self.running.values().any(|s| s.asked_actions.is_some()) {
                    self.asking_actions = false;
                    editor.show_actions(Vec::new());
                }
            }
        }
        if let Some((whose, command, arguments)) = editor.take_command_query() {
            if let Some(server) = self.running.get_mut(&whose) {
                let id = server.next_ask;
                server.next_ask += 1;
                server.say(lsp::execute_command(id, &command, &arguments));
            }
        }
    }

    /// **同一個問題，發給這種語言的每一個服務器**（#425）。
    ///
    /// `mark` 把新發的那個 id 記在對的那一格上（`asked_what` 等），`ask` 造那
    /// 一句話。
    ///
    /// Warning: **不能只問「宣稱有這個能力」的那一個。**
    /// **ruff 宣稱 `hoverProvider: true`，實際回 `null`**。所以問給每一個，
    /// 第一個非空的答案算數（收口在 `Heard`）——helix 也是這一條。
    fn ask_them_all(
        &mut self,
        language: &str,
        mark: fn(&mut Server, i64),
        ask: impl Fn(i64) -> String,
    ) {
        for name in self.serving(language) {
            let Some(server) = self.running.get_mut(&name) else {
                continue;
            };
            let id = server.next_ask;
            server.next_ask += 1;
            mark(server, id);
            server.say(ask(id));
        }
    }

    /// 這個語言配了哪幾個候選，頓號隔開——找不到的時候要全說出來。
    fn the_names(wanted: &[&yumete_config::Server]) -> String {
        wanted
            .iter()
            .map(|s| s.command.as_str())
            .filter(|c| !c.is_empty())
            .collect::<Vec<_>>()
            .join(if yumete_cjk::speaks_english() {
                ", "
            } else {
                "、"
            })
    }

    /// **為什麽這一問發不出去**，`None` ＝ 發得出去。
    ///
    /// 五種，一種一句話。判準就是啓動那條路上的五道閘（見 [`Servers::follow`]），
    /// 按同樣的次序問一遍——所以屏幕上說的和真正卡住的地方一定是同一處。
    fn why_it_cannot_ask(
        &self,
        editor: &Editor,
        config: &yumete_config::Config,
        language: &str,
    ) -> Option<Cannot> {
        // 一、設置裏這個語言根本沒寫服務器。
        let wanted = config.servers(language);
        if wanted.is_empty() {
            return Some(Cannot {
                word: say!("lsp.no-server-configured", language),
                for_now: false,
            });
        }
        // 二、寫了，可這臺機器上一個都找不到。
        //
        // Warning: **把找過的全列出來**。python 出廠配了四個候選（`ty`/`ruff`/
        // `pylsp`/`jedi-language-server`，抄的 helix），只說第一個的話讀者只會
        // 去裝 `ty`，其實裝哪一個都行。
        if Self::named(config, language, Some(&Self::look_from(editor))).is_none() {
            let word = match Self::factory_only(config, language) {
                true => say!("lsp.not-installed-factory", Self::the_names(&wanted)),
                false => say!("lsp.not-installed", Self::the_names(&wanted)),
            };
            return Some(Cannot {
                word,
                for_now: false,
            });
        }
        // 三、稿子還沒存盤——服務器答的是檔案，沒有路徑就沒得問。
        if editor.current_buffer().path().is_none() {
            return Some(Cannot {
                word: say!("lsp.buffer-unsaved"),
                for_now: false,
            });
        }
        // 四、試過了，起不來，此後不再試（`failed`）。
        if self.failed.contains(language) {
            return Some(Cannot {
                word: say!("lsp.start-failed"),
                for_now: false,
            });
        }
        // Nothing runs and nothing will: the only copy is a project's whose
        // folder may not run it, or the program was written off.
        if self.serving(language).is_empty() && self.none_can_start(editor, &wanted) {
            // A copy the project keeps is there and not trusted, which is
            // not the same as not installed.
            let here = Self::look_from(editor);
            let kept = wanted
                .iter()
                .find(|s| in_the_project(&s.command, Some(&here)).is_some());
            return Some(Cannot {
                word: match kept {
                    Some(server) => say!("lsp.trust-declined-none", server.command),
                    None => say!("lsp.not-installed", Self::the_names(&wanted)),
                },
                for_now: false,
            });
        }
        // 五、正在起，或者剛握上手還沒說 ready。
        // 起了幾個就看幾個：只要有一個 ready 就問得出去。
        match self
            .serving(language)
            .iter()
            .any(|name| self.running.get(name).is_some_and(|server| server.ready))
        {
            true => None,
            // **這一種是暫時的**，所以問話留着（見 `ask_what`）。
            false => Some(Cannot {
                word: say!("lsp.starting"),
                for_now: true,
            }),
        }
    }

    /// **Whether none of `wanted` can be started from this file**: each is
    /// written off, or is nowhere a program may run from, a project's own
    /// copy in a folder that may not run it counting as nowhere.
    fn none_can_start(&self, editor: &Editor, wanted: &[&yumete_config::Server]) -> bool {
        let here = Self::look_from(editor);
        let record = editor.kept_file(crate::trust::FILE);
        let trust = |folder: &Path| self.trust.of(folder, record.as_deref());
        wanted.iter().all(|s| {
            self.written_off.contains(&s.command)
                || matches!(locate(&s.command, Some(&here), trust), Located::Missing)
        })
    }

    /// **Send the 「what is this?」 question** (`空格 k`, #53 ③).
    ///
    /// The same shape as [`Self::ask`], and for the same reasons — a request
    /// wants an answer, and only this side knows which id it sent for what.
    pub fn ask_what(&mut self, editor: &mut Editor, config: &yumete_config::Config) {
        let Some(language) = self.language_of(editor) else {
            return;
        };
        // **問不出去的話，說清楚是哪一種問不出去**：服務器沒有起來，和起來了
        // 卻沒有相關文檔，是兩回事。
        //
        // Warning: **這五種不能共用一句話**。`no_hover()` 的「服務器對這個沒什麽
        // 可說的」字面的意思是「它答了，說沒有」，服務器根本沒起來的時候說它
        // 就是說謊。
        if let Some(cannot) = self.why_it_cannot_ask(editor, config, language) {
            // Warning: **只有人按了鍵纔說**。跟着光標走的那一問（`:docs on`）是編
            // 輯器自己發的，每走到一個標點就罵一句不是人要的。
            //
            // Warning: **問不出去是暫時的那一種，問話要留着**。一律 `take` 的話，
            // 開檔頭一兩秒按 `空格 k`——握手還沒完，正是人最想看一眼「這是什麼」
            // 的那一刻——那一問當場被毀掉，之後按任何鍵都補不回來；而
            // `ask_for_info` 已經把那一格佔住了，狀態欄報「浮窗在」而屏幕上什麼都
            // 沒畫。這一道排在隔壁 `busy_since` 那道閘（#431）前面，所以它也得留着。
            match cannot.for_now {
                true => {
                    if editor.hover_query_is_pending() {
                        self.says = Some(cannot.word);
                    }
                }
                false => {
                    if editor.take_hover_query().is_some() {
                        self.says = Some(cannot.word);
                    }
                }
            }
            return;
        }
        // **還在忙就先別問**，同 [`Self::ask`]（#431）。八個點還在轉的時候說
        // 「此處沒有找到相關文檔」，意思是「它答了，說沒有」——而它其實還沒讀完
        // 項目。
        //
        // Warning: **只有人按了鍵纔說那一句。** 跟着光標走的那一問（`:docs on`）
        // 是編輯器自己發的，每走一步罵一句不是人要的。
        if self.busy_since(editor).is_some() {
            if editor.hover_query_is_pending() {
                self.says = Some(say!("lsp.server-starting"));
            }
            return;
        }
        // Warning: **問的是行列號，答的是服務器手上那份正文。** 打完字還沒過
        // settle（300 毫秒）時 `follow` 一個字都還沒發出去，這時候問，服務器
        // 按**上一版**正文去數第幾行第幾列——指到的是別的東西，或者乾脆說
        // 「哪兒都沒寫」。所以問題**留着不取**，下一輪正文發出去了再問，同
        // [`Self::ask_next`] 一個道理。
        if !self.told_the_latest(editor) {
            return;
        }
        // **跟着光標的那一問**：`空格 K` 開着的時候編輯器自己發，
        // 走的是同一條路——它只在光標停穩了三百毫秒之後纔交得出一個問題。
        if let Some((path, line, column)) = editor.docs_owed() {
            self.ask_them_all(
                language,
                |server, id| server.asked_what = Some(id),
                |id| lsp::hover(id, &path, line, column),
            );
            return;
        }
        let Some((path, line, column)) = editor.take_hover_query() else {
            return;
        };
        self.ask_them_all(
            language,
            |server, id| server.asked_what = Some(id),
            |id| lsp::hover(id, &path, line, column),
        );
    }

    /// **Ask what the word under the mouse pointer is** (`[editor]
    /// mouse_hover_text`): `Space k`'s question about another place, sent
    /// for the editor and not at a key. So nothing is said when it cannot
    /// go out — no server, one still starting or still reading the project,
    /// text the server has not been sent — and it is not kept to ask later:
    /// the rest that asked has its answer, which is nothing. Whether it
    /// went out; the answer is [`Self::take_pointed`]'s.
    pub fn ask_at_the_pointer(
        &mut self,
        editor: &Editor,
        config: &yumete_config::Config,
        path: &Path,
        line: usize,
        column: usize,
    ) -> bool {
        let Some(language) = self.language_of(editor) else {
            return false;
        };
        if self.why_it_cannot_ask(editor, config, language).is_some()
            || self.busy_since(editor).is_some()
            || !self.told_the_latest(editor)
        {
            return false;
        }
        self.pointed = None;
        self.ask_them_all(
            language,
            |server, id| server.asked_pointer = Some(id),
            |id| lsp::hover(id, path, line, column),
        );
        true
    }

    /// **The answer to [`Self::ask_at_the_pointer`]**, once: what a server
    /// said, or `Some(None)` when every one asked had nothing. Only the
    /// last question's: asking again takes the slot, and an answer to an
    /// earlier one is nobody's.
    pub fn take_pointed(&mut self) -> Option<Option<lsp::Told>> {
        self.pointed.take()
    }

    /// **「這個括號裏該填什麼」**（`textDocument/signatureHelp`）。
    ///
    /// 插入態打 `(` 或 `,` 就問一次（`Editor::take_signature_query`）。同 `ask_what`：
    /// 服務器得先收到這一份的新正文，不然它照着上一版答。
    pub fn ask_signature(&mut self, editor: &mut Editor, config: &yumete_config::Config) {
        let Some(language) = self.language_of(editor) else {
            return;
        };
        if Self::named(config, language, Some(&Self::look_from(editor))).is_none() {
            return;
        }
        if !self.told_the_latest(editor) {
            return;
        }
        let Some((path, line, column)) = editor.take_signature_query() else {
            return;
        };
        self.ask_them_all(
            language,
            |server, id| server.asked_signature = Some(id),
            |id| lsp::signature_help(id, &path, line, column),
        );
    }

    /// **簽名回空之後補問的那一句 hover**。
    ///
    /// 量出來的：rust-analyzer 對**宏**的 `signatureHelp` 一律回 `null`（`println!(`
    /// 就是），可同一處的 `hover` 答得好好的——兩個是兩種請求，前者問的是「你站在
    /// 哪一次調用裏」，後者問的是「光標下那個符號」，而宏不是一次調用。
    pub fn ask_signature_doc(&mut self, editor: &mut Editor, config: &yumete_config::Config) {
        let Some(language) = self.language_of(editor) else {
            return;
        };
        if Self::named(config, language, Some(&Self::look_from(editor))).is_none() {
            return;
        }
        if !self.told_the_latest(editor) {
            return;
        }
        let Some((path, line, column)) = editor.take_signature_doc_query() else {
            return;
        };
        self.ask_them_all(
            language,
            |server, id| server.asked_signature_doc = Some(id),
            |id| lsp::hover(id, &path, line, column),
        );
    }

    /// **Send the 「what comes next?」 question** (`C-n` and every letter typed,
    /// #53 ④).
    ///
    /// Warning: **Not until the server has the text this is a question about.** The
    /// `didChange` that carries the letter just typed waits out the settle
    /// (300 ms), and a `completion` sent before it arrives is answered against
    /// the *previous* version of the file — which is a list of the things that
    /// could follow the word as it was one keystroke ago. So the question is
    /// **left standing** rather than taken, and goes out on the turn after the
    /// text does. This is the same ordering `didSave` needs, for the same
    /// reason, and it is the whole of what makes the automatic half work.
    pub fn ask_next(&mut self, editor: &mut Editor, config: &yumete_config::Config) {
        let _ = config;
        let Some(language) = self.language_of(editor) else {
            return;
        };
        if self.first_for(language).is_none() {
            // No server for this language: words stand in (see
            // `Editor::show_offers`).
            if editor.take_completion_query().is_some() {
                editor.show_offers(Vec::new(), false);
            }
            return;
        }
        // 還在忙就先別問（同上）。Warning: **這一條不說話**——補全是打字順手叫
        // 出來的，不是人按鍵問的，一句「請稍候」會蓋掉他正在看的東西。
        if self.busy_since(editor).is_some() {
            return;
        }
        if !self.told_the_latest(editor) {
            return;
        }
        let Some((path, line, column)) = editor.take_completion_query() else {
            return;
        };
        self.ask_them_all(
            language,
            |server, id| server.asked_next = Some(id),
            |id| lsp::completion(id, &path, line, column),
        );
    }

    /// **Does the server hold the text the buffer holds?** See [`Self::ask_next`].
    fn told_the_latest(&self, editor: &Editor) -> bool {
        let Some(path) = editor.current_buffer().path() else {
            return false;
        };
        self.sent.get(path) == Some(&editor.current_buffer().revision())
    }

    /// Take everything the servers have said and give it to the editor.
    ///
    /// **Never waits.** What has arrived, arrives; what has not will be here
    /// next time round.
    pub fn collect(&mut self, editor: &mut Editor) -> bool {
        let mut anything = false;
        let mut gone: Vec<String> = Vec::new();
        // 走的那幾個裏，哪幾個是「起來了卻不應聲」——那一句和「起來就沒了」不是
        // 同一件事，所以要分得開。
        let mut mute: HashSet<String> = HashSet::new();
        // 借出來給下面那個迴圈用——它同時要借 `self.running`。
        let mut answered = std::mem::take(&mut self.waiting_on);
        let mut said_so = false;
        let mut heard = Heard::default();
        for (whose, server) in self.running.iter_mut() {
            loop {
                match server.from.try_recv() {
                    Ok(Notice::Ready {
                        signature_triggers,
                        name,
                        version,
                    }) => {
                        server.said_it_is = Some((name, version));
                        if !signature_triggers.is_empty() {
                            let languages =
                                self.serving.iter().filter(|(_, them)| them.contains(whose));
                            for (language, _) in languages {
                                editor.set_signature_triggers(language, signature_triggers.clone());
                            }
                        }
                        server.ready = true;
                        server.say_now(lsp::initialized());
                        if let Some(configured) = server.configured.clone() {
                            server.say_now(configured);
                        }
                        for message in std::mem::take(&mut server.queued) {
                            server.say_now(message);
                        }
                    }
                    Ok(Notice::Said { path, said, raw }) => {
                        server.raw.insert(path.clone(), raw);
                        // 第一次回話——冷啓動結束了。
                        if answered.remove(&path) {
                            said_so = true;
                        }
                        // `whose` ＝ 這一份是哪一個服務器說的。一種語言跑好
                        // 幾個的時候，各家各存一份，不互相抹掉（#425）。
                        editor.set_problems(path, whose.clone(), said);
                        server.waiting = false;
                        anything = true;
                    }
                    // **The server changes files** — how a code action that
                    // is a command finishes (#54). Applied, and said so.
                    Ok(Notice::ApplyEdit { id, edits }) => {
                        let (files, places) = editor.apply_workspace_edit(&edits);
                        server.say(lsp::applied(&id, places > 0 || edits.is_empty()));
                        if places > 0 {
                            editor.set_status(say!("lsp.applied", places, files));
                        }
                        anything = true;
                    }
                    // Warning: An unanswered request can stall a server for good.
                    Ok(Notice::Asked { id, result }) => server.say(lsp::answer_with(&id, &result)),
                    // **The answer to `gd`** — anything else with an id is an
                    // answer nobody is waiting for any more.
                    // Warning: **答案先收着，出了這個迴圈再說**（#425）。一個
                    // 問題發給這種語言的每一個服務器，所以「沒什麽可說
                    // 的」這句話要等**全都**答完了纔說得出口——而在迴圈裏借着
                    // 一個 server，動不了別人的 `asked_*`。
                    Ok(Notice::Answer {
                        id,
                        places,
                        told,
                        offers,
                        incomplete,
                        signature,
                        edits,
                        actions,
                        error,
                        symbols,
                        spans,
                        executed,
                    }) => {
                        // A command asked for the page window,
                        // kept for it to take ([`Servers::take_executed`]).
                        if let Some(ticket) = server.asked_exec.remove(&id) {
                            self.executed.insert(
                                ticket,
                                match error {
                                    Some(why) => Err(why),
                                    None => Ok(executed),
                                },
                            );
                            while self.executed.len() > EXECUTED_KEPT {
                                let Some(&oldest) = self.executed.keys().min() else {
                                    break;
                                };
                                self.executed.remove(&oldest);
                            }
                            anything = true;
                        } else if server.asked_symbols == Some(id) {
                            server.asked_symbols = None;
                            anything = true;
                            heard.symbols(symbols);
                        } else if server.asked_refs == Some(id) {
                            server.asked_refs = None;
                            anything = true;
                            heard.references(places);
                        } else if server.asked_highlights == Some(id) {
                            server.asked_highlights = None;
                            anything = true;
                            heard.highlights(spans);
                        } else if server.asked_rename == Some(id) {
                            server.asked_rename = None;
                            anything = true;
                            heard.renamed(edits, error);
                        } else if server.asked_format == Some(id) {
                            server.asked_format = None;
                            anything = true;
                            heard.formatted(edits, error);
                        } else if server.asked_actions == Some(id) {
                            server.asked_actions = None;
                            anything = true;
                            self.gathered
                                .extend(actions.into_iter().map(|a| lsp::Action {
                                    server: whose.clone(),
                                    ..a
                                }));
                        } else if server.asked_signature == Some(id) {
                            server.asked_signature = None;
                            anything = true;
                            heard.signature(signature);
                        } else if server.asked_signature_doc == Some(id) {
                            // 簽名回空之後補問的那一句。
                            server.asked_signature_doc = None;
                            anything = true;
                            heard.signature_doc(told);
                        } else if server.asked_next == Some(id) {
                            server.asked_next = None;
                            anything = true;
                            heard.next_up(offers, incomplete);
                        } else if server.asked_what == Some(id) {
                            server.asked_what = None;
                            anything = true;
                            heard.what_is_it(told);
                        } else if server.asked_pointer == Some(id) {
                            server.asked_pointer = None;
                            anything = true;
                            heard.what_is_pointed_at(told);
                        } else if server.asked_where == Some(id) {
                            server.asked_where = None;
                            anything = true;
                            // Several (a trait's impls) are offered in a picker.
                            heard.where_is_it(places);
                        }
                    }
                    // **服務器自己說它在忙**。開一件記一件，關
                    // 一件去一件；`report` 兩頭都不動。
                    Ok(Notice::Working { token, begin, end }) => {
                        if begin {
                            server.working.insert(token);
                        } else if end {
                            server.working.remove(&token);
                        }
                        server.working_since = match server.working.is_empty() {
                            true => None,
                            false => server
                                .working_since
                                .or_else(|| Some(std::time::Instant::now())),
                        };
                        anything = true;
                    }
                    Ok(Notice::Nothing) => {}
                    Err(TryRecvError::Empty) => break,
                    // The reader thread is gone, which means the pipe closed,
                    // which means the server did.
                    Err(TryRecvError::Disconnected) => {
                        gone.push(whose.clone());
                        break;
                    }
                }
            }
            // A server that exited on its own is gone even if the channel has
            // not noticed yet.
            let ended = server
                .child
                .as_mut()
                .is_some_and(|c| matches!(c.try_wait(), Ok(Some(_))));
            if ended && !gone.contains(whose) {
                gone.push(whose.clone());
            }
            // **起來了卻一直不回 `initialize`**。進程活着、管子也
            // 沒斷，所以上面兩條都看不見它；而 [`Server::busy_since`] 在握手完成
            // 之前一律答「還在啓動」，於是 `gd` 永遠停在「語言服務器啟動中，請稍
            // 候」——那句話是真的，只是永遠不會變成別的。
            //
            // Warning: **超時的是握手，不是建索引。** 量過：`initialize` 的答覆是
            // 毫秒級的，慢的是它**之後**那一段讀項目，而那時 `ready` 早就是 true
            // 了。所以十秒不是「這臺機器慢」，是「它不會答了」。
            if !server.ready
                && server.started.elapsed() > Self::HANDSHAKE_GRACE
                && !gone.contains(whose)
            {
                gone.push(whose.clone());
                mute.insert(whose.clone());
            }
        }
        // **全都答完了纔說「沒什麽可說的」**（#425）。一個問題發給了好幾個服務
        // 器，第一個答得出東西的算數；有一個還沒回話，就再等一輪。
        // The pointer's answer is kept for the loop to take: the first
        // server with something to say, or nothing once all have answered.
        match heard.pointed.take() {
            Some(Some(told)) => self.pointed = Some(Some(told)),
            Some(None)
                if !self
                    .running
                    .values()
                    .any(|server| server.asked_pointer.is_some()) =>
            {
                self.pointed = Some(None);
            }
            _ => {}
        }
        heard.settle(self, editor);
        if !self.gathered.is_empty() || anything {
            let still = self.running.values().any(|s| s.asked_actions.is_some());
            if !still && self.asking_actions {
                self.asking_actions = false;
                editor.show_actions(std::mem::take(&mut self.gathered));
            }
        }
        self.waiting_on = answered;
        // 等完了就把那句話收走——留着它會蓋住下一句真要說的話。
        if said_so && self.waiting_on.is_empty() {
            self.says = Some(String::new());
        }
        for language in gone {
            let why = match mute.contains(&language) {
                true => Gone::Mute,
                false => Gone::Died,
            };
            self.lost(&language, editor, why);
            anything = true;
        }
        anything
    }

    /// **把那個子進程收走**，然後交出那條記錄。
    ///
    /// Warning: 只 `self.running.remove(command)` 不夠——扔掉一個
    /// `std::process::Child` **既不殺它也不收它**（Rust 明文如此）。死法有兩種：
    /// 它自己退了而沒人 `wait`，於是留一個僵屍；或者它還活着、只是管子斷了（這一
    /// 支正是「管子斷了」那條路叫的），於是留一個沒人管的程序，手裏還攥着那根管
    /// 子和它那幾百兆。
    ///
    /// [`Servers::stop`] 是殺完再收的，這一支照它辦。
    fn bury(&mut self, command: &str) -> Option<Server> {
        let mut server = self.running.remove(command)?;
        if let Some(child) = server.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
        Some(server)
    }

    /// A server died. Forget what it said and say so — **once**.
    ///
    /// Warning: **Its complaints go with it.** Leaving them on the page would show
    /// errors from a program that is no longer watching, and every one of them
    /// would stay until the session ended.
    fn lost(&mut self, command: &str, editor: &mut Editor, why: Gone) {
        // Warning: **進來的是命令名，不是語言名**（#425）。一種語言
        // 跑得了好幾個，死的是其中一個——別的還在聽。
        //
        // Warning: **一個程序可以同時服務幾種語言**（`[lsp."*"]` 的拼寫檢查），
        // 所以它死了，每一種都要把它摘掉。
        let mut languages: Vec<String> = self
            .serving
            .iter()
            .filter(|(_, names)| names.iter().any(|name| name == command))
            .map(|(language, _)| language.clone())
            .collect();
        languages.sort();
        if languages.is_empty() {
            self.bury(command);
            return;
        }
        let buried = self.bury(command);
        let ran = buried.as_ref().is_some_and(|s| s.ready);
        // Warning: **One that answers and keeps ending soon after it started
        // is written off too.** A server that takes the handshake and dies on the first
        // file is started again by the next turn's look at that same file,
        // and would be for ever.
        let soon = buried
            .as_ref()
            .is_some_and(|s| s.started.elapsed() < Self::SOON);
        let again = match ran && soon {
            true => {
                let count = self.short_lived.entry(command.to_string()).or_default();
                *count += 1;
                *count >= Self::SHORT_LIVES
            }
            false => {
                self.short_lived.remove(command);
                false
            }
        };
        let off = why == Gone::Mute || !ran || again;
        if off {
            self.written_off.insert(command.to_string());
        }
        // **Written down as well as said** (`:log-open`): the status line
        // holds it until the next key, and the stderr tail is the server's own
        // account of why, which nothing else ever shows.
        let what = match (why, ran) {
            (Gone::Mute, _) => "never answered the handshake",
            (Gone::Died, true) => "exited",
            (Gone::Died, false) => "exited before it answered",
        };
        let tail = buried.map(|s| s.tail()).unwrap_or_default();
        yumete_core::diag::note(
            "lsp",
            &format!("{command} ({}) {what}\n{tail}", languages.join(", ")),
        );
        // 這種語言還剩着別的服務器，那就只是少了一個，不是整個沒了。
        let bare: Vec<String> = languages
            .into_iter()
            .filter(|language| !self.take_off(command, language, editor))
            .collect();
        let Some(language) = bare.first().cloned() else {
            self.says = Some(match off {
                true => say!("lsp.never-started", command),
                false => say!("lsp.stopped", command),
            });
            return;
        };
        for language in &bare {
            self.gone.insert(
                language.clone(),
                match why {
                    Gone::Mute => Lost::NoAnswer(command.to_string()),
                    Gone::Died => Lost::Exited(command.to_string()),
                },
            );
            // Warning: **One that never答上話 is written off**, or the editor
            // spawns one per turn of the loop, for ever. A rustup shim
            // (`~/.cargo/bin/rust-analyzer`) whose component is not installed
            // starts, prints one line to stderr and exits, so `spawn()`
            // succeeds and `try_wait` immediately says it is gone. That looks
            // exactly like a working server that has just stopped, and a retry
            // would make it a fork bomb in slow motion.
            if off {
                self.failed.insert(language.clone());
            }
        }
        // （那句「分析中」不必單獨收——下面這一句無論如何都要蓋上去。）
        self.says = Some(match (why, ran) {
            (Gone::Mute, _) => say!("lsp.no-answer", language, Self::HANDSHAKE_GRACE.as_secs()),
            // A crash after it was working is not 「this machine has no
            // rust-analyzer」: the next file starts a fresh one, which is the
            // whole of the 「restart without taking the editor down」 rule.
            (Gone::Died, true) if !off => say!("lsp.stopped", language),
            (Gone::Died, _) => say!("lsp.never-started", language),
        });
    }

    /// How soon after it started a server's end counts as short-lived.
    const SOON: std::time::Duration = std::time::Duration::from_secs(10);
    /// How many short lives in a row write a program off.
    const SHORT_LIVES: u32 = 3;

    /// **Forget every reason not to start `language`'s servers**: the reader
    /// asked for them again.
    fn try_again(&mut self, language: &str, config: &yumete_config::Config) {
        for reasons in [&mut self.stopped, &mut self.failed, &mut self.told_about] {
            reasons.remove(language);
        }
        self.gone.remove(language);
        for server in config.servers(language) {
            self.written_off.remove(&server.command);
            self.short_lived.remove(&server.command);
        }
    }
}

impl Servers {
    /// **Take `command` off `language`'s list, and its words off the page**;
    /// answers whether the language still has a server.
    ///
    /// When it was the last one, which files were told is forgotten too, so
    /// the next server of the language is told them afresh (`didOpen`).
    fn take_off(&mut self, command: &str, language: &str, editor: &mut Editor) -> bool {
        self.found.remove(command);
        self.theirs.remove(command);
        if let Some(names) = self.serving.get_mut(language) {
            names.retain(|name| name != command);
        }
        // **只忘這一個服務器說過的那些檔**（見 [`Servers::whose`]）。
        let its: Vec<PathBuf> = self
            .whose
            .iter()
            .filter(|(_, &lang)| lang == language)
            .map(|(path, _)| path.clone())
            .collect();
        for path in &its {
            // Warning: **只抹掉它自己說的那一份**（#425）。一個服務器崩掉不許把
            // 那個檔上所有的診斷都抹了——旁邊那一個還在好好聽着，它說的話沒有
            // 理由跟着陪葬。
            editor.set_problems(path.clone(), command.to_string(), Vec::new());
        }
        if self
            .serving
            .get(language)
            .is_some_and(|names| !names.is_empty())
        {
            return true;
        }
        self.serving.remove(language);
        // 它不在聽了，`:diagnostics-all` 頂上那一行也不該再說它在。
        editor.note_the_server(None);
        for path in &its {
            self.sent.remove(path);
            self.saved.remove(path);
            self.whose.remove(path);
            // 它不會再答了，所以那句「分析中」也不該再等它。
            self.waiting_on.remove(path);
        }
        false
    }

    /// **Put down every server of this file's language**, politely first
    /// (`shutdown`, `exit`) and then for certain, as [`Servers::stop`] does
    /// at exit. Answers the commands, or `None` when the file is not one a
    /// server is ever started for.
    fn put_down(&mut self, editor: &mut Editor) -> Option<(&'static str, Vec<String>)> {
        let language = self.language_of(editor)?;
        let names = self.serving(language);
        for name in &names {
            self.put_down_one(name, editor);
        }
        Some((language, names))
    }

    /// Put down the one server `name`, for every language it serves.
    fn put_down_one(&mut self, name: &String, editor: &mut Editor) {
        if let Some(server) = self.running.get(name) {
            server.say_now(lsp::shutdown(GOODBYE));
            server.say_now(lsp::exit());
        }
        self.bury(name);
        // **A program shared with other languages is down for them too**
        // (`[lsp."*"]`): one process, so it comes off every list, and the
        // next file of theirs starts it again.
        let all: Vec<String> = self
            .serving
            .iter()
            .filter(|(_, serving)| serving.contains(name))
            .map(|(other, _)| other.clone())
            .collect();
        for other in all {
            self.take_off(name, &other, editor);
        }
    }

    /// **Put down every server that is `folder`'s own copy**, whichever
    /// language started it, once the folder may no longer run its programs.
    /// The next look at a file of theirs takes `PATH`'s. A folder inside it
    /// that was answered for in its own right keeps its servers.
    fn put_down_the_folders(&mut self, folder: &Path, editor: &mut Editor) {
        let mut names: Vec<String> = self
            .theirs
            .iter()
            .filter(|(name, its)| its.as_path() == folder && self.running.contains_key(*name))
            .map(|(name, _)| name.clone())
            .collect();
        names.sort();
        for name in &names {
            self.put_down_one(name, editor);
        }
    }

    /// **`:lsp-restart`, `:lsp-stop` and `:lsp-info`** (the first two
    /// helix's), on the reader's word: the one place servers are stopped or
    /// started other than by opening a file.
    ///
    /// Warning: **A restart forgets every reason not to start**: the language
    /// that failed, never answered, or was stopped is tried again. That is
    /// what the command is for — the reader has just installed the program,
    /// or fixed its config — and it is the only retry there is, so a broken
    /// server still costs one spawn per command and never one per turn.
    pub fn obey(
        &mut self,
        control: LspControl,
        editor: &mut Editor,
        config: &yumete_config::Config,
    ) {
        match control {
            LspControl::Info => {
                let page = self.report(config);
                editor.open_report(&say!("lsp.info-title"), &page);
            }
            LspControl::Stop => {
                self.says = Some(match self.put_down(editor) {
                    None => say!("lsp.not-served"),
                    Some((_, names)) if names.is_empty() => say!("lsp.none-running"),
                    Some((language, names)) => {
                        let names = names.join(", ");
                        self.stopped.insert(language.to_string());
                        self.gone
                            .insert(language.to_string(), Lost::Stopped(names.clone()));
                        say!("lsp.stopped-on-request", names)
                    }
                });
            }
            LspControl::Restart => {
                let Some((language, _)) = self.put_down(editor) else {
                    self.says = Some(say!("lsp.not-served"));
                    return;
                };
                self.try_again(language, config);
                self.says = None;
                self.follow(editor, config);
                let now = self.serving(language);
                // `follow` said why when it could not start one: not
                // installed, not configured, would not start.
                if self.says.is_none() {
                    self.says = Some(match (now.is_empty(), editor.current_buffer().path()) {
                        (false, _) => say!("lsp.restarted", now.join(", ")),
                        (true, None) => say!("lsp.buffer-unsaved"),
                        (true, Some(_)) => say!("lsp.not-served"),
                    });
                }
            }
            LspControl::Trust(folder) => self.answer(folder, Trust::Trusted, editor, config),
            LspControl::Exclude(folder) => self.answer(folder, Trust::Never, editor, config),
            LspControl::NotNow(folder) => self.answer(Some(folder), Trust::NotNow, editor, config),
            LspControl::Untrust => {
                let record = editor.kept_file(crate::trust::FILE);
                // The first folder here that anything was said about, so a
                // second `:workspace-untrust` reaches the next one.
                let folders = self.folders_here(editor, config);
                let Some(folder) = folders
                    .iter()
                    .find(|folder| self.trust.of(folder, record.as_deref()) != Trust::Unknown)
                    .or(folders.first())
                    .cloned()
                else {
                    self.says = Some(say!("lsp.trust-no-project-program"));
                    return;
                };
                let shown = crate::trust::shown(&folder);
                self.says = Some(match self.trust.forget(&folder, record.as_deref()) {
                    Ok(true) => say!("lsp.trust-forgotten", shown),
                    Ok(false) => say!("lsp.trust-nothing-kept", shown),
                    Err(err) => err.to_string(),
                });
                // The filters wait again, and are asked about at this turn.
                if yumete_core::vcs::let_filters_run(&folder, false) {
                    editor.refresh_vcs(true);
                    editor.refresh_blame(true);
                }
                // A copy of the project's own that was running is one the
                // reader no longer trusts, in whichever language.
                let said = self.says.take();
                self.put_down_the_folders(&folder, editor);
                self.start_again(editor, config);
                self.says = said;
            }
        }
    }

    /// **What was said about a project folder**, kept, and the current file's
    /// servers started again with it: the project's own copy now that it may
    /// run, or `PATH`'s now that it may not.
    fn answer(
        &mut self,
        folder: Option<PathBuf>,
        trust: Trust,
        editor: &mut Editor,
        config: &yumete_config::Config,
    ) {
        let found = self.project_program(editor, config);
        let record = editor.kept_file(crate::trust::FILE);
        // Typed rather than answered: the first folder here that the word
        // would change, so a second `:workspace-trust` reaches the next.
        let folder = folder.or_else(|| {
            let folders = self.folders_here(editor, config);
            folders
                .iter()
                .find(|folder| self.trust.of(folder, record.as_deref()) != trust)
                .or(folders.first())
                .cloned()
        });
        let Some(folder) = folder else {
            self.says = Some(say!("lsp.trust-no-project-program"));
            return;
        };
        // **A record that cannot be written still leaves the answer in force
        // for this session**, so the servers follow it before the error is
        // said.
        let unkept = self.trust.say(&folder, trust, record.as_deref()).err();
        if trust != Trust::Trusted {
            self.put_down_the_folders(&folder, editor);
        }
        self.start_again(editor, config);
        if yumete_core::vcs::let_filters_run(&folder, trust == Trust::Trusted) {
            editor.refresh_vcs(true);
            editor.refresh_blame(true);
        }
        if let Some(err) = unkept {
            self.says = Some(err.to_string());
            return;
        }
        let shown = crate::trust::shown(&folder);
        // A folder that keeps no program of the file's, and whose settings
        // name a filter, was asked about for the filters.
        let filters_only = found.as_ref().is_none_or(|(_, kept)| *kept != folder)
            && Self::filters_here(editor)
                .iter()
                .any(|own| own.folder == folder);
        let program = found.map(|(command, _)| command).unwrap_or_default();
        let running = self
            .find(editor, config)
            .map(|language| self.serving(language));
        let started = running.is_some_and(|names| names.contains(&program));
        self.says = Some(match trust {
            Trust::Trusted => say!("lsp.trust-done", shown),
            Trust::Never => say!("lsp.trust-excluded", shown),
            Trust::NotNow | Trust::Unknown if filters_only => say!("lsp.trust-filters-declined"),
            Trust::NotNow if started => say!("lsp.trust-declined-path", program),
            Trust::NotNow | Trust::Unknown => say!("lsp.trust-declined-none", program),
        });
    }

    /// **Which copy of `program` a language's command runs** (`:format`,
    /// `:run`): looked for as a server is, from the current file up, and
    /// behind the same trust ([`crate::trust`]).
    ///
    /// Warning: **The same lookup, not a second one.** A formatter is a
    /// program the project may carry as well (`mojo` lives in the pixi
    /// environment beside `mojo-lsp-server`), so looking only on `PATH` would
    /// miss it, and looking in the project without the question would run a
    /// cloned folder's program unasked.
    pub(crate) fn program_to_run(&self, editor: &mut Editor, program: &str) -> ToRun {
        let here = Self::look_from(editor);
        let record = editor.kept_file(crate::trust::FILE);
        let trust = |folder: &Path| self.trust.of(folder, record.as_deref());
        match locate(program, Some(&here), trust) {
            Located::At(at) => ToRun::At(at),
            Located::Ask {
                at,
                folder,
                fallback,
            } => {
                editor.ask_about_a_project_program(
                    program,
                    &crate::trust::shown(&at),
                    &folder,
                    &crate::trust::shown(&folder),
                    || crate::trust::tracked(&at),
                    fallback.is_some(),
                );
                ToRun::Asked
            }
            Located::Missing if in_the_project(program, Some(&here)).is_some() => ToRun::Untrusted,
            Located::Missing => ToRun::Missing,
        }
    }

    /// **The current file's servers, stopped and looked for again**, every
    /// reason not to start forgotten — [`LspControl::Restart`] without its
    /// own words.
    fn start_again(&mut self, editor: &mut Editor, config: &yumete_config::Config) {
        let Some((language, _)) = self.put_down(editor) else {
            return;
        };
        self.try_again(language, config);
        self.follow(editor, config);
    }

    /// **The first of the current file's programs that its project keeps a
    /// copy of** — its servers, then its `[language.*]` commands — and the
    /// folder that keeps it.
    fn project_program(
        &mut self,
        editor: &Editor,
        config: &yumete_config::Config,
    ) -> Option<(String, PathBuf)> {
        let here = Self::look_from(editor);
        // The servers first, then the programs of the file's own commands
        // (`[language.*]`), which go through the same question.
        let servers: Vec<String> = self
            .find(editor, config)
            .map(|language| config.servers(language))
            .into_iter()
            .flatten()
            .map(|server| server.command.clone())
            .collect();
        let mut verbs: Vec<(&String, &yumete_config::Runner)> = config
            .language
            .get(editor.current_buffer().syntax().name())
            .into_iter()
            .flatten()
            .collect();
        verbs.sort_by_key(|(verb, _)| *verb);
        let runners = verbs
            .into_iter()
            .filter_map(|(_, runner)| runner.argv("")?.into_iter().next());
        servers.into_iter().chain(runners).find_map(|command| {
            in_the_project(&command, Some(&here)).map(|(_, folder)| (command, folder))
        })
    }

    /// **`:lsp-info`'s page**: every server this session has running, what
    /// it is and what it has been told, then each language that has none and
    /// why. Read off what is already known; nothing is asked of the disk.
    fn report(&self, config: &yumete_config::Config) -> String {
        let mut out = format!("# {}\n\n", say!("lsp.info-title"));
        let mut languages: Vec<&String> = self.serving.keys().collect();
        languages.sort();
        let mut any = false;
        for language in languages {
            for command in self.serving(language) {
                let Some(server) = self.running.get(&command) else {
                    continue;
                };
                any = true;
                let state = match server.ready {
                    true => say!("file.server-ready", command),
                    false => say!("file.server-starting", command),
                };
                out.push_str(&format!("{language}  {state}\n"));
                if let Some(path) = self.found.get(&command) {
                    out.push_str(&format!(
                        "    {}\n",
                        say!("lsp.info-program", path.display())
                    ));
                }
                if let Some((name, version)) = &server.said_it_is {
                    let said = [name.as_deref(), version.as_deref()]
                        .into_iter()
                        .flatten()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ");
                    if !said.is_empty() {
                        out.push_str(&format!("    {}\n", say!("lsp.info-says", said)));
                    }
                }
                if let Some(environment) = &server.environment {
                    out.push_str(&format!(
                        "    {}\n",
                        say!("lsp.info-environment", environment)
                    ));
                }
                out.push_str(&format!(
                    "    {}\n",
                    say!("lsp.info-files", server.open.len())
                ));
            }
        }
        if !any {
            out.push_str(&format!("{}\n", say!("lsp.info-none")));
        }
        let mut idle: Vec<(String, String)> = self
            .gone
            .iter()
            .map(|(language, lost)| (language.clone(), lost.in_words()))
            .chain(self.missing.iter().map(|language| {
                let names = Self::the_names(&config.servers(language));
                (language.clone(), say!("file.server-not-found", names))
            }))
            .collect();
        if !idle.is_empty() {
            idle.sort();
            out.push_str(&format!("\n{}\n", say!("lsp.info-not-running")));
            for (language, words) in idle {
                out.push_str(&format!("{language}  {words}\n"));
            }
        }
        out
    }
}

/// LSP's own word for a language where it differs from ours: plain text is
/// `plaintext`, TSX is `typescriptreact` (helix's language-id).
fn language_id(language: &str) -> &str {
    match language {
        "text" => "plaintext",
        "tsx" => "typescriptreact",
        other => other,
    }
}

/// **Where `command` is on `PATH`**, or at the path it is named with: the
/// programs the editor runs by name alone (git, typst, pandoc, the clipboard
/// readers), which are never looked for in the project.
pub fn where_on_path(command: &str) -> Option<PathBuf> {
    match named_with_a_path(command) {
        Some(named) => named,
        None => on_path(command),
    }
}

/// **Where `command` would be found** by a file opened from `from`: in the
/// project first, once its folder is trusted or still to be asked about, then
/// on `PATH`. `ye --health` asks this, so it answers what the editor would do
/// rather than what `which` says.
pub fn where_is(command: &str, from: &Path) -> Option<PathBuf> {
    let record = yumete_config::data_dir().join(crate::trust::FILE);
    let kept = crate::trust::Answers::default();
    let trust = |folder: &Path| kept.of(folder, Some(&record));
    match locate(command, Some(from), trust) {
        Located::At(at) | Located::Ask { at, .. } => Some(at),
        Located::Missing => None,
    }
}

impl Server {
    /// What it last said on stderr, one line each, oldest first.
    fn tail(&self) -> String {
        self.stderr_tail
            .lock()
            .map(|tail| tail.iter().cloned().collect::<Vec<_>>().join("\n"))
            .unwrap_or_default()
    }

    /// **Is this server owing anything?** — diagnostics, or an answer to one
    /// of the three questions. See [`Server::waiting`].
    fn owed(&self) -> bool {
        self.waiting
            || !self.ready
            || self.asked_where.is_some()
            || self.asked_what.is_some()
            || self.asked_pointer.is_some()
            || self.asked_next.is_some()
            // Warning: **簽名那兩句也算「欠著」**。這一支決定事件迴圈睡多久：沒人
            // 欠著就一直阻塞在鍵盤上。不算的話，問出去的簽名答回來也沒人收，**要等
            // 你下一次按鍵**——而那時候正文已經改了。回退那一句
            // （`asked_signature_doc`）更是永遠排不上。
            || self.asked_signature.is_some()
            || self.asked_signature_doc.is_some()
            || !self.asked_exec.is_empty()
    }
}

impl Servers {
    /// How long the event loop may sleep, or `None` to block.
    /// **Wake the loop the moment a server answers**, instead of at its next
    /// look (see the `doorbell` field). Servers started before this is set do
    /// not ring.
    pub fn ring_on_answers(&mut self, bell: Doorbell) {
        self.doorbell = Some(bell);
    }

    pub fn due_in(&self) -> Option<std::time::Duration> {
        let waiting = self.running.values().any(Server::owed);
        let settling = self.touched.is_some();
        (waiting || settling).then_some(LOOK_IN)
    }

    /// Say goodbye to every server. Called when the editor is leaving.
    pub fn stop(&mut self) {
        for server in self.running.values_mut() {
            server.say_now(lsp::shutdown(GOODBYE));
            server.say_now(lsp::exit());
            // Warning: **這兩句多半來不及出門。** `say_now` 只是塞進 channel，而下面
            // 立刻就 `kill`——中間沒有任何同步，writer 綫程搶不過。留着它們是
            // 因為一條走得出去的路比沒有好（關得慢的終端就走得出去），但**不要
            // 讀成「先禮後兵」**：實際發生的幾乎一律是兵。
            //
            // A server that will not go is killed: this runs while the
            // terminal is being handed back, and a lingering child would hold
            // the pipe open behind it.
            if let Some(child) = server.child.as_mut() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        self.running.clear();
    }
}

impl Server {
    /// Say something, or hold it until the handshake is done.
    fn say(&mut self, message: String) {
        match self.ready {
            true => self.say_now(message),
            false => self.queued.push(message),
        }
    }

    /// Say something now, handshake or not — `initialized` itself, and the
    /// goodbye.
    fn say_now(&self, message: String) {
        trace(">>", &message);
        // A closed channel is a dead server, which `collect` will notice on
        // its own round; there is nothing useful to do here.
        let _ = self.to.send(message);
    }
}

/// **Where the Typst server stands, for the page window.**
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Typesetter {
    /// No tinymist here: not installed, not configured, or it would not start.
    Missing,
    /// Configured and found, and not through its handshake yet (or not
    /// started yet: it starts when a Typst file is opened).
    Starting,
    /// Running, and too old to hand a page over in memory: what to call it
    /// (`tinymist 0.13.10`, or `tinymist` when it named no version).
    TooOld(String),
    Ready,
}

impl Servers {
    /// **The tinymist among the Typst servers**: the one whose `serverInfo`
    /// says so, or whose command is called so — a Typst server can be another
    /// program (harper-ls reads Typst too).
    fn tinymist_name(&self) -> Option<String> {
        self.serving("typst").into_iter().find(|name| {
            let Some(server) = self.running.get(name) else {
                return false;
            };
            match server.said_it_is.as_ref().and_then(|(n, _)| n.as_deref()) {
                Some(said) => said == "tinymist",
                None => Path::new(name)
                    .file_name()
                    .is_some_and(|f| f.to_string_lossy().contains("tinymist")),
            }
        })
    }

    fn tinymist(&self) -> Option<&Server> {
        self.running.get(&self.tinymist_name()?)
    }

    fn tinymist_mut(&mut self) -> Option<&mut Server> {
        let name = self.tinymist_name()?;
        self.running.get_mut(&name)
    }

    /// **Can tinymist draw the page window**, from what it said in its
    /// handshake (the version gate is [`yumete_core::preview::new_enough`]).
    pub fn typesetter(&self, config: &yumete_config::Config, editor: &Editor) -> Typesetter {
        match self.tinymist() {
            Some(server) if !server.ready => Typesetter::Starting,
            Some(server) => {
                let version = server.said_it_is.as_ref().and_then(|(_, v)| v.as_deref());
                match yumete_core::preview::new_enough(version) {
                    true => Typesetter::Ready,
                    false => Typesetter::TooOld(match version {
                        Some(version) => format!("tinymist {version}"),
                        None => "tinymist".to_string(),
                    }),
                }
            }
            None if self.failed.contains("typst") => Typesetter::Missing,
            None => match Self::all_named(config, "typst", Some(&Self::look_from(editor)))
                .iter()
                .any(|s| {
                    Path::new(&s.command)
                        .file_name()
                        .is_some_and(|f| f.to_string_lossy().contains("tinymist"))
                }) {
                true => Typesetter::Starting,
                false => Typesetter::Missing,
            },
        }
    }

    /// **Ask tinymist to run a command** (`workspace/executeCommand`), with
    /// `arguments` as a JSON array. With `keep` the answer is kept for
    /// [`Servers::take_executed`] under the ticket this returns; without it,
    /// it is let go. `None` when no tinymist is through its handshake.
    pub fn execute(&mut self, command: &str, arguments: &str, keep: bool) -> Option<i64> {
        let ticket = self.next_ticket;
        let server = self.tinymist_mut().filter(|s| s.ready)?;
        let id = server.next_ask;
        server.next_ask += 1;
        if keep {
            server.asked_exec.insert(id, ticket);
        }
        server.say_now(lsp::execute_command(id, command, arguments));
        self.next_ticket += 1;
        Some(ticket)
    }

    /// **The answer to the command asked under `ticket`**, once, when it has
    /// come: what it answered, or what tinymist said in refusing.
    pub fn take_executed(&mut self, ticket: i64) -> Option<Result<Option<lsp::Executed>, String>> {
        self.executed.remove(&ticket)
    }

    /// How many times tinymist has been handed a buffer's text — a new count
    /// is new text in its hands. 0 with no tinymist.
    pub fn typst_told(&self) -> u64 {
        self.tinymist().map_or(0, |s| s.told)
    }

    /// Whether the servers hold the text the current buffer holds.
    pub fn have_the_latest(&self, editor: &Editor) -> bool {
        self.told_the_latest(editor)
    }
}

/// **Is this program on the machine?**
///
/// Asked before spawning rather than after, because a language with several
/// candidates has to skip the ones that are not installed — and a failed
/// `spawn` is indistinguishable from a program that started and died, which is
/// a different thing with a different answer ([`Servers::lost`]).
///
/// Warning: An absolute path is asked about directly; anything else is looked for
/// **in the project first**, then on `PATH` — see [`found_here`].
fn on_the_path(command: &str, from: Option<&Path>) -> bool {
    found_here(command, from).is_some()
}

/// **項目自己帶的那幾個 `bin`**，按這個次序看。
///
/// 一個包管理器裝的工具躺在項目裏，不在 `PATH` 上——`pixi add python-lsp-server`
/// 之後 `pylsp` 只有 `pixi run` 進得去。包管理器把工具裝在項目文件夾裏（pixi、
/// uv、`.env` 這一類）是常事，這幾處都值得搜。
///
/// Warning: **Windows 把它們擺在 `Scripts`**：`python -m venv` 在那邊
/// 建的是 `.venv\Scripts\pylsp.exe`，conda／pixi 同理。`node_modules/.bin` 兩邊同
/// 名，只是裏面躺的是 `.cmd` 殼。
const BINS: &[&str] = &[
    ".venv/bin",
    "venv/bin",
    ".venv/Scripts",
    "venv/Scripts",
    "node_modules/.bin",
];

/// 嵌套環境裏放執行檔的那幾層。conda 系（pixi 就是）在 Windows 上用 `Scripts`，
/// 而有些東西直接躺在環境根上。unix 上那兩層本來就沒有執行檔，問一下不要錢。
const LEAVES: &[&str] = &["bin", "Scripts", ""];

/// **這個命令在這個目錄裏嗎**——帶上 Windows 那幾個後綴。
///
/// Warning: **Windows 的 `PATH` 上沒有一個叫「`rust-analyzer`」的檔**，有的是
/// `rust-analyzer.exe`。只問裸名字的話，那一端**一個語言服務器都找不到**：
/// 配了也照樣說「這臺機器上沒裝」。
///
/// 後綴照 `PATHEXT`（那是系統自己說的那張表），讀不到就用慣常那幾個。命令自己已經
/// 帶了後綴就照原樣問。**unix 不加後綴**：那邊一個檔叫什麽就是什麽。
fn executable_in(dir: &Path, command: &str) -> Option<PathBuf> {
    let bare = dir.join(command);
    if bare.is_file() {
        return Some(bare);
    }
    if !cfg!(windows) || Path::new(command).extension().is_some() {
        return None;
    }
    let listed = std::env::var("PATHEXT").unwrap_or_default();
    let exts = match listed.trim().is_empty() {
        true => ".COM;.EXE;.BAT;.CMD".to_string(),
        false => listed,
    };
    exts.split(';')
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .map(|e| dir.join(format!("{command}{e}")))
        .find(|p| p.is_file())
}

/// 這幾個底下還隔着一層（環境名/版本），所以要展開一級。
const NESTED: &[&str] = &[".pixi/envs", ".direnv"];

/// **這個命令在哪**——項目裏找得到就回它的絕對路徑，否則回 `PATH` 上那一個。
///
/// 從 `from`（被編輯的那個檔所在的目錄）起一級一級往上，每一級看 [`BINS`] 與
/// [`NESTED`]，都沒有纔看 `PATH`。
///
/// Warning: **爬到最外層那個 `.git` 為止**，不是碰到第一個就停。像
/// `yuhao-ime/yumete/scripts/x.py` 這樣的樹，`yumete` 自己是一個倉，pixi 的環境在
/// **上一級**的 `yuhao-ime`，停在第一個正好把答案關在門外。嵌套的倉全穿過去，停在
/// 最外面那一層倉上：再往上就真是別人的項目了。
///
/// Warning: **helix 不做這件事。** 它只 `which`（`Client::start`），
/// 文檔明說「Binaries must be in `$PATH`」；vim 根本沒有內建 LSP。這一條是我們自
/// 己加的，理由是包管理器把工具裝在項目裏已經是常態。代價是起服務器那一次多幾十
/// 個 `stat`——只在啓動那一次，不是每一幀。
///
/// Warning: **項目裏的優先於 `PATH`**。項目裏那一個跟這個項
/// 目的解釋器、依賴對得上，全局那一個不一定。
fn found_here(command: &str, from: Option<&Path>) -> Option<PathBuf> {
    if let Some(named) = named_with_a_path(command) {
        return named;
    }
    if let Some((at, _)) = in_the_project(command, from) {
        return Some(at);
    }
    on_path(command)
}

/// **Where a program named with a path is**, or `None` when `command` is a
/// bare name to be looked for.
fn named_with_a_path(command: &str) -> Option<Option<PathBuf>> {
    let named = Path::new(command);
    // **帶着路徑寫下來的就照那個路徑問。** `/` 也算一種路徑：Windows 收它，而一份
    // 配置常常是從另一臺機器抄過來的。後綴那一層同樣要認（見 `executable_in`）。
    if named.is_absolute() || command.contains('/') || command.contains(std::path::MAIN_SEPARATOR) {
        if named.is_file() {
            return Some(Some(named.to_path_buf()));
        }
        let found = (|| {
            let (dir, file) = (named.parent()?, named.file_name()?.to_str()?);
            executable_in(dir, file)
        })();
        return Some(found);
    }
    None
}

/// The program on `PATH`.
fn on_path(command: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).find_map(|dir| executable_in(&dir, command))
}

/// Whether the copy at `at` is the one `PATH` finds under this name.
fn is_paths_own(command: &str, at: &Path) -> bool {
    let same = |a: &Path, b: &Path| {
        a == b
            || matches!(
                (std::fs::canonicalize(a), std::fs::canonicalize(b)),
                (Ok(a), Ok(b)) if a == b
            )
    };
    on_path(command).is_some_and(|on| same(&on, at))
}

/// What [`locate`] answers.
enum Located {
    /// Run this one.
    At(PathBuf),
    /// The project keeps its own copy at `at`, in `folder`, and nobody has
    /// said whether `folder`'s programs may run. `fallback` is the one on
    /// `PATH`, if there is one.
    Ask {
        at: PathBuf,
        folder: PathBuf,
        fallback: Option<PathBuf>,
    },
    /// Neither the project nor `PATH` has one that may run.
    Missing,
}

/// **Which copy of `command` to run**, with what has been said about the
/// project folders ([`crate::trust`]): a folder's own copy only once it is
/// trusted, `PATH`'s otherwise.
fn locate(command: &str, from: Option<&Path>, trust: impl Fn(&Path) -> Trust) -> Located {
    if let Some(named) = named_with_a_path(command) {
        return named.map_or(Located::Missing, Located::At);
    }
    let Some((at, folder)) = in_the_project(command, from) else {
        return on_path(command).map_or(Located::Missing, Located::At);
    };
    // **`PATH`'s copy is the reader's own choice wherever it lies**: with
    // the project's environment activated, the copy in the project is the
    // one `PATH` names, and there is nothing to ask.
    if is_paths_own(command, &at) {
        return Located::At(at);
    }
    match trust(&folder) {
        Trust::Trusted => Located::At(at),
        Trust::Unknown => Located::Ask {
            at,
            folder,
            fallback: on_path(command),
        },
        Trust::Never | Trust::NotNow => on_path(command).map_or(Located::Missing, Located::At),
    }
}

/// **Which copy of a `[language.*]` command's program runs** ([`Servers::program_to_run`]).
pub(crate) enum ToRun {
    /// Run this one.
    At(PathBuf),
    /// The project keeps its own copy and nobody has said whether its folder
    /// may run it: the question is put, and nothing runs until it is answered.
    Asked,
    /// The project keeps its own copy, its folder is not trusted, and `PATH`
    /// has none.
    Untrusted,
    /// Neither the project nor `PATH` has one.
    Missing,
}

/// **A program started directly at `at`**, in its pixi environment when it
/// lives in one ([`in_its_environment`]): a `mojo` from `.pixi/envs` needs
/// that environment as much as `mojo-lsp-server` does.
///
/// Warning: **A `.venv` gets nothing added, and needs nothing.** The `mojo`
/// that `uv add mojo` or `pip install mojo` puts in `.venv/bin` is the
/// wheel's console script: its first line names the environment's own
/// Python, and it sets the `MODULAR_*` paths to the wheel and finds
/// `mblack` beside itself before it hands over to the compiler. So it runs
/// as it is, without the environment being activated.
pub(crate) fn command_at(at: &Path) -> Command {
    let mut command = Command::new(at);
    let _ = in_its_environment(&mut command, at);
    command
}

/// **Where the project keeps `command`**, and the folder that keeps it — the
/// one holding `.venv`, `.pixi` or `node_modules`, which is the folder that
/// is trusted or not.
fn in_the_project(command: &str, from: Option<&Path>) -> Option<(PathBuf, PathBuf)> {
    // 先量出邊界：最外層那個帶 `.git` 的祖先。一個都沒有就只爬到 `from` 自己。
    let outermost = from
        .into_iter()
        .flat_map(|d| d.ancestors())
        .filter(|step| step.join(".git").exists())
        .last();
    for step in from.into_iter().flat_map(|d| d.ancestors()) {
        for bin in BINS {
            if let Some(found) = executable_in(&step.join(bin), command) {
                return Some((found, step.to_path_buf()));
            }
        }
        for under in NESTED {
            let Ok(entries) = std::fs::read_dir(step.join(under)) else {
                continue;
            };
            // 同一個 `.pixi/envs` 底下可能有幾個環境，次序要穩，不然兩次啓動
            // 挑到不同的那一個。見 [`environment_rank`]。
            let mut names: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            let active = std::env::var_os("CONDA_PREFIX").map(PathBuf::from);
            names.sort_by_key(|env| (environment_rank(env, active.as_deref()), env.clone()));
            for env in names {
                for leaf in LEAVES {
                    let dir = match leaf.is_empty() {
                        true => env.clone(),
                        false => env.join(leaf),
                    };
                    if let Some(found) = executable_in(&dir, command) {
                        return Some((found, step.to_path_buf()));
                    }
                }
            }
        }
        if outermost.is_none_or(|top| step == top) {
            break;
        }
    }
    None
}

/// **幾個環境並排時先問哪一個**：正在用的那一個，再是 `default`，其餘按名字。
///
/// `pixi run` 與編輯器的擴展用的都是 `default`；別的環境（只給基準測試、只給文檔
/// 的那種）常常缺東西，按名字排會讓 `benchdoc` 排在 `default` 前面，起來的服務器
/// 找不到標準庫，整份檔報假錯。從 `pixi shell` 裏起的 yumete 帶着 `CONDA_PREFIX`，
/// 那個環境就是使用者此刻選的，排第一。
fn environment_rank(env: &Path, active: Option<&Path>) -> u8 {
    // `env` is found from the file's canonical path; `CONDA_PREFIX` is spelled
    // as the shell had it, through a link or without Windows' `\\?\`.
    if active.is_some_and(|a| a == env || std::fs::canonicalize(a).is_ok_and(|a| a == env)) {
        0
    } else if env.file_name() == Some("default".as_ref()) {
        1
    } else {
        2
    }
}

/// **一個裝在 pixi 環境裏的服務器要拿到那個環境**。
///
/// 沒有環境的 `mojo-lsp-server` 起得來、答得出話，答的是 **138 條假診斷**——
/// `unable to locate module 'std'`、`use of unknown declaration 'Int'`，整份檔從頭紅
/// 到尾。比沒有服務器還糟。
///
/// 原因是它找不到自己那套標準庫：`pixi run` 會設 `MODULAR_HOME`，而我們是直接
/// 拿絕對路徑起的。量過：`MODULAR_HOME` 一加，138 → **0**。
///
/// Warning: **這一支不特判 Mojo，判的是「它住在哪」。** 路徑長成
/// `…/.pixi/envs/<環境>/bin/<命令>` 就是「這個二進制屬於那個環境」，而一個環境裏
/// 的程序本來就該在那個環境裏跑。於是兩件事一起給：那個環境的 `bin` 排進 `PATH`
/// 的最前面（它要叫別的工具就叫到同一環境裏那一個），`share/max` 真的在就設
/// `MODULAR_HOME`。別的語言用不上第二條，而第一條對它們都是對的。
///
/// Answers the environment's name, the one the server is said to run in.
fn in_its_environment(command: &mut Command, at: &Path) -> Option<String> {
    let env = pixi_environment(at)?;
    let bin = env.join("bin");
    if let Some(path) = std::env::var_os("PATH") {
        let mut dirs = vec![bin];
        dirs.extend(std::env::split_paths(&path));
        if let Ok(joined) = std::env::join_paths(dirs) {
            command.env("PATH", joined);
        }
    }
    let max = env.join("share").join("max");
    if max.is_dir() {
        command.env("MODULAR_HOME", max);
    }
    env.file_name()
        .map(|name| name.to_string_lossy().into_owned())
}

/// **The pixi environment a program lives in**: `…/.pixi/envs/<name>`
/// for a program at `…/.pixi/envs/<name>/bin/<command>`, and `None` for
/// any other place.
fn pixi_environment(at: &Path) -> Option<&Path> {
    // `<環境>/bin/<命令>` → `<環境>`。兩級都要對得上，不然隨便一個 `bin/` 都算。
    let env = at
        .parent()
        .filter(|bin| bin.file_name() == Some("bin".as_ref()))
        .and_then(Path::parent)?;
    // 真的是 pixi 的環境纔算：`.pixi/envs/<名字>`。
    let pixi = env.parent().is_some_and(|envs| {
        envs.file_name() == Some("envs".as_ref())
            && envs
                .parent()
                .is_some_and(|p| p.file_name() == Some(".pixi".as_ref()))
    });
    pixi.then_some(env)
}

/// Start one server and get its threads going.
fn start(
    named: &yumete_config::Server,
    editor: &Editor,
    at: &Path,
    doorbell: Option<Doorbell>,
) -> std::io::Result<Server> {
    // Warning: **起的是找到的那一個絕對路徑**，不是配置裏那個名字——不然 `Command`
    // 自己又去問一遍 `PATH`，項目裏那一個白找了。
    let mut command = Command::new(at);
    let environment = in_its_environment(&mut command, at);
    let mut child = command
        .args(&named.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // Warning: **The project root, not the editor's cwd.** A server asked to
        // analyse a crate from somewhere else finds no `Cargo.toml` and
        // answers about nothing at all, silently.
        .current_dir(editor.lsp_root())
        .spawn()?;

    let (to, outgoing) = std::sync::mpsc::channel::<String>();
    let (incoming, from) = std::sync::mpsc::channel::<Notice>();

    // The writer: one pipe, one owner.
    let mut stdin = child.stdin.take().expect("piped");
    std::thread::spawn(move || {
        for message in outgoing {
            if stdin.write_all(&lsp::frame(&message)).is_err() || stdin.flush().is_err() {
                break;
            }
        }
    });

    // The reader: bytes in, whole messages out.
    let stdout = child.stdout.take().expect("piped");
    // `workspace/configuration` is answered on this thread, from the config.
    let settings = named.config.clone();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut buf: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            match reader.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => buf.extend_from_slice(&chunk[..n]),
            }
            while let Some(message) = lsp::take_frame(&mut buf) {
                trace("<<", &message);
                let notice = lsp::read_with(&message, HELLO, settings.as_ref());
                let answer = matches!(notice, Notice::Answer { .. });
                if incoming.send(notice).is_err() {
                    return;
                }
                if let (true, Some(ring)) = (answer, &doorbell) {
                    ring();
                }
            }
        }
    });

    // Warning: **stderr must be read or the server wedges** when its pipe fills.
    // The last [`TAIL_LINES`] lines are kept, on this thread and off the
    // editor's, for the log when the server is lost; the rest is the server's
    // own business.
    let stderr_tail: Tail = Default::default();
    if let Some(stderr) = child.stderr.take() {
        let tail = stderr_tail.clone();
        std::thread::spawn(move || {
            use std::io::BufRead;
            let mut reader = BufReader::new(stderr);
            let mut line: Vec<u8> = Vec::new();
            while matches!(reader.read_until(b'\n', &mut line), Ok(n) if n > 0) {
                if let Ok(mut tail) = tail.lock() {
                    if tail.len() == TAIL_LINES {
                        tail.pop_front();
                    }
                    tail.push_back(String::from_utf8_lossy(&line).trim_end().to_string());
                }
                line.clear();
            }
        });
    }

    let server = Server {
        child: Some(child),
        to,
        from,
        ready: false,
        queued: Vec::new(),
        open: HashSet::new(),
        version: 0,
        waiting: true,
        next_ask: FIRST_ASK,
        asked_where: None,
        asked_what: None,
        asked_pointer: None,
        asked_signature: None,
        asked_signature_doc: None,
        asked_refs: None,
        asked_highlights: None,
        asked_symbols: None,
        asked_rename: None,
        asked_format: None,
        asked_actions: None,
        raw: HashMap::new(),
        working: HashSet::new(),
        started: std::time::Instant::now(),
        working_since: None,
        asked_next: None,
        configured: named.config.as_ref().map(lsp::did_change_configuration),
        said_it_is: None,
        environment,
        asked_exec: HashMap::new(),
        told: 0,
        stderr_tail,
    };
    server.say_now(lsp::initialize(
        HELLO,
        &editor.lsp_root(),
        named.config.as_ref(),
    ));
    Ok(server)
}

/// **The whole conversation, when `YUMETE_LSP_TRACE` names a file.**
///
/// A language server bug looks exactly like a bug here, and the only thing
/// that tells them apart is the bytes that crossed. Off unless asked for: the
/// file grows by the size of the document on every keystroke.
pub(crate) fn trace(way: &str, message: &str) {
    let Some(path) = std::env::var_os("YUMETE_LSP_TRACE") else {
        return;
    };
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let short: String = message.chars().take(400).collect();
        let _ = writeln!(file, "{way} {short}");
    }
}

// Warning: **測試模組一律擺在檔尾。** `yumete-core/tests/suite/messages.rs` 那張「每個標籤都
// 有條目」的網把源碼切在**第一個**頂格的 `#[cfg(test)]\nmod ` 處——擺在檔案中間，
// 它後面的生產代碼就整段從網裏消失，於是那裏加一則文案，面板上直接印標籤而測試
// 全綠。
#[cfg(test)]
mod tests {
    use super::*;
    use yumete_core::problem::{Problem, Severity};

    impl Servers {
        /// A server with no process behind it: a channel each way, and the
        /// handshake already done.
        ///
        /// What this buys is the ability to test **the rule** — one `didOpen`
        /// per file, a `didChange` only after the typing stops, a dead server
        /// taking its complaints with it — without a `rust-analyzer` on the
        /// machine, and in no time at all.
        fn pretend(language: &str) -> (Servers, Receiver<String>, Sender<Notice>) {
            let mut servers = Servers {
                settle: std::time::Duration::ZERO,
                ..Default::default()
            };
            // Warning: **要用出廠配置裏那個命令名**。`running` 按**命令名**存，而 `follow` 的判準是
            // 「這個命令還沒跑着就起一個」——假服務器掛在語言名下面的話它看不見，於是測試裏
            // **真的把機器上的 rust-analyzer 起了起來**：慢，而且多出一個誰都
            // 沒答的服務器，把「全都答空了纔說沒有」那一條卡在半路上。
            let (heard, tell) = servers.pretend_one(language, &Self::findable());
            (servers, heard, tell)
        }

        /// **一個一定找得到的命令名**：測試自己那個執行檔的絕對路徑。
        ///
        /// Warning: **自測不許問機器上裝了什麽。** 用出廠配置裏那個
        /// `rust-analyzer` 的話，`why_it_cannot_ask` 第二關問的是「這臺機器上裝
        /// 了沒有」——裝了的機器上綠，沒裝的機器上紅。要驗的是**規則**，不是
        /// 這臺機器裝了什麽。
        ///
        /// 絕對路徑，`found_here` 照「帶着路徑寫下來的」那一支答，所以永遠在。而
        /// 它同時還是 `running` 裏那個假服務器的名字，於是 `follow` 看得見它已經
        /// 跑着，一個真的服務器都不會被起起來。
        fn findable() -> String {
            std::env::current_exe()
                .expect("測試自己的執行檔")
                .display()
                .to_string()
        }

        /// 出廠配置，只把這種語言那一行換成一個一定找得到的命令。
        fn stocked(language: &str) -> yumete_config::Config {
            let mut lsp = yumete_config::factory_servers();
            lsp.insert(
                language.to_string(),
                vec![yumete_config::Server {
                    command: Self::findable(),
                    ..Default::default()
                }],
            );
            yumete_config::Config {
                lsp,
                ..Default::default()
            }
        }

        /// 再給同一種語言添一個——`ruff` 挑毛病、`pylsp` 講文檔那一種（#425）。
        ///
        /// 回的是那一個的兩頭：讀它說出去的話，和替它說話。
        fn pretend_one(
            &mut self,
            language: &str,
            command: &str,
        ) -> (Receiver<String>, Sender<Notice>) {
            let (to, heard) = std::sync::mpsc::channel::<String>();
            let (tell, from) = std::sync::mpsc::channel::<Notice>();
            self.serving
                .entry(language.to_string())
                .or_default()
                .push(command.to_string());
            self.running.insert(
                command.to_string(),
                Server {
                    child: None,
                    to,
                    from,
                    ready: true,
                    queued: Vec::new(),
                    open: HashSet::new(),
                    version: 0,
                    waiting: false,
                    next_ask: FIRST_ASK,
                    asked_where: None,
                    asked_what: None,
                    asked_pointer: None,
                    asked_signature: None,
                    asked_signature_doc: None,
                    asked_refs: None,
                    asked_highlights: None,
                    asked_symbols: None,
                    asked_rename: None,
                    asked_format: None,
                    asked_actions: None,
                    raw: HashMap::new(),
                    working: HashSet::new(),
                    started: std::time::Instant::now(),
                    working_since: None,
                    asked_next: None,
                    configured: None,
                    said_it_is: Some((None, None)),
                    environment: None,
                    asked_exec: HashMap::new(),
                    told: 0,
                    stderr_tail: Default::default(),
                },
            );
            (heard, tell)
        }
    }

    /// A real file on disk, opened — a server answers about files, and an
    /// unnamed buffer has no URI to answer about.
    fn editor_on(name: &str, text: &str) -> (Editor, PathBuf) {
        let dir = tmp().join(format!("yumete-lsp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        let mut editor = Editor::new();
        editor.open_file(&path).unwrap();
        (editor, path)
    }

    /// **一個命令按這個平臺的規矩找**：Windows 上問 `foo` 要找得到
    /// `foo.exe`，unix 上一個檔叫什麽就是什麽。
    ///
    /// Warning: **Windows 上別比完整路徑。** `PATHEXT` 裏寫的是 `.EXE`，拼出來的
    /// 就是 `foo.EXE`——那邊路徑不分大小寫，檔是同一個，而字串不是同一個。
    #[test]
    fn a_command_is_looked_for_with_the_suffixes_this_platform_uses() {
        let dir = tmp().join(format!("yumete-exe-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("plain-9x"), "x").unwrap();
        std::fs::write(dir.join("suffixed-9x.exe"), "x").unwrap();

        // 裸名字兩邊都認。
        assert_eq!(executable_in(&dir, "plain-9x"), Some(dir.join("plain-9x")));
        // 一個目錄裏沒有的，兩邊都是沒有。
        assert_eq!(executable_in(&dir, "absent-9x"), None);
        // 帶後綴那一個只有 Windows 找得到。
        let found = executable_in(&dir, "suffixed-9x");
        assert_eq!(found.is_some(), cfg!(windows), "{found:?}");
        // 命令自己帶了後綴就照原樣問，兩邊都一樣。
        assert_eq!(
            executable_in(&dir, "suffixed-9x.exe"),
            Some(dir.join("suffixed-9x.exe"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn method(message: &str) -> String {
        let value: serde_json::Value = serde_json::from_str(message).expect(message);
        value["method"].as_str().unwrap_or_default().to_string()
    }

    /// `$TMPDIR`，照編輯器的說法拼——`Buffer::open` 解析軟鏈接。
    fn tmp() -> std::path::PathBuf {
        let dir = std::env::temp_dir();
        std::fs::canonicalize(&dir).unwrap_or(dir)
    }

    #[test]
    fn a_file_is_opened_once_and_changed_after_that() {
        let config = Servers::stocked("rust");
        let (mut editor, _path) = editor_on("a.rs", "fn main() {}\n");
        let (mut servers, heard, _tell) = Servers::pretend("rust");

        servers.follow(&mut editor, &config);
        assert_eq!(method(&heard.try_recv().unwrap()), "textDocument/didOpen");
        // Warning: **Nothing changed, so nothing is said.** Otherwise every turn of
        // the event loop — every cursor move — would re-send the file.
        servers.follow(&mut editor, &config);
        assert!(heard.try_recv().is_err(), "一個字沒改就不再說");

        editor.on_key(yumete_core::input::Key::Char('i'));
        editor.on_key(yumete_core::input::Key::Char('x'));
        // The first pass after a change starts the settle; the second sends.
        servers.follow(&mut editor, &config);
        servers.follow(&mut editor, &config);
        assert_eq!(method(&heard.try_recv().unwrap()), "textDocument/didChange");
    }

    /// **有一張補全單子等著的時候，那一發不等節流**。
    ///
    /// 上一支測的是平常那條路：第一趡起表、第二趡才發。補全單子要等這一發
    /// 才問得出去，節流的話那三百毫秒整條加在單子前面，而補全要即時。
    #[test]
    fn a_waiting_completion_sends_the_text_at_once() {
        let config = Servers::stocked("rust");
        let (mut editor, _path) = editor_on("b.rs", "fn main() {}\n");
        let (mut servers, heard, _tell) = Servers::pretend("rust");

        servers.follow(&mut editor, &config);
        assert_eq!(method(&heard.try_recv().unwrap()), "textDocument/didOpen");

        editor.on_key(yumete_core::input::Key::Char('i'));
        editor.on_key(yumete_core::input::Key::Char('x'));
        assert!(
            editor.completion_is_waiting(),
            "打了一個字母，補全問題排上了"
        );
        // **一趡就發出去**——不是第二趡。
        servers.follow(&mut editor, &config);
        assert_eq!(method(&heard.try_recv().unwrap()), "textDocument/didChange");
    }

    /// **問不出去的五種，一種一句話**：服務器沒有起來，和起來了卻沒有相關文檔，
    /// 是兩回事。
    ///
    /// Warning: **這五種不能共用一句話。** `no_hover()` 的「服務器對這個沒什麽可
    /// 說的」字面上是「它答了，說沒有」，服務器根本沒起來的時候說它就是說謊。
    #[test]
    fn a_question_that_cannot_be_asked_says_which_of_the_five_it_is() {
        let none = yumete_config::Config::default();
        let stocked = Servers::stocked("rust");
        let (editor, _path) = editor_on("c.rs", "fn main() {}\n");

        // 一、設置裏這個語言根本沒寫服務器。
        let bare = Servers::default();
        assert_eq!(
            bare.why_it_cannot_ask(&editor, &none, "rust")
                .map(|c| c.word),
            Some(say!("lsp.no-server-configured", "rust")),
        );

        // 二、寫了，可這臺機器上一個都找不到。說的是它找的那個名字。
        let missing = yumete_config::Config {
            lsp: std::iter::once((
                "rust".to_string(),
                vec![yumete_config::Server {
                    command: "no-such-analyzer".into(),
                    ..Default::default()
                }],
            ))
            .collect(),
            ..Default::default()
        };
        assert_eq!(
            bare.why_it_cannot_ask(&editor, &missing, "rust")
                .map(|c| c.word),
            Some(say!("lsp.not-installed", "no-such-analyzer")),
        );

        // 三、稿子還沒存盤——服務器答的是檔案。
        let (fresh, _heard, _tell) = Servers::pretend("rust");
        let blank = Editor::new();
        assert_eq!(
            fresh
                .why_it_cannot_ask(&blank, &stocked, "rust")
                .map(|c| c.word),
            Some(say!("lsp.buffer-unsaved")),
        );

        // 四、試過了，起不來，此後不再試。
        let mut written_off = Servers::default();
        written_off.failed.insert("rust".to_string());
        if yumete_config::factory_servers().contains_key("rust") {
            let told = written_off
                .why_it_cannot_ask(&editor, &stocked, "rust")
                .map(|c| c.word);
            // 這臺機器上那個命令可能真的不在，那時二先答——兩句都對，不是這一條要釘的。
            assert!(
                told == Some(say!("lsp.start-failed"))
                    || matches!(&told, Some(t) if t.contains("找不到")),
                "{told:?}"
            );
        }

        // 五、起來了、也 ready 了：問得出去，不說話。
        let (ready, _heard, _tell) = Servers::pretend("rust");
        assert!(
            ready.why_it_cannot_ask(&editor, &stocked, "rust").is_none(),
            "問得出去"
        );

        // **只有「正在起」那一種是暫時的**，而只有暫時的那一種纔留着問話。
        // 前四種再等多久都不會變。
        let (mut starting, _h, _t) = Servers::pretend("rust");
        for server in starting.running.values_mut() {
            server.ready = false;
        }
        let waiting = starting.why_it_cannot_ask(&editor, &stocked, "rust");
        assert_eq!(
            waiting.as_ref().map(|c| c.word.clone()),
            Some(say!("lsp.starting"))
        );
        assert!(
            waiting.is_some_and(|c| c.for_now),
            "正在起：等一下就問得出去"
        );
        assert!(
            bare.why_it_cannot_ask(&editor, &none, "rust")
                .is_some_and(|c| !c.for_now),
            "沒配服務器：等多久都一樣"
        );
    }

    /// **幾個 pixi 環境並排時，`default` 先於按名字排在它前面的那一個**，而
    /// `pixi shell` 裏正在用的那一個又先於 `default`。
    #[test]
    fn the_default_pixi_environment_answers_before_one_named_ahead_of_it() {
        let envs = Path::new("/p/.pixi/envs");
        let mut names = [
            envs.join("default"),
            envs.join("benchdoc"),
            envs.join("zeta"),
        ];
        names.sort_by_key(|env| (environment_rank(env, None), env.clone()));
        assert_eq!(names[0], envs.join("default"));
        assert_eq!(names[1], envs.join("benchdoc"));
        let active = envs.join("zeta");
        names.sort_by_key(|env| (environment_rank(env, Some(&active)), env.clone()));
        assert_eq!(names[0], active);
        assert_eq!(names[1], envs.join("default"));
    }

    /// **A project's own copy runs only once its folder is trusted** (#1112):
    /// until something is said it is asked about, with `PATH`'s copy as the
    /// way out; `n` and `x` take `PATH`'s, or none.
    #[test]
    fn a_projects_own_server_waits_for_its_folder_to_be_trusted() {
        let dir = tmp().join(format!("yumete-trust-bins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let deep = dir.join("src");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        let bin = dir.join(".venv/bin");
        std::fs::create_dir_all(&bin).unwrap();
        // `sh` is on every `PATH`, so the project's `sh` has a way out;
        // `lonely-9x` has none.
        for name in ["sh", "lonely-9x"] {
            std::fs::write(bin.join(name), "#!/bin/sh\n").unwrap();
        }
        match locate("sh", Some(&deep), |_| Trust::Unknown) {
            Located::Ask {
                at,
                folder,
                fallback,
            } => {
                assert_eq!(at, bin.join("sh"));
                assert_eq!(folder, dir, "the folder that holds .venv");
                assert!(fallback.is_some(), "PATH has one");
            }
            _ => panic!("nothing said yet: asked"),
        }
        assert!(
            matches!(locate("sh", Some(&deep), |_| Trust::Trusted), Located::At(at) if at == bin.join("sh")),
            "trusted: the project's own"
        );
        for no in [Trust::Never, Trust::NotNow] {
            assert!(
                matches!(locate("sh", Some(&deep), |_| no), Located::At(at) if at != bin.join("sh")),
                "{no:?}: PATH's"
            );
            assert!(
                matches!(locate("lonely-9x", Some(&deep), |_| no), Located::Missing),
                "{no:?}, and PATH has none: none"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A language's command finds its program as a server does**: the
    /// project's `mojo`, from `.venv/bin` (uv, pip) or `.pixi/envs` (pixi),
    /// asked about first, run once trusted, refused once excluded; and only
    /// the pixi one is given an environment.
    #[test]
    fn a_formatters_program_is_found_in_the_project_behind_the_trust_question() {
        for (case, bin) in [("venv", ".venv/bin"), ("pixi", ".pixi/envs/default/bin")] {
            let dir = tmp().join(format!("yumete-trust-runner-{case}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join(".git")).unwrap();
            std::fs::create_dir_all(dir.join(bin)).unwrap();
            std::fs::create_dir_all(dir.join(".pixi/envs/default/share/max")).unwrap();
            let program = "yumete-sample-mojo-9x";
            std::fs::write(dir.join(bin).join(program), "#!/bin/sh\n").unwrap();
            let file = dir.join("a.mojo");
            std::fs::write(&file, "fn main():\n    pass\n").unwrap();
            let mut editor = Editor::new();
            editor.open_file(&file).unwrap();
            let (mine, folder) =
                in_the_project(program, Some(&Servers::look_from(&editor))).expect("found");

            let mut servers = Servers::default();
            assert!(matches!(
                servers.program_to_run(&mut editor, program),
                ToRun::Asked
            ));
            assert!(editor.query().is_some(), "{case}: asked before it runs");
            servers.trust.say(&folder, Trust::Trusted, None).unwrap();
            assert!(
                matches!(servers.program_to_run(&mut editor, program), ToRun::At(at) if at == mine),
                "{case}: trusted, the project's own"
            );
            servers.trust.say(&folder, Trust::Never, None).unwrap();
            assert!(
                matches!(
                    servers.program_to_run(&mut editor, program),
                    ToRun::Untrusted
                ),
                "{case}: excluded, and PATH has none"
            );

            let given: std::collections::HashMap<String, String> = command_at(&mine)
                .get_envs()
                .filter_map(|(k, v)| {
                    Some((
                        k.to_string_lossy().into_owned(),
                        v?.to_string_lossy().into_owned(),
                    ))
                })
                .collect();
            match case {
                "pixi" => {
                    assert!(given["MODULAR_HOME"].ends_with("max"), "{given:?}");
                    assert!(given["PATH"].starts_with(&*mine.parent().unwrap().to_string_lossy()));
                }
                _ => assert!(given.is_empty(), "a .venv's mojo sets its own: {given:?}"),
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// **項目自己帶的那個可執行檔找得到，而且贏過 `PATH`**。
    ///
    /// 包管理器把工具裝在項目文件夾裏（pixi、uv、`.env` 這一類）是常事。從檔所在
    /// 的目錄起往上一級一級找，直到找到合適的；都沒有纔用 `PATH` 上的。
    ///
    /// Warning: **helix 不做這件事**（只 `which`，`Client::start`），
    /// vim 沒有內建 LSP。這一條是我們自己加的。
    #[test]
    fn a_server_that_lives_in_the_project_is_found_before_the_one_on_the_path() {
        let dir = tmp().join(format!("yumete-bins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // 一棵假的項目樹：根上有 `.git` 和 pixi 的環境，稿子埋在兩層底下。
        let deep = dir.join("crates/one/src");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        let bin = dir.join(".pixi/envs/default/bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("pylsp"), "#!/bin/sh\n").unwrap();

        // 從稿子那一層起往上爬，爬到根上找着。
        let found = found_here("pylsp", Some(&deep)).expect("項目裏那一個");
        assert_eq!(found, bin.join("pylsp"), "用的是項目裏那一個");

        // `.venv/bin` 也認，而且它排在 `.pixi` 前面（同一級的次序寫死在 `BINS`）。
        let venv = dir.join("crates/one/.venv/bin");
        std::fs::create_dir_all(&venv).unwrap();
        std::fs::write(venv.join("pylsp"), "#!/bin/sh\n").unwrap();
        assert_eq!(
            found_here("pylsp", Some(&deep)),
            Some(venv.join("pylsp")),
            "更近的那一級先答",
        );

        // Warning: **嵌套的倉要穿過去，停在最外那一層**。
        // 像 `yuhao-ime/yumete/scripts/x.py` 這樣的樹：`yumete` 自己是一個倉，而
        // pixi 的環境在上一級的 `yuhao-ime`。停在第一個 `.git` 上正好把答案關在
        // 門外。
        let inner = dir.join("crates/one");
        std::fs::create_dir_all(inner.join(".git")).unwrap();
        std::fs::remove_dir_all(&venv).unwrap();
        assert_eq!(
            found_here("pylsp", Some(&deep)),
            Some(bin.join("pylsp")),
            "裏面那一層倉不擋路，外面那個 pixi 找得到",
        );

        // 可再往上就是別人的項目了：最外那一層之外的不許找。
        let above = dir
            .parent()
            .unwrap()
            .join(format!("yumete-above-{}", std::process::id()));
        std::fs::create_dir_all(above.join(".venv/bin")).unwrap();
        std::fs::write(above.join(".venv/bin/lonely-9x"), "#!/bin/sh\n").unwrap();
        assert_eq!(
            found_here("lonely-9x", Some(&deep)),
            None,
            "爬不出最外那一層倉"
        );

        // 找不到就回 `PATH` 上那一個：`sh` 哪臺機器都有。
        assert!(found_here("sh", Some(&deep)).is_some(), "退回 PATH");

        // **Every language's server is looked for in the project**, JSON's
        // too: a clone's `node_modules/.bin` is found, and runs only once the
        // folder is trusted ([`locate`]).
        let node = dir.join("node_modules/.bin");
        std::fs::create_dir_all(&node).unwrap();
        std::fs::write(node.join("vscode-json-language-server"), "#!/bin/sh\n").unwrap();
        let config = yumete_config::Config::from_toml("");
        let commands = |language: &str| -> Vec<String> {
            Servers::all_named(&config, language, Some(&deep))
                .iter()
                .map(|s| s.command.clone())
                .collect()
        };
        assert!(
            commands("json").contains(&"vscode-json-language-server".to_string()),
            "found in the project, to be asked about"
        );
        assert!(
            commands("python").contains(&"pylsp".to_string()),
            "Python's from the project"
        );

        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&above);
    }

    /// **打開程序文件的那一刻就說沒有，而且每個語言只說一次**。
    #[test]
    fn opening_a_file_says_once_that_this_machine_has_no_server_for_it() {
        // 出廠給 python 配了四個候選，而這臺跑測試的機器上多半一個都沒有。
        let config = Servers::stocked("rust");
        let (mut editor, _path) = editor_on("d.py", "import decimal\n");
        let mut servers = Servers::default();
        servers.follow(&mut editor, &config);
        let said = servers.says.take();
        let Some(said) = said else {
            // 這臺機器上真的裝了一個：那就該起得來，也就沒話說。
            assert!(servers.running.contains_key("python"), "沒說話就得是起來了");
            return;
        };
        // Warning: **四個全列出來**，不是只說第一個——讀者於是知道裝哪一個都行。
        for command in ["ty", "ruff", "pylsp", "jedi-language-server"] {
            assert!(said.contains(command), "要列全：{said:?} 少了 {command}");
        }

        // 每個語言只說一次：再開一份 `.py` 一個字都不說。
        let (mut again, _path) = editor_on("e.py", "import json\n");
        servers.follow(&mut again, &config);
        assert!(servers.says.is_none(), "說過就不再說：{:?}", servers.says);
    }

    /// **Prose takes helix's lists, and says nothing without them**:
    /// Markdown's servers start when installed; on a machine with none, a
    /// manuscript opens without a word about servers.
    #[test]
    fn a_manuscript_without_its_servers_says_nothing() {
        let config = Servers::stocked("rust");
        assert!(config
            .lsp
            .get("markdown")
            .is_some_and(|v| v.iter().any(|s| s.command == "marksman")));
        let (mut editor, _path) = editor_on("第一章.md", "那年冬天。\n");
        let mut servers = Servers::default();
        servers.follow(&mut editor, &config);
        assert!(
            servers.says.is_none() || !servers.running.is_empty(),
            "{:?}",
            servers.says
        );
        assert!(
            servers
                .says
                .as_deref()
                .is_none_or(|s| !s.contains("marksman")),
            "no 「not installed」 for a manuscript: {:?}",
            servers.says
        );
    }

    #[test]
    fn what_a_server_says_lands_on_the_page() {
        let config = Servers::stocked("rust");
        let (mut editor, path) = editor_on("b.rs", "fn main() {}\n");
        let (mut servers, _heard, tell) = Servers::pretend("rust");
        servers.follow(&mut editor, &config);

        tell.send(Notice::Said {
            path: path.clone(),
            said: vec![Problem {
                line: 0,
                utf16_column: 3,
                severity: Severity::Error,
                message: "說不通".into(),
                source: Some("rustc".into()),
                code: None,
            }],
            raw: Vec::new(),
        })
        .unwrap();
        assert!(servers.collect(&mut editor), "有東西來了");
        assert_eq!(editor.problem_on_line(0), Some(Severity::Error));
        assert_eq!(editor.problem_count(), 1);

        // Warning: **A server that dies takes its complaints with it.** Leaving them
        // would show errors from a program that is no longer looking, for as
        // long as the session lasted.
        drop(tell);
        assert!(servers.collect(&mut editor), "死了也是一件事");
        assert_eq!(editor.problem_count(), 0, "話跟着走");
        assert!(servers.says.is_some(), "而且說一聲");
        // …and one that **had been working** is not written off: the next file
        // starts a fresh one, which is the whole of 「崩了要能自己重起」.
        assert!(servers.failed.is_empty(), "崩了不等於這臺機器沒有它");
    }

    /// **一個死掉的服務器，它那個子進程要收走**。
    ///
    /// 扔掉一個 `Child` 既不殺它也不收它：管子斷了那條路留下的是一個沒人管的程
    /// 序，手裏還攥着那根管子和它那幾百兆。
    // 這一支收它的是 `bury`，而 clippy 跟不進那個 `struct`——它只看見子進程被
    // 搬走了。下面結尾還無條件 `kill` ＋ `wait` 一次。
    #[allow(clippy::zombie_processes)]
    #[test]
    fn losing_a_server_reaps_its_child() {
        let (mut servers, _heard, _tell) = Servers::pretend("rust");
        // 一個真的、不會自己退的子進程，替那個「還活着、只是管子斷了」的服務器。
        let child = std::process::Command::new("sleep")
            .arg("30")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn sleep");
        if let Some(server) = servers.running.get_mut(&Servers::findable()) {
            server.child = Some(child);
        }
        let mut buried = servers.bury(&Servers::findable()).expect("那條記錄在");
        let child = buried.child.as_mut().expect("子進程在");
        // Warning: **先看一眼，再無論如何收一次**：斷言炸了也不許留一個 `sleep` 在機器
        // 上（clippy 的 `zombie_processes` 攔的就是這個）。
        let reaped = matches!(child.try_wait(), Ok(Some(_)));
        let _ = child.kill();
        let _ = child.wait();
        assert!(reaped, "殺過也收過了——扔掉它只會留一個沒人管的程序");
    }

    #[test]
    fn a_request_from_the_server_is_answered_rather_than_left_hanging() {
        let (mut editor, _path) = editor_on("c.rs", "fn main() {}\n");
        let (mut servers, heard, tell) = Servers::pretend("rust");
        tell.send(Notice::Asked {
            id: "7".into(),
            result: "null".into(),
        })
        .unwrap();
        servers.collect(&mut editor);
        let answer: serde_json::Value =
            serde_json::from_str(&heard.try_recv().expect("答了")).unwrap();
        assert_eq!(answer["id"], 7, "Warning: 不答，服務器可能就在那兒等着");
    }

    /// **A server's `config` is pushed once it is ready**, right
    /// after `initialized`, as helix does.
    #[test]
    fn a_server_s_config_is_pushed_once_it_is_ready() {
        let (mut editor, _path) = editor_on("e.rs", "fn main() {}\n");
        let (mut servers, heard, tell) = Servers::pretend("rust");
        let server = servers
            .running
            .get_mut(&Servers::findable())
            .expect("the pretend one");
        server.ready = false;
        server.configured = Some(lsp::did_change_configuration(
            &serde_json::json!({ "provideFormatter": true }),
        ));
        tell.send(Notice::Ready {
            signature_triggers: Vec::new(),
            name: None,
            version: None,
        })
        .unwrap();
        servers.collect(&mut editor);
        let said: Vec<serde_json::Value> = heard
            .try_iter()
            .map(|m| serde_json::from_str(&m).unwrap())
            .collect();
        assert_eq!(said[0]["method"], "initialized");
        assert_eq!(said[1]["method"], "workspace/didChangeConfiguration");
        assert_eq!(
            said[1]["params"]["settings"],
            serde_json::json!({ "provideFormatter": true })
        );
    }

    /// **A started server is given its `config`**: it is in the
    /// `initialize` that goes down the pipe, and a `workspace/configuration`
    /// it asks is answered from it. Unix only: the fake server is a shell
    /// script, which says one request and keeps what it is sent.
    #[cfg(unix)]
    #[test]
    fn a_started_server_is_given_its_config_and_asked_settings_come_from_it() {
        let dir = tmp().join(format!("yumete-lsp-config-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let said = lsp::frame(
            r#"{"jsonrpc":"2.0","id":3,"method":"workspace/configuration","params":{"items":[{"section":"json"},{"section":"css"}]}}"#,
        );
        std::fs::write(dir.join("said"), &said).unwrap();
        let got = dir.join("got");
        let program = dir.join("fake-server");
        std::fs::write(
            &program,
            format!(
                "#!/bin/sh\ncat '{}'\ncat > '{}'\n",
                dir.join("said").display(),
                got.display()
            ),
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();

        let config = serde_json::json!({ "provideFormatter": true, "json": { "validate": { "enable": true } } });
        let named = yumete_config::Server {
            command: "fake-server".into(),
            config: Some(config.clone()),
            ..Default::default()
        };
        let mut server =
            start(&named, &Editor::new(), &program, None).expect("the fake server starts");

        let timeout = std::time::Duration::from_secs(5);
        let Ok(Notice::Asked { id, result }) = server.from.recv_timeout(timeout) else {
            panic!("the request came")
        };
        assert_eq!(id, "3");
        let result: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert_eq!(
            result,
            serde_json::json!([{ "validate": { "enable": true } }, null])
        );

        let start_at = std::time::Instant::now();
        let hello = loop {
            let mut bytes = std::fs::read(&got).unwrap_or_default();
            if let Some(message) = lsp::take_frame(&mut bytes) {
                break message;
            }
            assert!(
                start_at.elapsed() < timeout,
                "the initialize reached the server"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        let hello: serde_json::Value = serde_json::from_str(&hello).unwrap();
        assert_eq!(hello["method"], "initialize");
        assert_eq!(hello["params"]["initializationOptions"], config);

        if let Some(child) = server.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A reader turning one of the built-in servers off.
    #[test]
    fn an_empty_command_means_no_server_for_that_language() {
        let mut lsp = yumete_config::factory_servers();
        lsp.insert("rust".into(), vec![yumete_config::Server::default()]);
        let config = yumete_config::Config {
            lsp,
            ..Default::default()
        };
        let (mut editor, _path) = editor_on("d.rs", "fn main() {}\n");
        let mut servers = Servers::default();
        servers.follow(&mut editor, &config);
        assert!(servers.running.is_empty(), "關掉了就不起");
    }

    /// **一串候選，用 PATH 上第一個裝了的**。
    ///
    /// Warning: **一串名字表達不了**：helix 給 python 列的五個各有各的參數
    /// （`ruff server`、`ty server`，而 `jedi-language-server` 不帶參數），所以
    /// 這是一串**表**，不是一串字符串。
    #[test]
    fn the_first_candidate_that_is_installed_is_the_one_that_answers() {
        let here = std::env::current_exe().expect("這個測試自己");
        let me = here.to_string_lossy().into_owned();
        let one = |command: &str| yumete_config::Server {
            command: command.to_string(),
            ..Default::default()
        };
        let config = yumete_config::Config {
            lsp: std::collections::HashMap::from([(
                "rust".to_string(),
                // 前兩個機器上没有，第三個是這個測試自己的執行檔——一定在。
                vec![
                    one("nothing-called-this-exists"),
                    one("nor-this-one"),
                    one(&me),
                ],
            )]),
            ..Default::default()
        };
        assert_eq!(
            Servers::named(&config, "rust", None).map(|s| s.command.as_str()),
            Some(me.as_str()),
            "跳過没裝的，停在第一個裝了的"
        );

        // 一個都没裝，就當這種語言没有服務器——而不是硬起一個起不來的。
        let none = yumete_config::Config {
            lsp: std::collections::HashMap::from([(
                "rust".to_string(),
                vec![one("nothing-called-this-exists")],
            )]),
            ..Default::default()
        };
        assert!(Servers::named(&none, "rust", None).is_none());
    }

    /// Warning: **One that never got up is written off.** A rustup shim
    /// (`~/.cargo/bin/rust-analyzer`) whose component is not installed starts,
    /// prints one line to stderr and exits. `spawn()` succeeds, `try_wait` says
    /// it is gone, and「a working server that has just stopped」is the wrong
    /// reading: retrying would make one process per turn of the event loop.
    #[test]
    fn a_server_that_dies_before_it_ever_answers_is_not_started_again() {
        let (mut editor, _path) = editor_on("f.rs", "fn main() {}\n");
        let (mut servers, _heard, tell) = Servers::pretend("rust");
        servers.running.get_mut(&Servers::findable()).unwrap().ready = false;
        drop(tell);
        servers.collect(&mut editor);
        assert!(servers.failed.contains("rust"), "不再試了");
        assert!(servers.says.is_some(), "說一聲為什麼");

        // …and a later `follow` really does not start another one.
        let config = Servers::stocked("rust");
        servers.follow(&mut editor, &config);
        assert!(servers.running.is_empty());
    }

    /// **pixi 環境裏的服務器拿得到那個環境**。
    ///
    /// 判的是路徑的形狀，不是命令的名字——`.pixi/envs/<名>/bin/<命令>`。
    #[test]
    fn a_server_out_of_a_pixi_environment_is_given_that_environment() {
        let dir = std::env::temp_dir().join(format!("yumete-pixi-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let env = dir.join(".pixi").join("envs").join("default");
        std::fs::create_dir_all(env.join("bin")).unwrap();
        std::fs::create_dir_all(env.join("share").join("max")).unwrap();
        let exe = env.join("bin").join("mojo-lsp-server");
        std::fs::write(&exe, "").unwrap();

        let mut command = std::process::Command::new(&exe);
        in_its_environment(&mut command, &exe);
        let given: std::collections::HashMap<_, _> = command
            .get_envs()
            .filter_map(|(k, v)| {
                Some((
                    k.to_string_lossy().into_owned(),
                    v?.to_string_lossy().into_owned(),
                ))
            })
            .collect();
        assert_eq!(
            given.get("MODULAR_HOME").map(String::as_str),
            Some(env.join("share").join("max").to_string_lossy().as_ref()),
            "標準庫找得着——沒有它 mojo-lsp-server 會報 138 條假診斷"
        );
        assert!(
            given
                .get("PATH")
                .is_some_and(|p| p.starts_with(env.join("bin").to_string_lossy().as_ref())),
            "同一個環境的 bin 排在最前：{given:?}"
        );

        // 不在 pixi 環境裏的照舊什麼都不給——`PATH` 由父進程繼承就好。
        let plain = dir.join("bin");
        std::fs::create_dir_all(&plain).unwrap();
        let other = plain.join("rust-analyzer");
        std::fs::write(&other, "").unwrap();
        let mut command = std::process::Command::new(&other);
        in_its_environment(&mut command, &other);
        assert_eq!(command.get_envs().count(), 0, "不是 pixi 環境就不動它");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **起來了卻不回 `initialize`，十秒之後就不等了**。
    ///
    /// 和上一條的分別是進程還活着：管子沒斷，`try_wait` 說它在跑，所以那兩條路
    /// 都看不見它。看不見的代價是 `gd` 永遠停在「啓動中，請稍候」。
    #[test]
    fn a_server_that_never_answers_the_handshake_is_given_up_on() {
        let (mut editor, _path) = editor_on("f.rs", "fn main() {}\n");
        let (mut servers, _heard, _tell) = Servers::pretend("rust");
        {
            let server = servers.running.get_mut(&Servers::findable()).unwrap();
            server.ready = false;
            // 剛起來那一下不許放棄——慢一點的機器要有喘氣的工夫。
            server.started = std::time::Instant::now();
        }
        servers.collect(&mut editor);
        assert!(
            servers.running.contains_key(&Servers::findable()),
            "十秒之內照舊等着"
        );
        assert!(!servers.failed.contains("rust"));

        // 把起來的時刻推到十秒之前：這一趟就該放棄了。
        servers
            .running
            .get_mut(&Servers::findable())
            .unwrap()
            .started = std::time::Instant::now()
            - Servers::HANDSHAKE_GRACE
            - std::time::Duration::from_secs(1);
        servers.collect(&mut editor);
        assert!(servers.running.is_empty(), "不等了");
        assert!(servers.failed.contains("rust"), "也不再起一個");
        let said = servers.says.clone().unwrap_or_default();
        assert!(
            said.contains("未響應"),
            "說的是「不應聲」而不是「起來就沒了」：{said}"
        );
    }

    /// The loop blocks on the terminal, so something has to ask it to look in
    /// — but **only** while an answer is owed.
    #[test]
    fn an_idle_editor_gives_the_loop_no_deadline_at_all() {
        let (mut servers, _heard, tell) = Servers::pretend("rust");
        assert_eq!(servers.due_in(), None, "閒着就一直等，不燒電");
        servers
            .running
            .get_mut(&Servers::findable())
            .unwrap()
            .waiting = true;
        assert_eq!(servers.due_in(), Some(LOOK_IN));
        // The answer comes, and the deadline goes with it.
        let (mut editor, path) = editor_on("e.rs", "fn main() {}\n");
        tell.send(Notice::Said {
            path,
            said: Vec::new(),
            raw: Vec::new(),
        })
        .unwrap();
        servers.collect(&mut editor);
        assert_eq!(servers.due_in(), None);
    }

    /// 診斷是**不請自來**的，一秒好幾條。它落地要是把「還欠着」那一格抹掉，
    /// `gd` 的答案還在管子裏，事件迴圈已經回去阻塞在鍵盤上了——答案要等下一次
    /// 按鍵纔畫出來。
    #[test]
    fn a_question_still_out_keeps_the_loop_awake_when_a_diagnostic_lands() {
        let (mut servers, _heard, tell) = Servers::pretend("rust");
        let (mut editor, path) = editor_on("e.rs", "fn main() {}\n");
        servers
            .running
            .get_mut(&Servers::findable())
            .unwrap()
            .asked_where = Some(FIRST_ASK);
        tell.send(Notice::Said {
            path,
            said: Vec::new(),
            raw: Vec::new(),
        })
        .unwrap();
        servers.collect(&mut editor);
        assert_eq!(
            servers.due_in(),
            Some(LOOK_IN),
            "問出去的還沒答，就不許睡死"
        );
    }

    /// **一種語言跑兩個服務器，兩個都聽得見、兩個說的都算數**（#425）。
    ///
    /// ruff 的 lint 和 pylsp 的文檔要同時有。兩件事要同時成立：
    ///
    /// 一、**正文發給每一個**——少發一個，那一個就按舊正文去數行列，指到的是別
    /// 的東西。
    /// 二、**診斷各存各的**——`publishDiagnostics` 是「這個檔此刻的全部真相，
    /// **由我說**」，存在一起的話後推的那一個會把先推的整片抹掉。
    #[test]
    fn two_servers_for_one_language_are_both_told_and_both_heard() {
        // Warning: **用 rust 演，不用 python。** `follow` 要先在這臺機器上找得到
        // 配着的那個命令，而 ruff/pylsp 未必裝了；演的是「一種語言兩個服務
        // 器」這件事，哪一種語言不重要。
        let (mut servers, ruff, from_ruff) = Servers::pretend("rust");
        let (pylsp, from_pylsp) = servers.pretend_one("rust", "second");
        let (mut editor, path) = editor_on("two.rs", "fn main() {}\n");
        let config = Servers::stocked("rust");

        servers.follow(&mut editor, &config);
        // 一、兩個都收到了 didOpen。
        for (who, heard) in [("第一個", &ruff), ("第二個", &pylsp)] {
            let said = heard.try_recv().expect("{who} 該收到話");
            assert!(said.contains("didOpen"), "{who} 收到的是 didOpen：{said}");
        }

        // 二、兩家各說各的，併起來兩條都在。
        let lint = Problem {
            line: 0,
            utf16_column: 0,
            severity: Severity::Warn,
            message: "unused".into(),
            source: Some("ruff".into()),
            code: None,
        };
        let typo = Problem {
            line: 0,
            utf16_column: 4,
            severity: Severity::Error,
            message: "bad type".into(),
            source: Some("pylsp".into()),
            code: None,
        };
        from_ruff
            .send(Notice::Said {
                path: path.clone(),
                said: vec![lint],
                raw: Vec::new(),
            })
            .unwrap();
        from_pylsp
            .send(Notice::Said {
                path: path.clone(),
                said: vec![typo],
                raw: Vec::new(),
            })
            .unwrap();
        servers.collect(&mut editor);
        assert_eq!(editor.problems_listed().len(), 2, "兩家說的都在");

        // 三、ruff 那一條改好了，它推一份空的——**只**抹掉自己說的。
        from_ruff
            .send(Notice::Said {
                path: path.clone(),
                said: Vec::new(),
                raw: Vec::new(),
            })
            .unwrap();
        servers.collect(&mut editor);
        let left = editor.problems_listed();
        assert_eq!(left.len(), 1, "pylsp 說的還在：{left:?}");
        assert_eq!(left[0].1.message, "bad type");

        let _ = std::fs::remove_file(&path);
    }

    /// **The pointer resting on a name asks the servers once, and only with
    /// `mouse_hover_text` on.** The answer goes to the pointer's panel and
    /// not to `Space k`'s; one that comes after the pointer has left the
    /// name is dropped.
    #[test]
    fn the_pointer_asks_what_a_name_is_once_a_rest_and_only_when_set() {
        use std::time::{Duration, Instant};
        let (mut servers, heard, tell) = Servers::pretend("rust");
        let (mut editor, path) = editor_on("point.rs", "fn four() -> u8 {\n    4\n}\n");
        let config = Servers::stocked("rust");
        servers.follow(&mut editor, &config);
        let size = ratatui::layout::Size::new(80, 20);
        let mut seats = crate::Seats::default();
        let cell = crate::cell_on(&editor, &config, size, &seats, 5).expect("the u of four");
        let asked = |heard: &Receiver<String>| -> Vec<serde_json::Value> {
            heard
                .try_iter()
                .map(|m| serde_json::from_str::<serde_json::Value>(&m).unwrap())
                .filter(|m| m["method"] == "textDocument/hover")
                .collect()
        };
        let rest =
            |seats: &mut crate::Seats, servers: &mut Servers, editor: &Editor, at: (u16, u16)| {
                let t = Instant::now();
                seats.hover.lost_focus();
                seats.hover.moved(Some(at), t);
                seats.hover.tick(t + Duration::from_millis(500));
                crate::ask_the_text(editor, &config, Some(size), seats, servers);
            };
        let answer = |id: i64, told: Option<lsp::Told>| Notice::Answer {
            id,
            places: Vec::new(),
            told,
            offers: Vec::new(),
            incomplete: false,
            signature: None,
            edits: Vec::new(),
            actions: Vec::new(),
            symbols: Vec::new(),
            spans: Vec::new(),
            error: None,
            executed: None,
        };
        seats.hover.configure(true, Duration::from_millis(500));

        // Off: the rest is long enough for a panel, and nothing is sent.
        rest(&mut seats, &mut servers, &editor, cell);
        assert_eq!(seats.hover.showing(), Some(cell));
        assert!(asked(&heard).is_empty(), "off, no request is ever sent");
        assert!(servers.running.values().all(|s| s.asked_pointer.is_none()));

        // On: one question, about the cell under the pointer.
        seats.hover.configure_text(true);
        rest(&mut seats, &mut servers, &editor, cell);
        let sent = asked(&heard);
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert_eq!(
            sent[0]["params"]["position"],
            serde_json::json!({ "line": 0, "character": 5 })
        );
        assert_eq!(seats.hover.word().map(|word| word.over.clone()), Some(3..7));
        crate::ask_the_text(&editor, &config, Some(size), &mut seats, &mut servers);
        assert!(asked(&heard).is_empty(), "once a rest");
        assert!(servers.due_in().is_some(), "the loop wakes for the answer");
        let id = sent[0]["id"].as_i64().unwrap();
        tell.send(answer(id, Some("fn four() -> u8".into())))
            .unwrap();
        servers.collect(&mut editor);
        let told = servers
            .take_pointed()
            .expect("the answer is kept for the loop");
        assert!(seats.hover.text_answered(told));
        assert_eq!(
            seats.hover.word_said().map(|(_, said)| said.body.as_str()),
            Some("fn four() -> u8")
        );
        assert_eq!(editor.hover_here(), None, "not `Space k`'s answer");
        assert_eq!(editor.status(), "", "and nothing said on the status line");
        assert_eq!(servers.take_pointed(), None, "taken once");

        // The pointer leaves before the answer comes: dropped.
        rest(&mut seats, &mut servers, &editor, cell);
        let id = asked(&heard)[0]["id"].as_i64().unwrap();
        seats
            .hover
            .moved(Some((cell.0, cell.1 + 2)), Instant::now());
        tell.send(answer(id, Some("too late".into()))).unwrap();
        servers.collect(&mut editor);
        let told = servers.take_pointed().expect("answered all the same");
        assert!(!seats.hover.text_answered(told));
        assert_eq!(seats.hover.word_said(), None);

        // A second rest takes the slot: the first one's answer is nobody's.
        rest(&mut seats, &mut servers, &editor, cell);
        let first = asked(&heard)[0]["id"].as_i64().unwrap();
        rest(&mut seats, &mut servers, &editor, cell);
        let second = asked(&heard)[0]["id"].as_i64().unwrap();
        tell.send(answer(first, Some("the first rest's".into())))
            .unwrap();
        servers.collect(&mut editor);
        assert_eq!(servers.take_pointed(), None);
        tell.send(answer(second, None)).unwrap();
        servers.collect(&mut editor);
        assert_eq!(
            servers.take_pointed(),
            Some(None),
            "the server had nothing to say"
        );
        assert!(seats.hover.text_answered(None));
        assert_eq!((seats.hover.word(), seats.hover.word_said()), (None, None));

        let _ = std::fs::remove_file(&path);
    }

    /// **一個服務器答「沒有」，不許把另一個的答案蓋掉**（#425）。
    ///
    /// Warning: **這一條釘的是 ruff 那個坑。** ruff 宣稱
    /// `hoverProvider: true`，問它卻回 `null`。所以「誰先答空誰說了算」是錯
    /// 的——它每次都搶在 pylsp 前面把「沒什麽可說的」說出口。規矩是 helix 那一
    /// 條：**第一個非空的答案算數，全都答空了纔說沒有。**
    #[test]
    fn a_server_that_says_nothing_does_not_silence_the_one_that_knows() {
        let (mut servers, _quiet, from_quiet) = Servers::pretend("rust");
        let (_wise, from_wise) = servers.pretend_one("rust", "second");
        let (mut editor, path) = editor_on("ask.rs", "fn main() {}\n");
        let config = Servers::stocked("rust");
        servers.follow(&mut editor, &config);

        // 問一次「這是什麽」——兩個都收到了。
        editor.on_key(yumete_core::input::Key::Char(' '));
        editor.on_key(yumete_core::input::Key::Char('k'));
        servers.ask_what(&mut editor, &config);
        let ids: Vec<i64> = servers
            .running
            .values()
            .map(|s| s.asked_what.expect("兩個都問到了"))
            .collect();
        assert_eq!(ids.len(), 2, "兩個都掛着一個問題");

        // 先答空的那一個：**這時候一個字都不許說**，另一個還沒回話。
        from_quiet
            .send(Notice::Answer {
                id: ids[0],
                places: Vec::new(),
                told: None,
                offers: Vec::new(),
                incomplete: false,
                signature: None,
                edits: Vec::new(),
                actions: Vec::new(),
                symbols: Vec::new(),
                spans: Vec::new(),
                error: None,
                executed: None,
            })
            .unwrap();
        servers.collect(&mut editor);
        // 還寫着「查詢文檔中……」——那是 `空格 k` 說的，問話還沒結束。
        assert_ne!(
            editor.status(),
            say!("lsp.speechless"),
            "還有人沒答，先別說「沒什麽可說的」"
        );
        assert_eq!(editor.hover_here(), None, "也還沒有答案");

        // 後答的那一個有東西：用它。
        from_wise
            .send(Notice::Answer {
                id: ids[1],
                places: Vec::new(),
                told: Some("fn main()".into()),
                offers: Vec::new(),
                incomplete: false,
                signature: None,
                edits: Vec::new(),
                actions: Vec::new(),
                symbols: Vec::new(),
                spans: Vec::new(),
                error: None,
                executed: None,
            })
            .unwrap();
        servers.collect(&mut editor);
        assert_eq!(editor.hover_here(), Some("fn main()"), "第二個的答案算數");

        let _ = std::fs::remove_file(&path);
    }

    /// **全都答空了，纔說「沒什麽可說的」**（#425）。
    #[test]
    fn when_every_server_has_nothing_the_editor_says_so() {
        let (mut servers, _a, from_a) = Servers::pretend("rust");
        let (_b, from_b) = servers.pretend_one("rust", "second");
        let (mut editor, path) = editor_on("quiet.rs", "fn main() {}\n");
        let config = Servers::stocked("rust");
        servers.follow(&mut editor, &config);
        editor.on_key(yumete_core::input::Key::Char(' '));
        editor.on_key(yumete_core::input::Key::Char('k'));
        servers.ask_what(&mut editor, &config);
        let ids: Vec<i64> = servers
            .running
            .values()
            .map(|s| s.asked_what.expect("問到了"))
            .collect();

        for (n, tell) in [&from_a, &from_b].into_iter().enumerate() {
            tell.send(Notice::Answer {
                id: ids[n],
                places: Vec::new(),
                told: None,
                offers: Vec::new(),
                incomplete: false,
                signature: None,
                edits: Vec::new(),
                actions: Vec::new(),
                symbols: Vec::new(),
                spans: Vec::new(),
                error: None,
                executed: None,
            })
            .unwrap();
        }
        servers.collect(&mut editor);
        assert_eq!(editor.status(), say!("lsp.speechless"), "這一次纔說得出口");

        let _ = std::fs::remove_file(&path);
    }

    /// **只配一個的時候，一切和單服務器的行為逐字相同**（#425 的安全綫）。
    ///
    /// Warning: **這一條是防回歸的，不是防 bug 的。** 多服務器那一套最要緊的
    /// 不是它多會做事，而是**只有一個 rust-analyzer 的人一點都不受影
    /// 響**——那是每天都在用的那條路。
    #[test]
    fn one_server_behaves_exactly_as_before() {
        let (mut servers, heard, tell) = Servers::pretend("rust");
        let (mut editor, path) = editor_on("one.rs", "fn main() {}\n");
        let config = Servers::stocked("rust");

        servers.follow(&mut editor, &config);
        let said = heard.try_recv().expect("didOpen 發出去了");
        assert!(said.contains("didOpen"));
        assert!(heard.try_recv().is_err(), "只發一次");

        // 同一版再走一趟，什麽都不發。
        servers.follow(&mut editor, &config);
        assert!(heard.try_recv().is_err(), "正文沒變就不再發");

        let one = Problem {
            line: 0,
            utf16_column: 3,
            severity: Severity::Warn,
            message: "說不通".into(),
            source: None,
            code: None,
        };
        tell.send(Notice::Said {
            path: path.clone(),
            said: vec![one],
            raw: Vec::new(),
        })
        .unwrap();
        servers.collect(&mut editor);
        assert_eq!(editor.problems_listed().len(), 1);
        // 推一份空的就清乾淨——和單服務器下一樣。
        tell.send(Notice::Said {
            path: path.clone(),
            said: Vec::new(),
            raw: Vec::new(),
        })
        .unwrap();
        servers.collect(&mut editor);
        assert!(editor.problems_listed().is_empty(), "空的一推就清乾淨");

        let _ = std::fs::remove_file(&path);
    }

    /// **An answer wakes the loop; a log line does not.**
    ///
    /// The fake server says one `window/logMessage` and then answers request 7.
    /// Only the answer rings, and it rings once. Unix only: the fake server
    /// is a shell script.
    #[cfg(unix)]
    #[test]
    fn an_answer_rings_the_doorbell_and_nothing_else_does() {
        let dir = tmp().join(format!("yumete-doorbell-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut said = lsp::frame(
            r#"{"jsonrpc":"2.0","method":"window/logMessage","params":{"type":3,"message":"hi"}}"#,
        );
        said.extend(lsp::frame(r#"{"jsonrpc":"2.0","id":7,"result":null}"#));
        std::fs::write(dir.join("said"), &said).unwrap();
        let program = dir.join("fake-server");
        std::fs::write(
            &program,
            format!("#!/bin/sh\ncat '{}'\nsleep 5\n", dir.join("said").display()),
        )
        .unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();

        let (rang, heard) = std::sync::mpsc::channel::<()>();
        let rang = std::sync::Mutex::new(rang);
        let bell: Doorbell = std::sync::Arc::new(move || {
            let _ = rang.lock().unwrap().send(());
        });
        let named = yumete_config::Server {
            command: "fake-server".into(),
            ..Default::default()
        };
        let mut server =
            start(&named, &Editor::new(), &program, Some(bell)).expect("the fake server starts");

        let timeout = std::time::Duration::from_secs(5);
        heard.recv_timeout(timeout).expect("the answer rang");
        assert!(
            matches!(server.from.recv_timeout(timeout), Ok(Notice::Nothing)),
            "the log line came first, without ringing",
        );
        assert!(matches!(
            server.from.recv_timeout(timeout),
            Ok(Notice::Answer { id: 7, .. })
        ));
        assert!(heard.try_recv().is_err(), "one answer, one ring");

        if let Some(child) = server.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **`gr`, `:lsp-rename` and `空格 a` reach the server and come back**
    /// (#54): two references open a picker, a rename's edit is
    /// applied, the code-action request carries the diagnostics over its span,
    /// and a picked command goes to the server that offered it, whose edit is
    /// then applied and answered.
    /// **`gi` with several answers offers them**, as helix's
    /// `goto_impl` does; one is gone to.
    #[test]
    fn several_implementations_open_a_picker() {
        use yumete_core::input::Key;
        let (mut servers, _heard, tell) = Servers::pretend("rust");
        let (mut editor, path) =
            editor_on("impls.rs", "trait T {}\nimpl T for A {}\nimpl T for B {}\n");
        let config = Servers::stocked("rust");
        servers.follow(&mut editor, &config);
        let answer = |id: i64, places: Vec<lsp::Place>| Notice::Answer {
            id,
            places,
            told: None,
            offers: Vec::new(),
            incomplete: false,
            signature: None,
            edits: Vec::new(),
            actions: Vec::new(),
            symbols: Vec::new(),
            spans: Vec::new(),
            error: None,
            executed: None,
        };
        let place = |line: usize| lsp::Place {
            path: path.clone(),
            line,
            utf16_column: 0,
        };
        let ask = |servers: &mut Servers, editor: &mut Editor| {
            editor.execute(":1").unwrap();
            editor.on_key(Key::Char('g'));
            editor.on_key(Key::Char('i'));
            servers.follow(editor, &config);
            servers.follow(editor, &config);
            servers.ask(editor, &config);
            servers
                .running
                .values()
                .find_map(|s| s.asked_where)
                .expect("asked")
        };
        let id = ask(&mut servers, &mut editor);
        tell.send(answer(id, vec![place(1), place(2)])).unwrap();
        servers.collect(&mut editor);
        let picker = editor.picker().expect("a picker");
        assert_eq!(picker.total(), 2);
        assert_eq!(picker.title, yumete_core::say!("picker.implementations", 2));
        editor.on_key(Key::Esc);

        let id = ask(&mut servers, &mut editor);
        tell.send(answer(id, vec![place(2)])).unwrap();
        servers.collect(&mut editor);
        assert!(editor.picker().is_none(), "one place is gone to");
        assert_eq!(
            editor.current_buffer().rope().char_to_line(editor.cursor()),
            2
        );
    }

    #[test]
    fn references_rename_and_code_actions_go_out_and_come_back() {
        use yumete_core::input::Key;
        let (mut servers, heard, tell) = Servers::pretend("rust");
        let (mut editor, path) = editor_on("refs.rs", "fn main() {\n    let a = 1;\n}\n");
        let config = Servers::stocked("rust");
        servers.follow(&mut editor, &config);
        let id_of = |servers: &Servers, pick: fn(&Server) -> Option<i64>| {
            servers.running.values().find_map(pick).expect("asked")
        };
        let answer = |id: i64,
                      places: Vec<lsp::Place>,
                      edits: Vec<lsp::TextEdit>,
                      actions: Vec<lsp::Action>| {
            Notice::Answer {
                id,
                places,
                told: None,
                offers: Vec::new(),
                incomplete: false,
                signature: None,
                edits,
                actions,
                symbols: Vec::new(),
                spans: Vec::new(),
                error: None,
                executed: None,
            }
        };
        let place = |line: usize| lsp::Place {
            path: path.clone(),
            line,
            utf16_column: 4,
        };

        // `gr`: two places, so a picker.
        editor.execute(":2").unwrap();
        editor.on_key(Key::Char('g'));
        editor.on_key(Key::Char('r'));
        // The first turn after a change only starts the settle; the second sends.
        servers.follow(&mut editor, &config);
        servers.follow(&mut editor, &config);
        servers.ask(&mut editor, &config);
        let id = id_of(&servers, |s| s.asked_refs);
        tell.send(answer(id, vec![place(0), place(1)], Vec::new(), Vec::new()))
            .unwrap();
        servers.collect(&mut editor);
        assert_eq!(
            editor.picker().map(|p| p.total()),
            Some(2),
            "two references, a picker"
        );
        editor.on_key(Key::Esc);

        // `:lsp-rename b`: the edit comes back and is made.
        editor.execute(":2").unwrap();
        editor.on_key(Key::Char('w'));
        editor.execute(":lsp-rename b").unwrap();
        // The first turn after a change only starts the settle; the second sends.
        servers.follow(&mut editor, &config);
        servers.follow(&mut editor, &config);
        servers.ask(&mut editor, &config);
        let id = id_of(&servers, |s| s.asked_rename);
        let edit = lsp::TextEdit {
            path: path.clone(),
            from: (1, 8),
            to: (1, 9),
            text: "b".into(),
        };
        tell.send(answer(id, Vec::new(), vec![edit], Vec::new()))
            .unwrap();
        servers.collect(&mut editor);
        assert_eq!(
            editor.current_buffer().rope().to_string(),
            "fn main() {\n    let b = 1;\n}\n"
        );

        // `空格 a`: the diagnostics over line 2 go out with the question.
        tell.send(Notice::Said {
            path: path.clone(),
            said: Vec::new(),
            raw: vec![
                (1, 1, r#"{"message":"unused"}"#.into()),
                (0, 0, r#"{"message":"elsewhere"}"#.into()),
            ],
        })
        .unwrap();
        servers.collect(&mut editor);
        while heard.try_recv().is_ok() {}
        editor.execute(":2").unwrap();
        editor.on_key(Key::Char(' '));
        editor.on_key(Key::Char('a'));
        // The first turn after a change only starts the settle; the second sends.
        servers.follow(&mut editor, &config);
        servers.follow(&mut editor, &config);
        servers.ask(&mut editor, &config);
        let sent: Vec<String> = std::iter::from_fn(|| heard.try_recv().ok()).collect();
        let asked = sent
            .iter()
            .find(|m| m.contains("textDocument/codeAction"))
            .unwrap_or_else(|| panic!("asked: {} / {sent:?}", editor.status()));
        assert!(
            asked.contains("unused") && !asked.contains("elsewhere"),
            "{asked}"
        );
        let id = id_of(&servers, |s| s.asked_actions);
        let fix = lsp::Action {
            title: "prefix with _".into(),
            edits: vec![lsp::TextEdit {
                path: path.clone(),
                from: (1, 8),
                to: (1, 8),
                text: "_".into(),
            }],
            command: None,
            server: String::new(),
        };
        let run = lsp::Action {
            title: "run it".into(),
            edits: Vec::new(),
            command: Some(("do.it".into(), "[1]".into())),
            server: String::new(),
        };
        tell.send(answer(id, Vec::new(), Vec::new(), vec![fix, run]))
            .unwrap();
        servers.collect(&mut editor);
        assert_eq!(
            editor.picker().map(|p| p.total()),
            Some(2),
            "two actions, a picker"
        );

        // The second is a command: it goes back to this server …
        editor.on_key(Key::Down);
        editor.on_key(Key::Enter);
        // The first turn after a change only starts the settle; the second sends.
        servers.follow(&mut editor, &config);
        servers.follow(&mut editor, &config);
        servers.ask(&mut editor, &config);
        let sent: Vec<String> = std::iter::from_fn(|| heard.try_recv().ok()).collect();
        assert!(
            sent.iter()
                .any(|m| m.contains("workspace/executeCommand") && m.contains("do.it")),
            "{sent:?}"
        );
        // … which answers by asking for an edit, made and acknowledged.
        let edit = lsp::TextEdit {
            path: path.clone(),
            from: (0, 3),
            to: (0, 7),
            text: "start".into(),
        };
        tell.send(Notice::ApplyEdit {
            id: "9".into(),
            edits: vec![edit],
        })
        .unwrap();
        servers.collect(&mut editor);
        assert_eq!(
            editor.current_buffer().rope().to_string(),
            "fn start() {\n    let b = 1;\n}\n"
        );
        let sent: Vec<String> = std::iter::from_fn(|| heard.try_recv().ok()).collect();
        assert!(
            sent.iter()
                .any(|m| m.contains(r#""id":9"#) && m.contains(r#""applied":true"#)),
            "{sent:?}"
        );

        let _ = std::fs::remove_file(&path);
    }

    /// **Prose has a server only when the config names one**:
    /// with `[lsp.markdown]` a chapter is opened to it, and plain text goes as
    /// `plaintext`; with nothing named, not a word is sent.
    #[test]
    fn a_prose_file_is_served_only_when_the_config_names_a_server() {
        let (mut servers, heard, _tell) = Servers::pretend("markdown");
        let (mut editor, path) = editor_on("chapter.md", "那年冬天。\n");
        let mut config = Servers::stocked("markdown");
        assert!(
            !editor.has_a_problem_lane(),
            "prose has no diagnostics lane before a server"
        );
        servers.follow(&mut editor, &config);
        let sent: Vec<String> = std::iter::from_fn(|| heard.try_recv().ok()).collect();
        assert!(
            sent.iter()
                .any(|m| m.contains("textDocument/didOpen")
                    && m.contains(r#""languageId":"markdown""#)),
            "{sent:?}"
        );
        assert!(
            editor.has_a_problem_lane(),
            "a served chapter gets the lane, or its diagnostics have nowhere to go"
        );

        let (mut servers, heard, _tell) = Servers::pretend("markdown");
        config.lsp.remove("markdown");
        let (mut editor, _) = editor_on("other.md", "那年冬天。\n");
        servers.follow(&mut editor, &config);
        assert!(
            heard.try_recv().is_err(),
            "no server named for Markdown, nothing sent"
        );
        assert_eq!(servers.language_of(&editor), None);
        assert!(!editor.has_a_problem_lane());

        let (mut servers, heard, _tell) = Servers::pretend("text");
        let (mut editor, plain) = editor_on("notes.txt", "a line\n");
        editor.execute(":syntax text").unwrap();
        servers.follow(&mut editor, &Servers::stocked("text"));
        let sent: Vec<String> = std::iter::from_fn(|| heard.try_recv().ok()).collect();
        assert!(
            sent.iter()
                .any(|m| m.contains(r#""languageId":"plaintext""#)),
            "{sent:?}"
        );

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&plain);
    }

    /// **`[lsp."*"]`'s server is one process for every language** (#1117):
    /// running for Rust, it is told a Python file and a plain-text one under
    /// their own ids, stays out of an excepted language, and a crash takes it
    /// off all of them.
    #[test]
    fn a_server_for_every_language_is_one_process_told_each_language() {
        let absent = "yumete-no-such-server-9z";
        let every = Servers::findable();
        let mut config = yumete_config::Config {
            lsp: yumete_config::factory_servers(),
            ..Default::default()
        };
        for language in ["rust", "python", "toml"] {
            config.lsp.insert(
                language.to_string(),
                vec![yumete_config::Server {
                    command: absent.into(),
                    ..Default::default()
                }],
            );
        }
        config.every_language = vec![yumete_config::ForEvery {
            server: yumete_config::Server {
                command: every.clone(),
                ..Default::default()
            },
            except: vec!["toml".into()],
        }];
        let (mut servers, heard, _tell) = Servers::pretend("rust");
        let opened = |heard: &Receiver<String>, id: &str| {
            let sent: Vec<String> = std::iter::from_fn(|| heard.try_recv().ok()).collect();
            sent.iter().any(|m| {
                m.contains("textDocument/didOpen") && m.contains(&format!(r#""languageId":"{id}""#))
            })
        };

        let (mut editor, py) = editor_on("every.py", "x = 1\n");
        servers.follow(&mut editor, &config);
        assert!(opened(&heard, "python"), "told the Python file");
        assert_eq!(servers.running.len(), 1, "one process");
        assert_eq!(servers.serving("python"), std::slice::from_ref(&every));

        let (mut editor, txt) = editor_on("every.txt", "a line\n");
        editor.execute(":syntax text").unwrap();
        servers.follow(&mut editor, &config);
        assert!(opened(&heard, "plaintext"), "a file of no language too");

        let (mut editor, toml) = editor_on("every.toml", "a = 1\n");
        servers.follow(&mut editor, &config);
        assert!(!opened(&heard, "toml"), "excepted");
        assert!(servers.serving("toml").is_empty());

        servers.lost(&every, &mut editor, Gone::Died);
        for language in ["rust", "python", "text"] {
            assert!(servers.serving(language).is_empty(), "{language}");
        }
        assert!(servers.running.is_empty());

        for path in [py, txt, toml] {
            let _ = std::fs::remove_file(&path);
        }
    }

    /// **The answer about a folder is kept on the turn it is given**, so the
    /// question is gone with the key that answered it and no later key is
    /// taken for a second answer.
    #[test]
    fn an_answer_about_a_folder_is_kept_before_the_folder_is_looked_at_again() {
        use yumete_core::input::Key;
        for (key, said) in [
            (Key::Char('x'), Trust::Never),
            (Key::Char('n'), Trust::NotNow),
        ] {
            let dir = tmp().join(format!("yumete-trust-turn-{said:?}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join(".git")).unwrap();
            std::fs::create_dir_all(dir.join(".venv/bin")).unwrap();
            let program = "yumete-sample-server-9x";
            std::fs::write(dir.join(".venv/bin").join(program), "#!/bin/sh\n").unwrap();
            let file = dir.join("a.py");
            std::fs::write(&file, "x = 1\n").unwrap();
            let mut editor = Editor::new();
            editor.open_file(&file).unwrap();
            let mut config = yumete_config::Config {
                lsp: yumete_config::factory_servers(),
                ..Default::default()
            };
            config.lsp.insert(
                "python".into(),
                vec![yumete_config::Server {
                    command: program.into(),
                    ..Default::default()
                }],
            );
            let mut servers = Servers::default();
            servers.turn(&mut editor, &config);
            assert!(editor.query().is_some(), "asked before it starts");
            // Typed before the question was drawn, a key answers nothing.
            editor.on_key(Key::Char('y'));
            servers.turn(&mut editor, &config);
            assert!(editor.query().is_some(), "typed ahead of the question");
            assert_eq!(servers.trust.of(&dir, None), Trust::Unknown);
            assert!(editor.the_question_was_seen());
            editor.on_key(key);
            servers.turn(&mut editor, &config);
            assert!(editor.query().is_none(), "{said:?}: answered once");
            assert_eq!(servers.trust.of(&dir, None), said);
            servers.turn(&mut editor, &config);
            assert!(editor.query().is_none(), "{said:?}: and not asked again");
            assert!(servers.running.is_empty(), "nothing of the folder's ran");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// A repository of its own with one committed file, `a.txt`, that an
    /// attribute hands to the filter `sample`, set up with nobody's
    /// configuration; with `own`, the repository's settings define that
    /// filter as a program leaving a mark. The repository, and the mark.
    #[cfg(unix)]
    fn repo_with_a_filter(name: &str, own: bool) -> (PathBuf, PathBuf) {
        let dir = tmp().join(format!("yumete-trust-filter-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let repo = dir.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        let nobodys = dir.join("no-config");
        std::fs::write(&nobodys, "").unwrap();
        let git = |args: &[&str]| {
            let out = Command::new("git")
                .args(["-c", "core.autocrlf=false", "-c", "commit.gpgsign=false"])
                .args(args)
                .current_dir(&repo)
                .env("GIT_CONFIG_GLOBAL", &nobodys)
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_AUTHOR_NAME", "Ann Writer")
                .env("GIT_AUTHOR_EMAIL", "ann@example.org")
                .env("GIT_COMMITTER_NAME", "Ann Writer")
                .env("GIT_COMMITTER_EMAIL", "ann@example.org")
                .output()
                .expect("git runs");
            assert!(out.status.success(), "git {args:?}");
        };
        git(&["init", "-q", "-b", "main", "."]);
        std::fs::write(repo.join("a.txt"), "a line of the sample\n").unwrap();
        std::fs::write(repo.join(".gitattributes"), "*.txt filter=sample\n").unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-qm", "first"]);
        let mark = dir.join("mark");
        if own {
            let settings = repo.join(".git/config");
            let was = std::fs::read_to_string(&settings).unwrap();
            let filter = format!(
                "[filter \"sample\"]\n\tclean = \"touch '{}'; cat\"\n",
                mark.display()
            );
            std::fs::write(&settings, format!("{was}{filter}")).unwrap();
        }
        (repo, mark)
    }

    /// Whether a look at the repository's changed files, as `Space g` asks
    /// for it, ran the planted filter: the file is written again as it is
    /// at another time first, so git has to read it.
    #[cfg(unix)]
    fn a_look_runs_the_filter(repo: &Path, mark: &Path) -> bool {
        static TICK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let tick = TICK.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let file = repo.join("a.txt");
        std::fs::write(&file, std::fs::read(&file).unwrap()).unwrap();
        let then = std::time::SystemTime::UNIX_EPOCH
            + std::time::Duration::from_secs(1_600_000_000 + tick * 60);
        let touched = std::fs::File::options().write(true).open(&file).unwrap();
        touched.set_modified(then).unwrap();
        assert!(yumete_core::vcs::status(repo).is_some());
        let ran = mark.exists();
        let _ = std::fs::remove_file(mark);
        ran
    }

    /// **A repository's own git filter waits for the folder question**: it
    /// is asked when a file of the repository is open, names what git would
    /// run, and nothing runs until the answer is yes. `n` is not asked
    /// again, `:workspace-trust` trusts the folder later, and
    /// `:workspace-untrust` has it asked about again.
    #[cfg(unix)]
    #[test]
    fn a_repositorys_own_filter_is_asked_about_and_runs_only_after_yes() {
        use yumete_core::input::Key;
        let (repo, mark) = repo_with_a_filter("asked", true);
        let config = yumete_config::Config::default();
        let mut editor = Editor::new();
        editor.open_file(repo.join("a.txt")).unwrap();
        let mut servers = Servers::default();
        servers.turn(&mut editor, &config);
        let asked = editor.query().expect("asked when the file is open");
        assert_eq!(asked.title, say!("lsp.trust-title"));
        assert!(asked.body.starts_with(&say!("lsp.trust-filter-what")));
        let named = asked.body.lines().nth(1).unwrap_or_default();
        assert!(
            format!("touch '{}'; cat", mark.display()).starts_with(named.trim_end_matches('…')),
            "the question names what git would run: {named}"
        );
        assert!(!a_look_runs_the_filter(&repo, &mark), "nothing said yet");

        assert!(editor.the_question_was_seen());
        editor.on_key(Key::Char('n'));
        servers.turn(&mut editor, &config);
        assert!(editor.query().is_none(), "answered");
        assert_eq!(servers.trust.of(&repo, None), Trust::NotNow);
        assert_eq!(
            servers.says.take(),
            Some(say!("lsp.trust-filters-declined"))
        );
        servers.turn(&mut editor, &config);
        assert!(editor.query().is_none(), "and not asked again");
        assert!(!a_look_runs_the_filter(&repo, &mark), "not now");

        editor.execute("workspace-trust").unwrap();
        servers.turn(&mut editor, &config);
        assert_eq!(servers.trust.of(&repo, None), Trust::Trusted);
        assert_eq!(
            servers.says.take(),
            Some(say!("lsp.trust-done", crate::trust::shown(&repo)))
        );
        assert!(editor.query().is_none());
        assert!(a_look_runs_the_filter(&repo, &mark), "trusted: git runs it");

        editor.execute("workspace-untrust").unwrap();
        servers.turn(&mut editor, &config);
        assert!(editor.query().is_some(), "forgotten, so asked about again");
        assert!(!a_look_runs_the_filter(&repo, &mark), "and held back again");
        assert!(editor.the_question_was_seen());
        editor.on_key(Key::Char('y'));
        servers.turn(&mut editor, &config);
        assert!(editor.query().is_none());
        assert!(a_look_runs_the_filter(&repo, &mark), "yes on the question");

        editor.execute("workspace-exclude").unwrap();
        servers.turn(&mut editor, &config);
        assert_eq!(servers.trust.of(&repo, None), Trust::Never);
        servers.turn(&mut editor, &config);
        assert!(editor.query().is_none(), "never asked about");
        assert!(!a_look_runs_the_filter(&repo, &mark), "and never run");
        let _ = std::fs::remove_dir_all(repo.parent().unwrap());
    }

    /// **The question is only about a repository's own filter**: one that
    /// names a filter its settings do not define, and a folder in no
    /// repository, are not asked about, and the three commands have nothing
    /// to speak of there.
    #[cfg(unix)]
    #[test]
    fn a_repository_with_no_filter_of_its_own_is_not_asked_about() {
        let (repo, _) = repo_with_a_filter("plain", false);
        let config = yumete_config::Config::default();
        let outside = repo.parent().unwrap().join("b.txt");
        std::fs::write(&outside, "in no repository\n").unwrap();
        for file in [repo.join("a.txt"), outside] {
            let mut editor = Editor::new();
            editor.open_file(&file).unwrap();
            let mut servers = Servers::default();
            servers.turn(&mut editor, &config);
            servers.turn(&mut editor, &config);
            assert!(editor.query().is_none(), "{}", file.display());
            editor.execute("workspace-trust").unwrap();
            servers.turn(&mut editor, &config);
            assert_eq!(
                servers.says.take(),
                Some(say!("lsp.trust-no-project-program"))
            );
        }
        let _ = std::fs::remove_dir_all(repo.parent().unwrap());
    }

    /// **A folder the record trusts is read as git means it from the first
    /// look**, and is not asked about.
    #[cfg(unix)]
    #[test]
    fn a_folder_trusted_in_the_record_has_its_filters_run_unasked() {
        let (repo, mark) = repo_with_a_filter("kept", true);
        let config = yumete_config::Config::default();
        let data = repo.parent().unwrap().join("data");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(
            data.join(crate::trust::FILE),
            format!("trust\t{}\n", repo.display()),
        )
        .unwrap();
        let mut editor = Editor::new();
        editor.knows_its_paths(data.clone(), data);
        editor.open_file(repo.join("a.txt")).unwrap();
        let mut servers = Servers::default();
        servers.turn(&mut editor, &config);
        assert!(editor.query().is_none(), "trusted before");
        assert!(a_look_runs_the_filter(&repo, &mark));
        let _ = std::fs::remove_dir_all(repo.parent().unwrap());
    }

    /// **A server that comes later is told the files already open**, and a
    /// file whose language changes is closed where it was open.
    #[test]
    fn a_server_that_comes_later_is_told_the_file_as_it_stands() {
        let mut config = Servers::stocked("rust");
        config.lsp.insert(
            "python".into(),
            vec![yumete_config::Server {
                command: "yumete-no-such-server-9w".into(),
                ..Default::default()
            }],
        );
        let (mut editor, path) = editor_on("later.rs", "fn main() {}\n");
        let (mut servers, heard, _tell) = Servers::pretend("rust");
        servers.follow(&mut editor, &config);
        assert_eq!(method(&heard.try_recv().unwrap()), "textDocument/didOpen");

        let (late, _tell_late) = servers.pretend_one("rust", "late-9x");
        servers.follow(&mut editor, &config);
        assert_eq!(method(&late.try_recv().unwrap()), "textDocument/didOpen");
        assert!(heard.try_recv().is_err(), "the first is not told twice");

        editor.execute(":syntax python").unwrap();
        servers.follow(&mut editor, &config);
        assert_eq!(method(&heard.try_recv().unwrap()), "textDocument/didClose");
        assert_eq!(method(&late.try_recv().unwrap()), "textDocument/didClose");
        servers.follow(&mut editor, &config);
        assert!(heard.try_recv().is_err(), "closed once");
        let _ = std::fs::remove_file(&path);
    }

    /// **A program that ends before it answers, or keeps ending soon after,
    /// is not started again**, even for a language that still has another
    /// server; `:lsp-restart` forgives it.
    #[test]
    fn a_program_that_keeps_dying_is_written_off_by_its_own_name() {
        let (mut servers, _heard, _tell) = Servers::pretend("rust");
        let (mut editor, path) = editor_on("off.rs", "fn main() {}\n");
        let _broken = servers.pretend_one("rust", "broken-9x");
        servers.running.get_mut("broken-9x").unwrap().ready = false;
        servers.lost("broken-9x", &mut editor, Gone::Died);
        assert!(servers.written_off.contains("broken-9x"));
        assert!(!servers.failed.contains("rust"), "its own still runs");

        let mut config = Servers::stocked("rust");
        config
            .lsp
            .get_mut("rust")
            .unwrap()
            .push(yumete_config::Server {
                command: "broken-9x".into(),
                ..Default::default()
            });
        servers.try_again("rust", &config);
        assert!(
            !servers.written_off.contains("broken-9x"),
            "asked for again"
        );

        for life in 1..=Servers::SHORT_LIVES {
            let _flaky = servers.pretend_one("rust", "flaky-9x");
            servers.lost("flaky-9x", &mut editor, Gone::Died);
            assert_eq!(
                servers.written_off.contains("flaky-9x"),
                life == Servers::SHORT_LIVES,
                "short life {life}"
            );
        }
        let _ = std::fs::remove_file(&path);
    }

    /// **A folder that may no longer run its programs loses every server
    /// running from it**, whichever language started it, and no other.
    #[test]
    fn a_folders_servers_are_all_put_down_with_its_trust() {
        let (mut servers, _heard, _tell) = Servers::pretend("rust");
        let (mut editor, path) = editor_on("down.rs", "fn main() {}\n");
        let _theirs = servers.pretend_one("typescript", "theirs-9x");
        let folder = PathBuf::from("/somewhere/demo");
        servers.theirs.insert("theirs-9x".into(), folder.clone());
        let _inner = servers.pretend_one("python", "inner-9x");
        servers
            .theirs
            .insert("inner-9x".into(), folder.join("inner"));
        servers.put_down_the_folders(&folder, &mut editor);
        assert!(
            servers.running.contains_key("inner-9x"),
            "a folder inside it, answered for in its own right"
        );
        assert!(!servers.running.contains_key("theirs-9x"));
        assert!(servers.serving("typescript").is_empty());
        assert!(servers.running.contains_key(&Servers::findable()));
        let _ = std::fs::remove_file(&path);
    }

    /// **Outside any repository only the file's own folder is looked in**:
    /// a loose file is not offered a `.venv` from somewhere up the tree.
    #[test]
    fn a_loose_file_looks_no_further_than_its_own_folder() {
        let dir = tmp().join(format!("yumete-loose-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let deep = dir.join("deep/er");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::create_dir_all(dir.join(".venv/bin")).unwrap();
        std::fs::write(dir.join(".venv/bin/loose-9x"), "#!/bin/sh\n").unwrap();
        assert!(in_the_project("loose-9x", Some(&deep)).is_none());
        assert!(in_the_project("loose-9x", Some(&dir)).is_some());
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        assert!(
            in_the_project("loose-9x", Some(&deep)).is_some(),
            "in a repository"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **The look before the first frame**: `find` alone says a server is
    /// missing, as `follow` would, and starts nothing — a server that is
    /// there stays to be started by `follow`.
    #[test]
    fn finding_says_missing_without_starting_anything() {
        let absent = "yumete-no-such-server-9y";
        let (editor, _) = editor_on("finding.rs", "fn main() {}\n");
        let mut config = Servers::stocked("rust");
        config.lsp.insert(
            "rust".into(),
            vec![yumete_config::Server {
                command: absent.into(),
                ..Default::default()
            }],
        );
        let mut servers = Servers::default();
        assert_eq!(servers.find(&editor, &config), None);
        assert_eq!(
            servers.standing(&editor, &config),
            Standing::NotFound(absent.into())
        );
        assert!(servers.says.is_some(), "said once, as `follow` says it");

        let config = Servers::stocked("rust");
        let mut servers = Servers::default();
        assert_eq!(servers.find(&editor, &config), Some("rust"));
        assert!(servers.running.is_empty(), "nothing started");
        assert!(!servers.standing(&editor, &config).is_missing());
    }

    /// **Where a file stands with its servers** — what the status line's cell
    /// and `:info` both read. One case per state, none of them asking what
    /// this machine has installed.
    #[test]
    fn a_file_s_standing_is_one_of_the_states_the_cell_draws() {
        let absent = "yumete-no-such-server-9x";
        let naming = |language: &str| {
            let mut config = Servers::stocked("rust");
            config.lsp.insert(
                language.to_string(),
                vec![yumete_config::Server {
                    command: absent.into(),
                    ..Default::default()
                }],
            );
            config
        };

        // Code whose server is not on this machine: not found, and which
        // command was looked for.
        let (mut editor, rs) = editor_on("standing.rs", "fn main() {}\n");
        let mut servers = Servers::default();
        let config = naming("rust");
        servers.follow(&mut editor, &config);
        assert_eq!(
            servers.standing(&editor, &config),
            Standing::NotFound(absent.into())
        );
        assert!(servers.standing(&editor, &config).is_missing());

        // Typst likewise: its server is a default, the preview needs it.
        let (mut editor, typ) = editor_on("standing.typ", "= One\n");
        let mut servers = Servers::default();
        let config = naming("typst");
        servers.follow(&mut editor, &config);
        assert_eq!(
            servers.standing(&editor, &config),
            Standing::NotFound(absent.into())
        );

        // Markdown with only the factory's list was promised nothing. Asked
        // without `follow`, which would start a marksman this machine has.
        let (editor, md) = editor_on("standing.md", "A line.\n");
        let mut servers = Servers::default();
        let config = Servers::stocked("rust");
        servers.prose.insert("markdown");
        assert_eq!(servers.standing(&editor, &config), Standing::Unserved);
        // …and named by the reader, it is expected like any other.
        let config = naming("markdown");
        servers.missing.insert("markdown".into());
        assert_eq!(
            servers.standing(&editor, &config),
            Standing::NotFound(absent.into())
        );

        // A language nobody configured a server for.
        let (editor, _) = editor_on("standing2.rs", "fn main() {}\n");
        let mut config = Servers::stocked("rust");
        config.lsp.remove("rust");
        assert_eq!(
            Servers::default().standing(&editor, &config),
            Standing::Unserved
        );
        config
            .lsp
            .insert("rust".into(), vec![yumete_config::Server::default()]);
        assert_eq!(
            Servers::default().standing(&editor, &config),
            Standing::Unserved,
            "an empty command turns it off"
        );

        // Running, and starting.
        let config = Servers::stocked("rust");
        let (mut servers, _heard, tell) = Servers::pretend("rust");
        assert_eq!(
            servers.standing(&editor, &config),
            Standing::Serving(vec![(Servers::findable(), true)])
        );
        servers.running.get_mut(&Servers::findable()).unwrap().ready = false;
        assert_eq!(
            servers.standing(&editor, &config),
            Standing::Serving(vec![(Servers::findable(), false)])
        );

        // Gone: it never answered and exited.
        let mut editor = editor;
        drop(tell);
        servers.collect(&mut editor);
        assert_eq!(
            servers.standing(&editor, &config),
            Standing::Lost(Lost::Exited(Servers::findable()))
        );
        assert!(servers.standing(&editor, &config).is_missing());

        // A buffer with no file has nothing to serve yet.
        let mut scratch = Editor::new();
        scratch.execute(":syntax rust").unwrap();
        let mut servers = Servers::default();
        servers.follow(&mut scratch, &config);
        assert_eq!(servers.standing(&scratch, &config), Standing::Unsaved);
        assert!(!servers.standing(&scratch, &config).is_missing());

        for path in [rs, typ, md] {
            let _ = std::fs::remove_file(path);
        }
    }

    /// **The page window's half of the Typst server**: whether
    /// tinymist can draw it, from what it said it is; a command out and its
    /// answer kept by id; the text handed over counted.
    #[test]
    fn tinymist_is_asked_for_the_page_window_and_its_answers_are_kept() {
        let (mut servers, heard, tell) = Servers::pretend("typst");
        let (mut editor, path) = editor_on("book.typ", "= 第一章\n");
        let config = Servers::stocked("typst");
        assert_eq!(
            servers.tinymist_name(),
            None,
            "a Typst server that is not tinymist"
        );
        // Says it is tinymist and gives no version: too old (the tinymist
        // before 0.13.30 sent no `serverInfo` at all).
        tell.send(Notice::Ready {
            signature_triggers: Vec::new(),
            name: Some("tinymist".into()),
            version: None,
        })
        .unwrap();
        servers.collect(&mut editor);
        assert_eq!(
            servers.typesetter(&config, &editor),
            Typesetter::TooOld("tinymist".into())
        );
        tell.send(Notice::Ready {
            signature_triggers: Vec::new(),
            name: Some("tinymist".into()),
            version: Some("0.13.10".into()),
        })
        .unwrap();
        servers.collect(&mut editor);
        assert_eq!(
            servers.typesetter(&config, &editor),
            Typesetter::TooOld("tinymist 0.13.10".into())
        );
        tell.send(Notice::Ready {
            signature_triggers: Vec::new(),
            name: Some("tinymist".into()),
            version: Some("0.15.12".into()),
        })
        .unwrap();
        servers.collect(&mut editor);
        assert_eq!(servers.typesetter(&config, &editor), Typesetter::Ready);
        let _: Vec<String> = std::iter::from_fn(|| heard.try_recv().ok()).collect();

        // The id a request went out under, read off what was sent.
        let id_of = |sent: &str| -> i64 {
            let at = sent.find(r#""id":"#).expect("an id") + 5;
            sent[at..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
                .parse()
                .unwrap()
        };
        let ticket = servers
            .execute("tinymist.exportPng", r#"["/a.typ"]"#, true)
            .expect("asked");
        let sent = heard.try_recv().unwrap();
        assert!(
            sent.contains(r#""method":"workspace/executeCommand""#)
                && sent.contains(r#""command":"tinymist.exportPng""#),
            "{sent}"
        );
        assert!(
            servers.due_in().is_some(),
            "an answer owed keeps the loop looking"
        );
        let page = lsp::Executed::Pages {
            total: Some(2),
            pages: vec![(0, "iVBO".into())],
        };
        tell.send(Notice::Answer {
            id: id_of(&sent),
            places: Vec::new(),
            told: None,
            offers: Vec::new(),
            incomplete: false,
            signature: None,
            edits: Vec::new(),
            actions: Vec::new(),
            symbols: Vec::new(),
            spans: Vec::new(),
            error: None,
            executed: Some(page.clone()),
        })
        .unwrap();
        assert!(servers.collect(&mut editor), "an answer is news");
        assert_eq!(servers.take_executed(ticket), Some(Ok(Some(page))));
        assert_eq!(servers.take_executed(ticket), None, "taken once");
        // One not kept is let go; a refusal is kept as what was said.
        let quiet = servers
            .execute("tinymist.scrollPreview", "[]", false)
            .unwrap();
        let quiet_id = id_of(&heard.try_recv().unwrap());
        let refused = servers.execute("tinymist.exportPng", "[]", true).unwrap();
        let refused_id = id_of(&heard.try_recv().unwrap());
        for (id, error) in [
            (quiet_id, None),
            (refused_id, Some("failed to compile".to_string())),
        ] {
            tell.send(Notice::Answer {
                id,
                places: Vec::new(),
                told: None,
                offers: Vec::new(),
                incomplete: false,
                signature: None,
                edits: Vec::new(),
                actions: Vec::new(),
                symbols: Vec::new(),
                spans: Vec::new(),
                error,
                executed: None,
            })
            .unwrap();
        }
        servers.collect(&mut editor);
        assert_eq!(servers.take_executed(quiet), None);
        assert_eq!(
            servers.take_executed(refused),
            Some(Err("failed to compile".into()))
        );

        // **Answers nobody takes are kept to a few**, the oldest let go, and
        // **one kept from before a restart answers nothing asked after**,
        // although the new server's ids start again.
        let answer = |id: i64, error: &str| Notice::Answer {
            id,
            places: Vec::new(),
            told: None,
            offers: Vec::new(),
            incomplete: false,
            signature: None,
            edits: Vec::new(),
            actions: Vec::new(),
            symbols: Vec::new(),
            spans: Vec::new(),
            error: Some(error.to_string()),
            executed: None,
        };
        let restarted_at = servers.tinymist_mut().unwrap().next_ask;
        let mut tickets = Vec::new();
        for n in 0..EXECUTED_KEPT + 3 {
            tickets.push(servers.execute("tinymist.exportPng", "[]", true).unwrap());
            tell.send(answer(
                id_of(&heard.try_recv().unwrap()),
                &format!("old {n}"),
            ))
            .unwrap();
        }
        servers.collect(&mut editor);
        assert_eq!(servers.executed.len(), EXECUTED_KEPT);
        assert_eq!(servers.take_executed(tickets[0]), None, "the oldest let go");
        servers.tinymist_mut().unwrap().next_ask = restarted_at;
        let new = servers.execute("tinymist.exportPng", "[]", true).unwrap();
        let new_id = id_of(&heard.try_recv().unwrap());
        assert_eq!(new_id, restarted_at, "the same id as an old answer's");
        assert_eq!(servers.take_executed(new), None, "not answered yet");
        tell.send(answer(new_id, "new")).unwrap();
        servers.collect(&mut editor);
        assert_eq!(servers.take_executed(new), Some(Err("new".into())));

        // Each text handed over counts.
        let before = servers.typst_told();
        servers.follow(&mut editor, &config);
        assert_eq!(servers.typst_told(), before + 1, "didOpen");
        assert!(servers.have_the_latest(&editor));
        let _ = std::fs::remove_file(&path);

        // No tinymist at all.
        let empty = Servers::default();
        let mut bare = yumete_config::Config::default();
        bare.lsp.insert("typst".into(), Vec::new());
        assert_eq!(empty.typesetter(&bare, &editor), Typesetter::Missing);
    }

    /// **A server lost is written in the log, with the last it said on
    /// stderr** (`:log-open`): the status line keeps it until the next key,
    /// and why a server died is usually the last thing it said.
    #[test]
    fn a_lost_server_is_written_in_the_log_with_its_last_words() {
        let dir = tmp().join(format!("yumete-lsp-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let log = dir.join("yumete.log");
        yumete_core::diag::log_on_this_thread(Some(log.clone()));
        let (mut editor, _path) = editor_on("h.rs", "fn main() {}\n");
        let (mut servers, _heard, tell) = Servers::pretend("rust");
        if let Some(server) = servers.running.get(&Servers::findable()) {
            server
                .stderr_tail
                .lock()
                .unwrap()
                .push_back("index went past the end".into());
        }
        drop(tell);
        servers.collect(&mut editor);
        let said = std::fs::read_to_string(&log).expect("written");
        assert!(said.contains(&Servers::findable()), "{said}");
        assert!(
            said.contains("index went past the end"),
            "its last words: {said}"
        );
        yumete_core::diag::log_on_this_thread(None);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// **`:lsp-stop` puts the servers down and keeps them down; `:lsp-restart`
    /// starts them again** (helix's two names).
    ///
    /// Warning: **A real program, and a harmless one**: `cat` answers nothing and
    /// is killed at the end. The test executable that [`Servers::findable`]
    /// names must never be started as a server — it would run every test
    /// again, inside this one.
    #[cfg(unix)]
    #[test]
    fn a_stopped_server_stays_stopped_until_it_is_restarted() {
        const CAT: &str = "/bin/cat";
        let mut config = yumete_config::Config::default();
        config.lsp.insert(
            "rust".into(),
            vec![yumete_config::Server {
                command: CAT.into(),
                ..Default::default()
            }],
        );
        let (mut editor, path) = editor_on("g.rs", "fn main() {}\n");
        let mut servers = Servers {
            settle: std::time::Duration::ZERO,
            ..Default::default()
        };
        let (heard, tell) = servers.pretend_one("rust", CAT);
        servers.follow(&mut editor, &config);
        tell.send(Notice::Said {
            path: path.clone(),
            said: vec![Problem {
                line: 0,
                utf16_column: 0,
                severity: Severity::Warn,
                message: "an unused thought".into(),
                source: None,
                code: None,
            }],
            raw: Vec::new(),
        })
        .unwrap();
        servers.collect(&mut editor);
        assert_eq!(editor.problem_count(), 1);
        while heard.try_recv().is_ok() {}

        servers.obey(LspControl::Stop, &mut editor, &config);
        let went: Vec<String> = heard.try_iter().map(|m| method(&m)).collect();
        assert_eq!(
            went,
            ["shutdown", "exit"],
            "asked to go before it is made to"
        );
        assert!(servers.running.is_empty());
        assert_eq!(editor.problem_count(), 0, "its words go with it");
        assert_eq!(
            servers.says.take(),
            Some(say!("lsp.stopped-on-request", CAT))
        );
        assert_eq!(
            servers.standing(&editor, &config),
            Standing::Lost(Lost::Stopped(CAT.into()))
        );
        // A turn of the loop on the same file does not undo the stop.
        servers.follow(&mut editor, &config);
        assert!(servers.running.is_empty(), "stopped means stopped");
        // Stopping what is not running says so.
        servers.obey(LspControl::Stop, &mut editor, &config);
        assert_eq!(servers.says.take(), Some(say!("lsp.none-running")));

        servers.obey(LspControl::Restart, &mut editor, &config);
        let started = servers.running.contains_key(CAT);
        let says = servers.says.take();
        servers.stop();
        assert!(started, "started again");
        assert_eq!(says, Some(say!("lsp.restarted", CAT)));
    }

    /// **`:lsp-info` lists what runs and what does not, and why.**
    #[test]
    fn the_info_page_names_each_server_and_each_language_without_one() {
        let config = Servers::stocked("rust");
        let (mut editor, _path) = editor_on("i.rs", "fn main() {}\n");
        let (mut servers, _heard, _tell) = Servers::pretend("rust");
        servers.follow(&mut editor, &config);
        servers
            .gone
            .insert("go".into(), Lost::Exited("gopls".into()));
        servers.obey(LspControl::Info, &mut editor, &config);
        let page = editor.current_buffer().rope().to_string();
        assert!(
            page.contains(&say!("file.server-ready", Servers::findable())),
            "{page}"
        );
        assert!(
            page.contains(&say!("lsp.info-files", 1)),
            "told about the one file: {page}"
        );
        assert!(
            page.contains(&format!("go  {}", say!("file.server-exited", "gopls"))),
            "{page}"
        );
        assert!(
            editor.current_buffer().is_readonly(),
            "a report is not a document"
        );
    }
}
