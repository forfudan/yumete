//! The [`Editor`]: top-level state owning the open buffers, the active one, and
//! the modal editing state (mode, cursor, command line).
//!
//! [`Editor::execute`] runs a parsed `:` command, and [`Editor::on_key`] drives
//! the modal state machine (Normal / Insert / Command) from backend-agnostic
//! [`Key`] presses, so the whole interaction can be unit-tested without a
//! terminal.

use crate::say;
use std::cell::{Cell, RefCell};
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};

use regex::Regex;
use ropey::Rope;
use yumete_cjk::{is_han, split_charset, CategorySegmenter, NoReader, Reader, Segmenter};

use crate::buffer::Buffer;
use crate::command::{self, Command, CommandError};
use crate::input::{Key, Mode};
use crate::lookfor;
use crate::motion;
use crate::ruby::{Dialect, Dialects};
use crate::table::layer::{self, Claim, Layer};
use crate::text_store::TextStore;
use crate::zong::{self, Grid, Layout, DEFAULT_ZONG_LENGTH};

/// The two squares a Chinese paragraph opens with — what a level that draws an
/// indent draws when the reader has not named a width.
const DEFAULT_INDENT: usize = 2;

/// The other work area: a buffer, a place in it, and what to look at there.
///
/// **A split does not give the editor a second set of selections** (Feature #176):
/// one pane holds the keys and this holds the place the *other*
/// pane was left at — written when it loses the keys, read when it gets them
/// back. It is the same act `Buffer::cursor` performs when you leave a file,
/// one level up, because two panes can hold one buffer and a buffer has room
/// for one place.
///
/// Warning: 這裏說的是**分屏**那件事，不是選區：有幾個選區（#405，
/// `crate::selection::Selections`）和有幾個工作區是兩回事，一個分屏仍舊只有一組選區。
#[derive(Debug, Clone)]
pub struct Pane {
    /// The buffer's **id**, never its index: closing a file shifts every
    /// index, and a pane that kept one would show a different chapter.
    pub buffer: u64,
    cursor: usize,
    anchor: usize,
    /// `j`/`k` 瞄準的那一列。Warning: **這一半收起來的時候只剩一段選區**（`cursor`/`anchor`
    /// 就是那一段），所以這裏存的是那一段的目標列，不是一組。
    goal_column: Option<usize>,
    /// 竪排那一半的同一件事。見上。
    goal_slot: Option<usize>,
    extend: bool,
    /// What to mark in it while it is only being read — a search hit, say.
    pub highlight: Option<(usize, usize)>,
    /// One line saying what this pane is showing.
    pub caption: String,
    /// Its own jump list, and where it stands in it.
    jumps: Vec<Jump>,
    jump_at: usize,
    /// The tabs this window has shown, the newest last ([`Editor::seen_here`]).
    seen: Vec<u64>,
    /// Opened to show something (`:table-find`, `:git-show`), which `Esc`
    /// puts away; a window the reader split is never one.
    preview: bool,
    /// vim's 'scroll' for this window ([`Editor::half_page`]).
    half_page: Option<(usize, usize)>,
    /// The grid this window reads its file as.
    table: PaneTable,
}

/// **The grid a window without the keys is showing** — its layer, bounds,
/// schema and goal cell, kept as it was when the keys left.
///
/// A table is how that window shows its file, the way its folds and its
/// place are: moving the keys elsewhere does not change it, and bringing
/// them back finds the same layer and the same cell, without asking the
/// file again what it is.
#[derive(Debug, Clone, Default)]
pub(crate) enum PaneTable {
    /// Nobody has asked: the window was handed its file without the keys
    /// ever having been in it (a resumed session, a closed tab it fell back
    /// from). The file is asked what it is when the keys arrive.
    #[default]
    Unasked,
    /// What the window showed when the keys left it — `None` for a page —
    /// and whether it had turned a 縱書 page across to show it.
    Kept {
        view: Option<TableView>,
        turned: bool,
    },
}

impl PaneTable {
    fn view(&self) -> Option<&TableView> {
        match self {
            PaneTable::Kept { view, .. } => view.as_ref(),
            PaneTable::Unasked => None,
        }
    }
}

/// **One place in a jump list**.
///
/// By the buffer's **id**, not its index: closing a buffer shifts every later
/// one down, and a list that kept indices would walk into another chapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Jump {
    buffer: u64,
    /// The file, so that vim's way can open it again once it is closed.
    path: Option<PathBuf>,
    /// The buffer's revision when noted, to carry the places through what
    /// was written since ([`crate::buffer::Buffer::carried`]).
    revision: u64,
    /// Every selection as `(anchor, head)`, and which was primary: helix
    /// gives back the whole selection, vim the cursor.
    ranges: Vec<(usize, usize)>,
    primary: usize,
}

impl Pane {
    /// Where the pane is looking.
    pub fn cursor(&self) -> usize {
        self.cursor
    }
}

/// What a read-only draw is looking at instead of the live work area (#281).
///
/// The renderer asks the editor forty questions a frame — what is on line 12,
/// what is hidden there, where the caret is — and every one of them answers
/// about the **current** buffer. The other half of a split is a different
/// buffer, so without this all forty would answer about the wrong file while
/// the divider above them printed the right file's name.
#[derive(Debug, Clone, Copy)]
struct Viewing {
    /// Into `buffers`, resolved once at the door: the pane keeps an id, and
    /// resolving it per question would be a scan per line of every frame.
    buffer: usize,
    /// The pane's place in that buffer, **clamped there**. The live cursor is
    /// an offset into another file and would index off the end of this one.
    at: usize,
    /// The window it is, so its own folds are the ones drawn.
    window: crate::window::WindowId,
}

/// Holds [`Editor::view_pane`] open, and closes it however the draw ends.
///
/// A guard rather than a closure because the renderer draws through a
/// `&mut Frame` it already holds, and because an override left standing after
/// a panic would put the keys in the wrong file.
///
/// It holds a **shared** borrow of the editor, so nothing can take a mutable
/// one while the override is open: 「reading only」 is not a rule anybody has
/// to remember here, it is the only program that compiles.
#[must_use = "the override lasts as long as this guard"]
/// How the gutter numbers lines (`:line-numbers`). The config
/// sets the baseline; the command chooses for the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineNumbers {
    #[default]
    Absolute,
    /// The cursor line's own number, the others their distance from it — so
    /// `3k` and `5j` read straight off the gutter. With a selection the
    /// count runs from the head; with several cursors, from the primary.
    Relative,
    None,
}

impl LineNumbers {
    pub const NAMES: [&'static str; 3] = ["absolute", "relative", "none"];

    pub fn name(self) -> &'static str {
        match self {
            LineNumbers::Absolute => "absolute",
            LineNumbers::Relative => "relative",
            LineNumbers::None => "none",
        }
    }

    pub fn parse(word: &str) -> Option<LineNumbers> {
        match word.trim().to_ascii_lowercase().as_str() {
            "absolute" => Some(LineNumbers::Absolute),
            "relative" => Some(LineNumbers::Relative),
            "none" => Some(LineNumbers::None),
            _ => None,
        }
    }
}

pub struct Viewed<'a> {
    editor: &'a Editor,
    previous: Option<Viewing>,
    previous_wrap: Option<usize>,
    /// The colour tables put aside while another text is drawn, swapped
    /// back when it is done ([`Editor::view_diff_other`]).
    code: Option<&'a RefCell<fences::CodeCache>>,
}

impl Drop for Viewed<'_> {
    fn drop(&mut self) {
        self.editor.viewing.set(self.previous);
        self.editor.viewing_wrap.set(self.previous_wrap);
        if let Some(spare) = self.code {
            self.editor.code_cache.swap(spare);
        }
    }
}

/// The places one search found, in the buffer and revision it found them in.
#[derive(Debug, Clone)]
struct Hits {
    /// The buffer's id — never its index.
    buffer: u64,
    /// The revision it was searched at. An edit does not move the offsets
    /// *usefully*, so a stale list is dropped rather than adjusted.
    revision: u64,
    spans: Vec<(usize, usize)>,
    at: usize,
    /// Whether `n` walks them backward: vim's `#` made them.
    backward: bool,
}

/// Which lines are off the page, against the buffer and revision they were
/// worked out for — and the span of lines where folding is unsafe because
/// something other than prose is written there.
type FoldMap = ((u64, u64), Vec<bool>, (usize, usize));

/// 字典面板裏的一欄：欄名跟欄裏的字（「拆分」——「刀二阝」）。
///
/// 哪幾欄是拆分表說的事，核心不認它們——所以不是一支枚舉。欄名是一個**消息標籤**
/// （`ime.lookup.code`），畫的時候纔照讀者的語言說出來（[`Found::said_rows`]）：
/// 查表的那一層沒有消息表。
pub type Gloss = (&'static str, String);

/// 字典面板查一個字查到的東西。
///
/// 兩件事，不是一件：畫哪幾欄，以及**拆分表裏到底有沒有這個字**。符號有碼位而
/// 沒有拆法，漢字在碼表沒載的時候也是——兩種的欄目長得一樣，而底下要說的那一句
/// 不一樣。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// 要畫的那幾欄，照畫的次序。**不會是空的**：每個字都有碼位。
    pub rows: Vec<Gloss>,
    /// 拆分表裏有沒有這個字。
    pub divided: bool,
}

impl Found {
    /// The rows, each name said in the reader's language. Said as it is
    /// drawn, so a change of language reaches a panel already open.
    pub fn said_rows(&self) -> Vec<(String, String)> {
        self.rows
            .iter()
            .map(|(tag, value)| (crate::messages::say(tag, &[]), value.clone()))
            .collect()
    }
}

/// Every line's block and every merge conflict in the document, against the
/// buffer they were worked out for and that buffer's revision — the two things
/// that decide whether they are still true.
///
/// The conflicts ride along because they come out of the same walk: the block
/// scan already reads every line's opening, and the four markers are settled
/// by exactly those characters (#249).
type BlockCache = (
    (u64, u64),
    Vec<crate::markdown::Block>,
    Vec<crate::conflict::Conflict>,
);

/// What Ruby mode will write when the reading is submitted.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RubyTarget {
    /// A group already in the text: its whole span, and the base inside it.
    Existing {
        span: (usize, usize),
        base: (usize, usize),
        /// The spelling it is written in, which a corrected reading keeps.
        dialect: Dialect,
    },
    /// A stretch of plain text to wrap in new markup.
    New { span: (usize, usize) },
}

/// **What vim's Insert `C-v` has read of a character's code** (vim's
/// `get_literal`): up to three decimal digits (255 at most), `x` and two hex
/// digits, `o` and three octal ones, `u` and four hex digits, `U` and eight.
/// The letters name a base wherever they come, as vim reads them: `C-v 6 5 x`
/// is `A`, its `x` taken.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
struct LiteralCode {
    hex: bool,
    octal: bool,
    unicode: Option<char>,
    value: u32,
    digits: u8,
}

/// What a key after Insert `C-v` comes to.
enum Literally {
    /// Part of a code still being typed.
    Waiting(LiteralCode),
    /// Write this, and then, when `true`, press the key as typed: a code
    /// ended early by a key that is not one of its digits.
    Write(Written, bool),
}

/// What Insert `C-v` writes.
enum Written {
    Char(char),
    /// The buffer's own line ending: `C-v C-j`, how pasted text keeps its
    /// line breaks for `.` and macros.
    LineBreak,
    Nothing,
}

impl LiteralCode {
    /// The next key typed after `C-v` and what came before it.
    fn read(self, key: Key) -> Literally {
        let mut code = self;
        match key {
            Key::Char('x' | 'X') => code.hex = true,
            Key::Char('o' | 'O') => code.octal = true,
            Key::Char(u @ ('u' | 'U')) => code.unicode = Some(u),
            _ => {
                let radix = match (code.hex || code.unicode.is_some(), code.octal) {
                    (true, _) => 16,
                    (false, true) => 8,
                    (false, false) => 10,
                };
                let digit = match key {
                    Key::Char(c) => c.to_digit(radix),
                    _ => None,
                };
                let Some(digit) = digit else {
                    return match code.digits {
                        0 => Literally::Write(Self::as_typed(key), false),
                        _ => Literally::Write(code.written(), true),
                    };
                };
                code.value = code.value.saturating_mul(radix).saturating_add(digit);
                code.digits += 1;
            }
        }
        if code.value > 255 && code.unicode.is_none() {
            code.value = 255;
        }
        let enough = match (code.hex, code.unicode) {
            (true, _) => 2,
            (false, Some('u')) => 4,
            (false, Some(_)) => 8,
            (false, None) => 3,
        };
        match code.digits >= enough {
            true => Literally::Write(code.written(), false),
            false => Literally::Waiting(code),
        }
    }

    /// The character the code names. vim keeps a NUL as one, and so does
    /// the text; a number no character has writes nothing.
    fn written(self) -> Written {
        char::from_u32(self.value).map_or(Written::Nothing, Written::Char)
    }

    /// A key written as the character it sends: Enter a carriage return,
    /// a control key its control character.
    fn as_typed(key: Key) -> Written {
        match key {
            Key::Char(c) => Written::Char(c),
            Key::Tab => Written::Char('\t'),
            Key::Enter => Written::Char('\r'),
            Key::Esc => Written::Char('\u{1b}'),
            Key::Ctrl('j') => Written::LineBreak,
            Key::Ctrl('?') => Written::Char('\u{7f}'),
            Key::Ctrl(c) => match c.to_ascii_uppercase() as u32 {
                n @ 0x40..=0x5f => char::from_u32(n - 0x40).map_or(Written::Nothing, Written::Char),
                _ => Written::Nothing,
            },
            _ => Written::Nothing,
        }
    }
}

/// A pending multi-key operator awaiting its next key.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pending {
    None,
    /// A `g` goto sequence (`gg`, `ge`, `gh`, `gl`, `gs`).
    Goto,
    /// A `Space` sequence — Helix's menu of the things that are not motions.
    Space,
    /// A find/till sequence (`f`, `t`, `F`, `T`) awaiting the target character.
    Find(FindKind),
    /// `r` awaiting the character to write over the selection.
    Replace,
    /// `"` awaiting the letter naming a register.
    Register,
    /// vim's `q` and `@`, waiting for the letter of the register the macro
    /// is recorded into or played from.
    MacroRegister {
        record: bool,
        count: usize,
    },
    /// **`C-g` 剛按下，撤銷已經斷了**——等着把跟在後面那個 `u` 吞掉。
    ///
    /// vim 的正統拼法是 `C-g u`（`:h i_CTRL-G_u`，字面意思「斷開 undo 序列」），
    /// 而這裏 `C-g` 底下没有第二件事，那個 `u` 是純儀式。**兩種都收**：斷在
    /// `C-g` 上，`u` 來了就吞掉、不來就算了——Warning: 不吞的話，vim 手打完 `C-g u`
    /// 會在稿子裏留下一個游離的「u」。
    ///
    /// Warning: **helix 那個拼法抄不了**：它用 `C-s`，而終端裏 `C-s` 是 XOFF，按下去
    /// 屏幕會凍住（除非 `stty -ixon`）。
    UndoBreak,
    /// **vim's Insert `C-v`, waiting for the character to write as it is**
    /// (`:h i_CTRL-V`): no pair closes after it and no list opens; Enter is
    /// a carriage return, Esc and Tab are themselves, and digits, or `x` `o`
    /// `u` `U` and digits, are a character's code ([`LiteralCode`]). Pasted
    /// and completed text is kept for `.` and macros in this form, so it
    /// plays back as it went in; a line break in it is `C-v C-j`.
    Literal(LiteralCode),
    /// **`空格 t x` — 轉換表格格式**，等着那一個格式名。
    ///
    /// 命令是 `:convert-table`；這一組是它的鍵位，`p` pipe、`c` csv、`t` tsv。
    TableConvert,
    /// **`C-w n`: a blank window**, waiting for where (helix's `n` group):
    /// `s` below, `v` beside.
    RegionNew,
    /// An `m` match sequence awaiting its verb (`m`, `i`, `a`, `s`, `d`, `r`).
    Match,
    /// **A vim operator waiting for its motion** — `d`, `c`, `y` under the vim
    /// preset (#429).
    ///
    /// `op` is the letter that was pressed; `first` is the key that arrived
    /// after it, when one has — the start of a two-key motion (`g` before
    /// `gg`) or a motion still owed a character (`f` before `f,`). No motion
    /// is longer than two keys, which is why one character is the whole of
    /// what has to be remembered.
    VimOperator {
        op: char,
        first: Option<char>,
    },
    /// `mi` / `ma` awaiting the delimiter naming the pair.
    MatchPair {
        around: bool,
    },
    /// `ms` awaiting the delimiter to wrap the selection in.
    Surround,
    /// `md` —— 等一個字符說拆哪一種（`m` ＝ 最內層）。同 helix。
    SurroundOff,
    /// `mr` awaiting the delimiter to replace…
    SurroundFrom,
    /// …and then the one to replace it with.
    SurroundTo(char),
    /// `t` in a table, awaiting the structural edit it opens.
    Table,
    /// **`空格 o` — 開上次的那一組**，等着它底下那個字母。
    Open,
    /// **`空格 z` — 輸入法那一組**，等着它底下那個字母。
    ///
    /// Yume 那邊的快捷鍵是 ⌃⇧ 加一個字母，兩邊儘量對齊，所以這一層的
    /// 字母**抄 Yume 的 ⌃⇧ 那一張表**：`m` 上屏方式（⌃⇧M）、`y` 輸入預測
    /// （⌃⇧Y）、`i` 選方案（⌃⇧I）、`n` 下一個方案（⌃⇧N）、`/` 注解（⌃⇧/）、
    /// `3`–`9` 一頁幾條（⌃⇧3–9）。Yume 沒有的那幾樣另取，而 Yume 有、yumete
    /// 還沒有的那些字母**留着不挪用**，省得哪天做了還要再改一次手。
    Yume,
    /// `空格 z` 底下那個字母按完了，等着它的值——`m` 上屏方式、`p` 候選欄、
    /// `e` 預編輯，三樣各有三四個值。
    YumeValue(char),
    /// `空格 ,` — the settings a writer flips while writing, a key each.
    Quick,
    /// A letter of `空格 ,` that has values, waiting for one: `l` line
    /// numbers, `r` rendering, `m` light or dark.
    QuickValue(char),
    /// `M` awaiting the letter to name this place by.
    Mark,
    /// `'` awaiting the letter of a place to go back to.
    Recall,
    /// `]` or `[` — 「the next one of these」, and which way. Helix keeps the
    /// walks between things a document *has* on the brackets, and #249's
    /// `]c` is the first of them here.
    Hop {
        forward: bool,
    },
    /// **`z` 那一層在等哪一行**（`zz`/`zt`/`zb`）。
    Aim,
    /// `Z` — the same layer, and it stays open until `Esc` (helix's sticky view
    /// mode).
    AimStuck,
    /// `空格 m` — what to keep of the merge conflict under the cursor.
    Conflict,
    /// **`C-w`/`空格 w` 之後那一層：區域**（照 helix 的
    /// `keymap/default.rs` 裏 `C-w` 與 `space w`——那兩處是同一組，兩扇門）。
    ///
    /// `空格 w` 是「區域」那一類操作的前綴（helix 叫「window」）。Warning:
    /// **一組要有好幾個成員纔值一個前綴**：走到哪一區、開關哪一欄、切一刀、
    /// 關掉、只留這一個。
    Region,
    /// **A group of the reader's own**: a table in the config
    /// under a key that opens no built-in group, by its node in the key tree
    /// in force (`keymap.rs`).
    Node(u16),
    /// A `:s …c` is asking about one match — `y`/`n`/`a`/`q`/`l` (#415).
    ///
    /// Unlike every other pending here this one is not opened by a key: the
    /// command opens it and it stays open across many keys, one per match.
    Confirm,
    /// **`:3,1s` 的範圍是反的**，問一句再改，不默默對調成 1–3。
    ///
    /// vim 問「Backwards range given, OK to swap
    /// (y/n)?」——而「我寫反了」和「我故意寫反」在屏幕上長得一樣，所以它問。
    SwapRange,
    /// `` ` `` — 「不改它說什麼，只改它長什麼樣」 (§5.2.3 ②).
    ///
    /// Helix spends three top-level keys here (`` ` `` 小寫, `` A-` `` 大寫,
    /// `~` 互換) on an operation that is the **identity on 漢字** — only
    /// full-width Ａ↔ａ actually maps. By the level law they can wait for a
    /// second key, so they are a group and the three keys stay unbound.
    Case,
}

impl Pending {
    /// Is the key this is waiting for **a character of the document**, rather
    /// than a letter naming a command (#414)?
    ///
    /// The difference is who may type it. A register's name and a mark's are
    /// ASCII by construction — `"a`, `Ma` — but the character `f` looks for,
    /// the character `r` writes and the delimiter `ms` wraps with are all
    /// **what is in the manuscript**, and in this editor the manuscript is
    /// Chinese: 「，」, 「」, 【】. None of those can be typed on a keyboard
    /// with the input method held off, which is what Normal mode does — so
    /// without this question `f，`, `ms「` and `mi《` would be spellings
    /// nobody could reach.
    ///
    /// Asked once here rather than listed at each gate: the preedit, the
    /// candidate panel and the lone-Shift tap all light up from this one
    /// answer, and a pending added later is a pending this question is asked
    /// about.
    fn takes_a_character(self) -> bool {
        match self {
            Pending::Find(_)
            | Pending::Replace
            | Pending::MatchPair { .. }
            | Pending::Surround
            | Pending::SurroundOff
            | Pending::SurroundFrom
            | Pending::SurroundTo(_) => true,
            // `y`/`n`/`a`/`q`/`l` name what to do, not what to write；
            // `C-g` 後面那個 `u` 也不是要寫進去的字。
            Pending::UndoBreak
            | Pending::Literal(_)
            | Pending::Confirm | Pending::SwapRange | Pending::None
            | Pending::Goto
            | Pending::Yume
            | Pending::YumeValue(_)
            | Pending::Quick
            | Pending::QuickValue(_)
            | Pending::Open
            | Pending::Space
            | Pending::Register
            | Pending::MacroRegister { .. }
            | Pending::Case
            | Pending::Match
            | Pending::Table
            | Pending::TableConvert
            | Pending::Mark
            | Pending::Recall
            | Pending::Hop { .. }
            // `z` 那一層等的是 `z`/`t`/`b`，不是一個要寫進去的字。
            | Pending::Aim
            | Pending::AimStuck
            // 區域那一組等的是 `w`/`hjkl`/`e i E I`/`s q o`，一個要寫進去的
            // 字都没有。
            | Pending::Region
            | Pending::RegionNew
            | Pending::Conflict
            | Pending::Node(_) => false,
            // **A vim operator is waiting for a *motion*, which is keys** — the
            // character `f` asks for is read by the motion itself.
            //
            // Warning: **`di`/`da` 之後也不開輸入法**：**它等的那一個鍵多半根本不是
            // 要寫進去的字**：`diw` 的 `w` 是「詞」，`dip` 的 `p` 是「段」，`dis` 的
            // `s` 是「句」。開着輸入法的話，`diw` 會把 `w` 當成碼，往稿子裏上屏一個
            // 「中」。
            //
            // 全角括號不靠這一條：`pair_family`（§5.15 三）讓 `di(` 自己就認得
            // （）〔〕「」，ASCII 一個鍵到底。
            Pending::VimOperator { .. } => false,
        }
    }

    /// **要不要為這一格請輸入法來** —— 前端問的是這一支（`composes_here`）。
    ///
    /// Warning: **和 [`Self::takes_a_character`] 有意不同，差的就是 `mi`/`ma`**。
    /// 那兩個照樣**吃**一個字符鍵，可它等的是**物件的名字**，
    /// 不是要寫進稿子的字：`mik` 的 `k` 是「標記」、`mis` 的 `s` 是「句」、
    /// `mip` 的 `p` 是「段」。開着輸入法，那一鍵會被當成碼吃掉——`mam` 最後
    /// 那個 `m` 會變成輸入法的候選框。
    ///
    /// 這和底下 `VimOperator` 那一條（`di`/`da`）是**同一個理由**；vim 可視
    /// 模式的 `vi`/`va` 走的是同一個 `Pending`，一併算在這裏。
    ///
    /// 全角那一族不靠輸入法：`pair_family` 讓 `ma(` 認得（）〔〕、`ma[` 認得
    /// 「」，ASCII 一個鍵到底（量過）。
    ///
    /// Warning: **没有去拒收非 ASCII。** 挂不起系統輸入法的平臺上（fcitx5 那一端
    /// 還没有模態挂起）`ma「` 照樣要管用，所以 [`Self::takes_a_character`] 仍然
    /// 收它——這裏改的只是「不主動請輸入法來」。
    fn wants_the_ime(self) -> bool {
        (self.takes_a_character() && !matches!(self, Pending::MatchPair { .. }))
            || self.owes_a_found_character()
    }

    /// **A vim operator owed the character of its `f`/`t`** (`df`, `dt`,
    /// `cF`): what `f` alone looks for, `df` looks for too, so `dt京` is typed
    /// the way `f京` is. Not in [`Self::takes_a_character`]: the operator
    /// reads the character as the key path does ([`Editor::insert_committed`]),
    /// where `.`, the macro and every cursor are already answered.
    fn owes_a_found_character(self) -> bool {
        matches!(
            self,
            Pending::VimOperator {
                first: Some('f' | 'F' | 't' | 'T'),
                ..
            }
        )
    }
}

/// Which way an in-line character search runs.
///
/// `f`/`F` land on the character, `t`/`T` stop one short of it (till).
/// 「走到下一個某字母的前面」 rarely has anything to land on in a Chinese
/// manuscript, while 「走到下一個某字母」 does — which is why the default keys
/// can give `t` to the table group (§14).
#[derive(Clone, Copy, PartialEq, Eq)]
enum FindKind {
    Forward,
    Backward,
    /// `t` — the same search, stopping one short of what it found.
    Till,
    /// `T` — backwards, stopping one short.
    TillBack,
}

impl FindKind {
    fn forward(self) -> bool {
        matches!(self, FindKind::Forward | FindKind::Till)
    }

    fn till(self) -> bool {
        matches!(self, FindKind::Till | FindKind::TillBack)
    }

    /// The other direction, keeping the 「till」 half — what `,` asks for.
    fn flipped(self) -> FindKind {
        match self {
            FindKind::Forward => FindKind::Backward,
            FindKind::Backward => FindKind::Forward,
            FindKind::Till => FindKind::TillBack,
            FindKind::TillBack => FindKind::Till,
        }
    }
}

/// How many hits `:grep` gathers before it stops looking.
///
/// A listing longer than this is not an answer, it is the manuscript again;
/// the writer wants a narrower pattern, and being told so beats waiting.
/// How much bigger a `:write` has to be than the file on disk before it stops
/// to ask (Feature #295).
///
/// **Both bounds, not either.** 翻倍 alone fires on a 3 KB draft that grew to
/// 7 KB, which is a morning's writing; +256 KB alone fires on a long book
/// gaining a chapter. Together they describe the accident this exists for —
/// an alignment, a paste, a generated block — where the file *multiplies* and
/// the amount is more than a person types in a day: 425,694 bytes to
/// 2,945,642, say, on one keystroke.
const OVERSIZE_JUMP: u64 = 256 * 1024;

/// How many rows a listing holds. Everything is counted; this many are shown.
///
/// `:check` and its family put their findings in a buffer, and a manuscript
/// can have thousands: the count is the useful half of that answer, and the
/// list is for walking.
const LISTING_LIMIT: usize = 500;

/// The two 漢字 [`is_han`] adds by hand — 〇 the year digit and 々 the
/// repetition mark — which `:check-charset` never reports.
///
/// They are in no 字集 list, because those list 漢字 proper and these two are
/// ideographs that live among the punctuation. But they are in the 標點 block
/// every CJK font ships, so reporting them would put 〇 on the page for every
/// 二〇二五年 in the book and bury the finding the check exists for.
const EVERY_FONT_HAS: [char; 2] = ['〇', '々'];

/// How much of a project `:word-discover` reads before it stops.
///
/// The three signals are ratios, so more text only sharpens them; this bound
/// is about the seconds a writer waits, not about the statistics. A novel is
/// one or two megabytes and never reaches it.
const DISCOVER_MAX_BYTES: usize = 16 * 1024 * 1024;

/// **What a writer's files are named** — the extensions `空格 f` lists first.
///
/// Not a filter: a manuscript folder holds a `.png` of a map and a `.csv` of
/// names, and hiding them would make the picker lie about what is there. It is
/// an order, and the order is 「the things you write in, then everything
/// else」.
const PROSE: &[&str] = &[
    "md", "markdown", "txt", "typ", "tex", "org", "rst", "csv", "tsv",
];

/// What the file this session opened most recently is worth in the picker's
/// order, dropping by 20 for each one before it and never below 20.
///
/// Small on purpose: a run of two adjacent letters in a name is worth 800, so
/// this settles which of two equally good matches comes first and never what
/// matches.
const VISITED_BONUS: i64 = 400;

/// A byte count the way a person says it: `425 KB`, `2.9 MB`.
///
/// Rounded on purpose. The question this feeds (#295) is 「did the file just
/// multiply」, and eight digits of a number nobody counts in makes that harder
/// to see, not easier — the multiple is said beside it and carries the answer.
fn human_size(bytes: u64) -> String {
    const K: f64 = 1024.0;
    let n = bytes as f64;
    match bytes {
        0..=1023 => format!("{bytes} B"),
        1024..=1_048_575 => format!("{:.0} KB", n / K),
        _ => format!("{:.1} MB", n / (K * K)),
    }
}

/// The path a Typst `#import` or `#include` names, if the line is one.
///
/// Relative to the file that names it, the way Typst resolves it — a chapter
/// sits beside the main file, not beside wherever the editor was started.
fn quoted_path(line: &str) -> Option<String> {
    let rest = line
        .trim_start()
        .strip_prefix("#import")
        .or_else(|| line.trim_start().strip_prefix("#include"))?;
    let (_, after) = rest.split_once('"')?;
    let (path, _) = after.split_once('"')?;
    (!path.is_empty()).then(|| path.to_string())
}

/// The scheme a link's destination opens with, lowercased, if it has one.
///
/// `https://…` has one, `fu.md` and `第三章` do not, and `mailto:` does — which
/// is the whole point: what is not named here is not handed to the machine.
/// Spelled the way RFC 3986 spells it, except that a single letter is never a
/// scheme, so a Windows path keeps its drive.
fn link_scheme(target: &str) -> Option<String> {
    let (before, _) = target.split_once(':')?;
    let mut chars = before.chars();
    let first = chars.next()?;
    (before.len() > 1
        && first.is_ascii_alphabetic()
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')))
    .then(|| before.to_ascii_lowercase())
}

/// The `=` headings of a Typst source, as `(line, level, title)`.
fn typst_headings(text: &str) -> Vec<(usize, usize, String)> {
    text.lines()
        .enumerate()
        .filter_map(|(line, raw)| {
            let raw = raw.trim_end_matches(['\n', '\r']);
            // Warning: **判準走 `heading_marks`，和着色那一支、大綱那一支同一份**。
            // 另寫一份的話，`=` 後面要不要空白、封不封頂六級稍有出入，同一行就會
            // 在正文裏不畫成標題、卻出現在這張清單上。
            let level = crate::markdown::heading_marks(raw, '=')?;
            let title = raw.trim_start_matches('=').trim();
            (!title.is_empty()).then(|| (line, level, title.to_string()))
        })
        .collect()
}

/// How `i`, `a` and `c` enter a cell.
#[derive(Debug, Clone, Copy)]
enum CellEdit {
    /// Before its first character.
    Start,
    /// After its last.
    End,
    /// Take the whole thing out and start again, **the old text going into the
    /// register** — prose's `c`.
    Replace,
    /// The same, **leaving the register alone** — prose's `A-c`.
    ReplaceKeeping,
}

/// Which line holds the row with each key, and what it was built from.
struct KeyIndex {
    /// The buffer, its revision, and how many lines it had.
    of: (u64, u64, usize),
    keys: HashMap<char, usize>,
}

impl std::fmt::Debug for KeyIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "KeyIndex({} keys)", self.keys.len())
    }
}

/// What the detail panel shows about wherever the cursor is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detail {
    /// What this row is called.
    pub title: String,
    /// The field the cursor is in, so the panel can mark it.
    pub here: String,
    /// Every field, as `(name, value)`. A name ending in `*` is worked out
    /// rather than stored.
    ///
    /// **`None` is not the same as `Some("")`**: an empty field is a finding in
    /// a 拆分表, and a field this row does not have at all is a *different*
    /// finding — the row is short, and a panel that drew both as a blank would
    /// leave a person fixing cells by eye unable to tell them apart.
    pub rows: Vec<(String, Option<String>)>,
    /// The rows this cell points at, and whether each one exists.
    pub links: Vec<(char, Option<usize>)>,
}

/// What `:shot` asked the front end to do once this frame is on the screen.
///
/// The editor decides *what* — which file, and whether the picture keeps its
/// colours — and refuses before the frame is drawn if it cannot. The front end
/// is the only half that holds the cells, so it does the writing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShotJob {
    /// Hand the screen to the platform's own screenshot program, which leaves
    /// the picture on the clipboard.
    Screen,
    /// The same program, told to write the picture here instead.
    Png { target: PathBuf },
    /// Write the frame here — coloured HTML unless `text`.
    Page { target: PathBuf, text: bool },
}

/// What the row below the status line has to say.
///
/// Structured rather than one string, so a key can be set apart from what it
/// does. A run of 「hjkl 走格 · c 換格 · y Y 取格/行」 all in one colour is a
/// wall to read; the same keys lit and their meanings quiet is a thing to
/// glance at, which is the only way the command row earns its row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hint {
    /// Nothing has happened and nothing is half-pressed.
    Quiet,
    /// Something just happened.
    Says(String),
    /// A named set of keys: what this is, then each key and what it does.
    ///
    /// The *keys* are not said in any language — `hjkl` is `hjkl` everywhere —
    /// so almost every one of them is a `&'static str`. What they mean is a
    /// `String`, because it is said in the reader's.
    ///
    /// Warning: The key is a [`Cow`](std::borrow::Cow) rather than a plain `&'static str` because one
    /// menu's keys are **read off the document**: the register panel lists the
    /// letters that actually hold something, and which letters those are is
    /// only known at the moment the panel is drawn.
    ///
    /// A meaning may end in a tab and a value ([`MENU_VALUE`]): the setting
    /// the key changes, where it stands now. The panel draws it as a column
    /// of its own.
    Keys(String, KeyRows),
}

/// What parts a key row's meaning from the value it shows beside it.
pub const MENU_VALUE: char = '\t';

pub type KeyRows = Vec<(std::borrow::Cow<'static, str>, String)>;

/// **What a binding's right side is handed in as**: one command (`String`),
/// or several run in order (`Vec<String>`, helix's list).
pub trait BindingCommands {
    fn into_commands(self) -> Vec<String>;
}

impl BindingCommands for String {
    fn into_commands(self) -> Vec<String> {
        vec![self]
    }
}

impl BindingCommands for Vec<String> {
    fn into_commands(self) -> Vec<String> {
        self
    }
}

/// A command line to run, and how the writer expects to watch it.
///
/// Two verbs because there are two situations, and each has a right answer.
/// `:sh wc -w ch01.md` wants a **number**, and wants it where the text is —
/// captured, brought back, kept. `:!make` wants to **watch it run**, in colour,
/// with its own prompts — so the editor steps off the screen and lets it have
/// the terminal, which is exactly what vi's `:!` has always done and what a
/// captured pipe cannot reproduce.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shell {
    pub line: String,
    pub how: How,
}

/// **一趟正在背景跑的搜索**（§5.93）。
///
/// 搜索跑在旁邊，按鍵那一下不等它，所以不設「最多找幾秒就收手」的閘——那道閘
/// 會讓編輯器裏找到的比命令行少。
pub(crate) struct Searching {
    /// 哪一趟。收的時候對一下號，對不上就是上一趟的殘響。
    pub generation: u64,
    pub heard: std::sync::mpsc::Receiver<(u64, crate::editor::find::Found)>,
    /// 撥上去那一趟就收攤：改查詢、關面板、再搜一次，都撥它。
    pub stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// **這一趟什麼時候開跑的**——面板那個轉圈照它算第幾格。
    ///
    /// 轉圈那一支不存狀態，只問「從什麼時候開始忙」（`spinner::frame`），所以這
    /// 裏只要記一個時刻；誰都不必數格子，也不會有兩處轉得不同步。
    pub since: std::time::Instant,
}

/// **一趟正在背景跑的走查，喂着挑選器**：流式化，和 helix 一樣不設上限。
///
/// 走查要是跑在按鍵那一下上，就得兩道閘護着畫面（檔數封頂、時限硬停），代價有
/// 兩個——大目錄裏開一次 `空格 f` 要凍住好幾秒（中間一幀都不說它在幹什麼），而
/// 封頂之後的檔**打出全名也搜不到**（名單一次建好再打分，不在名單上的就不存在）。
/// helix 把走查的每一條路徑流着喂給 `nucleo`，所以它連上限都不需要。
///
/// 這一支和 [`Searching`] 同形，照它寫的：旁邊一條線程、每幀收一批、一格 `stop`。
pub(crate) struct Filling {
    pub heard: std::sync::mpsc::Receiver<Vec<(std::path::PathBuf, String)>>,
    /// 面板一關就撥上去（[`walk_until_told`] 下一個條目上收攤）。
    pub stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// 什麼時候開跑的——轉圈那一支照它算第幾格，同 `Searching::since`。
    pub since: std::time::Instant,
}

/// **落地就叫停。** 面板關了、編輯器整個没了，那一趟就不必走下去。
///
/// Warning: **不能只靠「送不出去就自己停」。** 那一句要等下一批滿了（五百一十二個檔）
/// 纔發現收的人走了；一棵大樹上那是好幾秒的白跑，而測試裏那是幾條在背景裏搶磁盤
/// 的線程。撥這一格是立刻的：走查每一個條目看它一眼。
impl Drop for Filling {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// **一次跨檔替換動過的一份緩衝**，記得住它當時的樣子。
///
/// 只記一個號夠用來「逐份撤回」，不夠用來回答兩個問題：**這一份後來
/// 有没有又被改過**（`depth`），和**按鈕上該寫哪個名字**（`name`）。少了第一個，
/// `R` 之後手打幾個字再按 `u`，撤掉的是那幾個字而屏幕上寫着「撤回了剛纔那次替換」。
pub(crate) struct Undone {
    pub buffer: u64,
    /// 換完那一刻這一份的撤銷棧有多深（[`crate::buffer::Buffer::undo_depth`]）。
    pub depth: usize,
    /// 給人看的名字。
    pub name: String,
    /// **這一份換掉了幾處**。
    ///
    /// Warning: **不能問 `replace_tally`**：那一格在報完「共替換 N 處」的時候就被
    /// `mem::take` 拿走了，再問會讓撤回那扇窗寫成「涉及 2 個文件 **0** 處」。一批做完就没了的數，不能在它死後再問一次。
    pub hits: usize,
}

/// **Where a shell command's output goes** (helix's four).
///
/// helix spells them `|`, `A-|`, `!`, `A-!` and calls them `Replace`,
/// `Ignore`, `Insert`, `Append` (`ShellBehavior`). Warning: **Only two of the four
/// feed the selection in** — `shell_impl` reads
/// `let pipe = match behavior { Replace | Ignore => true, Insert | Append => false }`.
/// `!date` is vi's `:r !date`: run a command and put its answer here, and the
/// paragraph the cursor happens to be in is none of its business.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Put {
    /// `|` — the output takes the selection's place.
    Replace,
    /// `!` — the output goes in front of it, which stays.
    Before,
    /// `A-!` — the output goes after it, which stays.
    After,
    /// `A-|` — nothing comes back. For sending text *out*.
    Nowhere,
    /// One value (`:decimo`): its line break dropped, after the selection
    /// but in front of a line break the selection ends on, so a value asked
    /// for at a line's end stays on that line.
    Value,
    /// The selection kept and its value after it, ` = ` between them
    /// (`:decimo-append`), on the selection's line as [`Put::Value`] is.
    Equation,
    /// `:read !cmd`: the output as lines of their own below line `n` of
    /// the text (`0` above the first), the selection left where it is.
    Lines(usize),
}

/// The text a pipe was given: which buffer, at which revision, and the
/// span of it that the output goes back to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PipeAt {
    buffer: u64,
    revision: u64,
    start: usize,
    end: usize,
}

/// What is done with a command's output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum How {
    /// Bring it back into a buffer (`:sh`).
    Capture,
    /// Let the command have the terminal and watch it run (`:!`).
    Terminal,
    /// Run it over the selection and do [`Put`] with what it says
    /// (`:pipe` and its three siblings).
    Pipe(String, Put),
    /// Run it once on each selection, given as its input, and keep the
    /// selections it exits 0 on (helix's `$`, `:keep-pipe`).
    Keep(Vec<String>),
    /// Give a program the whole terminal in `dir` and take it back when it
    /// ends, with no key asked for (`:run-in-terminal`, lazygit, yazi); the
    /// files it names in `chooser`, when it writes one, are opened.
    Program {
        dir: PathBuf,
        chooser: Option<PathBuf>,
    },
}

/// A file to hand to the typesetter, or a typesetter to stop.
///
/// `:render full` is how much of the result *this* page shows; this is the
/// other kind of preview — the real one, made by the tool that makes the book,
/// shown where a book can be shown. They are different questions and they get
/// different words.
/// A language's own command, which the front end runs (Feature #197).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageRun {
    /// The verb the reader asked for: `format`, `preview`, or a name of their
    /// own.
    pub verb: String,
    /// Which language's table to look in — the buffer's syntax, by name.
    pub language: String,
    /// The file it is about.
    pub path: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Preview {
    /// The browser already shows this preview: open its page again rather
    /// than start the typesetter afresh. Starting another would compile the
    /// whole book again to answer 「where was that page again?」.
    Show,
    /// **The page beside the text** (`:preview`, `:preview-window`,
    /// `:preview-lock`): the preview of the document `path`, following the
    /// focus or `locked` to it, in a window opened by the front end, which
    /// knows whether this terminal draws pictures and how old the tinymist
    /// is. With `fallback`, a window that cannot be drawn shows the preview
    /// in the browser instead.
    Window {
        path: PathBuf,
        syntax: crate::syntax::Syntax,
        fallback: bool,
        locked: bool,
    },
}

/// How much of the result the page shows.
///
/// One axis, not two switches: each step shows more of what the file *means*
/// and less of how it is written — and the same three names the other three
/// dimensions take, because it is the one that assigns them (#283).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Render {
    /// The file exactly as it is, in one colour.
    Off,
    /// Coloured, with every marker still on the page. The default: this is a
    /// manuscript, and you have to be able to see what is in the file.
    ///
    /// **It adds and it does not take away** — style over the characters the
    /// writer typed, and never a character fewer. That is the law the other
    /// three dimensions are held to at this level as well.
    ///
    /// `:render` with no argument reports rather than sets (#283): there are
    /// three levels, so the bare word is better spent saying which one you
    /// are on.
    #[default]
    Basic,
    /// The markers come off the page — except the ones the cursor is inside,
    /// so the cursor is never in text that is not on the screen (所見即所得).
    Full,
}

/// How the editor says, beside the caret, what you have typed (#284).
///
/// **Not a fifth dimension of [`Render`].** `:render` writes the levels of the
/// four things that decide how the *file* is drawn; this one is how the editor
/// talks about *itself*, and a reader who turns the markup off has said
/// nothing about whether the count in front of `d` should be visible. So
/// `:render` never writes it, and `render.is` keeps its four fields.
///
/// The three names are the shared ones. The factory level is `Full`: a mark that has to be looked for is not a mark, and the
/// characters it covers come back with one move of the caret. `Basic` is
/// §5.7's answer — identical to `Off` in the worst case — and stays one word
/// away for anyone who would rather not have prose covered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Hud {
    /// Nothing beside the caret. The status line's right edge still says it —
    /// that is #193's floor, and no level takes it away.
    Off,
    /// A 藥丸 in the nearest margin: gold on the band, one row high, and
    /// **not one character of the manuscript hidden**. Where it lands is
    /// scored against the caret (#269), so it moves as the page fills.
    Basic,
    /// A bordered panel, pinned under the caret, over whatever is there.
    ///
    /// The frame and the covering are one decision, not two: a panel wants a
    /// rectangle that a page of prose does not have, so a frame forces
    /// covering — and once the mark sits on the same paper as the writing,
    /// the frame is the only thing saying which characters are not yours.
    #[default]
    Full,
}

/// **Which kinds of mark the scrollbar carries** (`[editor] scrollbar_marks`,
/// `:view-scrollbar-marks`).
///
/// Out of the box only what a writer has just asked for: the hits of a
/// search, the rows of the last listing, and the selections while there is
/// more than one. The file's changes and the language server's complaints
/// are there for a reader who wants them; on by default they would cover
/// the bar on a draft that is all new lines, or a file a linter has
/// opinions about, and hide the thumb they sit on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScrollbarMarks {
    /// The lines a search found hits on, while its count is shown.
    pub search: bool,
    /// The rows of the last listing that point into this file.
    pub listing: bool,
    /// The lines the selections' heads stand on, while there is more than
    /// one selection.
    pub selections: bool,
    /// The lines `:view-diff` marks as added, changed or cut.
    pub changes: bool,
    /// The language server's errors and warnings.
    pub problems: bool,
}

impl Default for ScrollbarMarks {
    fn default() -> Self {
        ScrollbarMarks {
            search: true,
            listing: true,
            selections: true,
            changes: false,
            problems: false,
        }
    }
}

impl ScrollbarMarks {
    /// The words a kind is written with, in the config and on the command
    /// line, in the order they are listed.
    pub const WORDS: [&'static str; 5] = ["search", "listing", "selections", "changes", "problems"];

    /// None of them.
    pub const NONE: ScrollbarMarks = ScrollbarMarks {
        search: false,
        listing: false,
        selections: false,
        changes: false,
        problems: false,
    };

    /// The kinds a list of words names; a word that is none of them names
    /// nothing.
    pub fn from_words<S: AsRef<str>>(words: &[S]) -> Self {
        let mut marks = Self::NONE;
        for word in words {
            marks.set(word.as_ref(), true);
        }
        marks
    }

    /// Whether the kind `word` names is on; `None` for a word that names
    /// no kind.
    pub fn get(self, word: &str) -> Option<bool> {
        Some(match word {
            "search" => self.search,
            "listing" => self.listing,
            "selections" => self.selections,
            "changes" => self.changes,
            "problems" => self.problems,
            _ => return None,
        })
    }

    /// Turn the kind `word` names on or off.
    pub fn set(&mut self, word: &str, on: bool) {
        match word {
            "search" => self.search = on,
            "listing" => self.listing = on,
            "selections" => self.selections = on,
            "changes" => self.changes = on,
            "problems" => self.problems = on,
            _ => {}
        }
    }

    /// The words of the kinds that are on.
    pub fn words(self) -> Vec<&'static str> {
        Self::WORDS
            .into_iter()
            .filter(|w| self.get(w) == Some(true))
            .collect()
    }
}

/// What `:view-hud` says about a level, whether it was just set or only asked.
fn hud_says(how: Hud) -> String {
    match how {
        Hud::Off => say!("hud.off"),
        Hud::Basic => say!("hud.basic"),
        Hud::Full => say!("hud.full"),
    }
}

impl Hud {
    /// The words the config and `:view-hud` write, in the order a complaint
    /// lists them.
    pub const NAMES: &'static [&'static str] = &["off", "basic", "full"];

    /// A config value (`[editor] hud`).
    pub fn parse(word: &str) -> Option<Hud> {
        match word.trim() {
            "off" => Some(Hud::Off),
            "basic" => Some(Hud::Basic),
            "full" => Some(Hud::Full),
            _ => None,
        }
    }

    /// The name it is written with, on the command line and in a report.
    pub fn tag(self) -> &'static str {
        match self {
            Hud::Off => "off",
            Hud::Basic => "basic",
            Hud::Full => "full",
        }
    }
}

/// One line of a register's contents, for a list to show.
///
/// A yank is often a paragraph and sometimes a chapter; what tells two of them
/// apart is the first line and the size, so that is what is shown.
fn one_line(text: &str) -> String {
    let first: String = text.lines().next().unwrap_or("").chars().take(40).collect();
    let lines = text.lines().count();
    if lines > 1 {
        say!("register.several-lines", first, lines)
    } else {
        first
    }
}

/// How many yanks and deletes the ring remembers.
///
/// Enough to reach back through an afternoon's editing, few enough that the
/// picker is a list you read rather than one you search.
const YANKS: usize = 16;

/// How many places the jump list remembers.
///
/// Bounded because a session of a thousand jumps does not need a thousandth of
/// them, and the oldest is the one nobody comes back to.
const JUMPS: usize = 100;

/// The last answer [`Editor::md_region`] gave, and what it was an answer to.
#[derive(Debug, Clone)]
struct MdCache {
    /// Which buffer (by id), which revision of it, which line the cursor was
    /// on — and which **kind** of region was asked for, because two of them
    /// are walked (#216) and one cache answers both.
    asked: (u64, u64, usize, Bounds),
    region: Option<crate::mdtable::Region>,
}

impl MdCache {
    /// Whether this entry answers `asked` — the same line, or **any other line
    /// of the region it already found** (#320).
    ///
    /// A region is a run of rows, and every line in that run walks out to the
    /// same two ends. Keyed by the line alone, `j` down a 10,000-row table
    /// would miss on every step and re-walk the whole table to find the ends
    /// it had just found: 25.8 ms a keystroke, which at 30 a second is 78% of a
    /// core to hold a key down. A `None` is never reused — it says nothing
    /// about any line but the one asked.
    fn answers(&self, asked: &(u64, u64, usize, Bounds)) -> bool {
        if self.asked == *asked {
            return true;
        }
        let same_document =
            (self.asked.0, self.asked.1, self.asked.3) == (asked.0, asked.1, asked.3);
        same_document && self.region.as_ref().is_some_and(|r| r.holds(asked.2))
    }
}

/// Every `|` table in the file, and which document that was true of.
#[derive(Debug, Clone)]
struct MdTables {
    /// Buffer id and revision — the same key `blocks_through` uses.
    asked: (u64, u64),
    /// `(first, last)` of every table that parses as one, in file order.
    rows: Vec<(usize, usize)>,
}

/// What one table's drawn padding was worked out from (Feature #212).
///
/// Everything the answer depends on, so that a hit is really a hit: which
/// document and which revision of it, which lines the table occupies, and the
/// state that decides what comes *off* the page on the way to the screen —
/// 所見即所得, the readings being laid out, and the cursor and selection,
/// since the construct they are inside is never hidden.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PadKey {
    buffer: u64,
    revision: u64,
    first: usize,
    last: usize,
    /// **Where the caret is, but only when it can change the answer.**
    ///
    /// 所見即所得 puts a run of markup back on the page under the selection,
    /// so what comes off a row — and therefore how wide its cells draw —
    /// moves with the caret. Under `:render basic` it does not: nothing in
    /// [`Editor::hidden_on_line`] asks where the caret is unless
    /// [`Editor::wysiwyg`] is true, which is the whole of the question, since
    /// prose folds nothing.
    ///
    /// Carrying it unconditionally would throw the whole table's padding away
    /// on every `j`, and a padding is a walk down every row of the table: one
    /// flick of a trackpad over a 223-row table takes 8.3 s that way, and
    /// 41 ms asking only when the answer depends on it.
    caret: Option<(usize, usize)>,
    render: Render,
    ruby: Dialects,
    /// What comes off the page depends on how the file is being read, and
    /// `:syntax` changes that without touching a byte of it — without this, a
    /// table drawn with the backticks hidden would stay drawn that way after
    /// `:syntax text` put them back, one cell ragged per hidden character.
    syntax: crate::syntax::Syntax,
    /// **Which punctuation this table is told apart by** (#378). `:table csv`
    /// and its kin change the separator without touching a byte of the file,
    /// and a table squared up on commas is not squared up on tabs.
    wall: crate::mdtable::Wall,
}

impl PadKey {
    /// Whether two keys ask the same table the same way — everything but
    /// **what the caret is doing and which edit this is**.
    ///
    /// Those two are what a keystroke changes, and they change one row of the
    /// table between them: the row that was typed in. A key that matches here
    /// says the rest of the rows are being asked exactly what they were asked
    /// last time, so their answers still stand — see [`PadWork`].
    fn same_shape(&self, other: &PadKey) -> bool {
        self.buffer == other.buffer
            && self.first == other.first
            && self.last == other.last
            && self.render == other.render
            && self.ruby == other.ruby
            && self.syntax == other.syntax
    }
}

/// A table's padding, **and what it was worked out from**.
///
/// The padding itself is one walk down every row, and it is thrown away on
/// every edit because a revision is a revision. But an edit is one row: the
/// other 4,999 rows of a long table are the same text being asked the same
/// question, and re-deriving their answers costs 40 ms of every keystroke
/// (#316). So the inputs are kept beside the output, and a rebuild copies
/// forward every row whose text — and whose place under the caret — has not
/// moved.
struct PadWork {
    /// Each row's text, and the spans the **measure** takes off it.
    rows: Vec<(String, Vec<(usize, usize)>)>,
    /// Where each row's fold marks are drawn.
    marks: Vec<Vec<(usize, usize)>>,
    /// The columns the selection covered on each row when this was worked
    /// out, under 所見即所得 — where the markup came back onto the page.
    /// `None` everywhere else, since nothing then asks.
    cols: Vec<Option<(usize, usize)>>,
    /// What the page draws: the padding on each row.
    runs: Vec<Vec<(usize, String)>>,
    /// The whole table's `(first, last)`, which the measured rows were cut
    /// from — so a hit can ask whether the page still cuts the same ones.
    table: (usize, usize),
}

/// A file being read as a grid.
#[derive(Debug, Clone)]
pub struct TableView {
    /// What the columns are.
    pub schema: crate::table::Schema,
    /// The schema file it came from, so `:table` can say what it is obeying.
    pub from: PathBuf,
    /// Which cell `j` and `k` aim for, so walking down a column stays in it
    /// even across a row whose cells are shorter.
    goal: usize,
    /// **Which layer of the grid the keys are in** — the whole cell, or the
    /// characters inside one. [`Layer`] is the model; this field is the only
    /// place it is stored, and closing the grid takes it with it.
    pub layer: Layer,
    /// What splits one cell from the next.
    pub separator: Separator,
    /// Whether the grid widget has the whole window — `t t` (#283).
    ///
    /// **Orthogonal to the level**, which is why `t q` needs nothing written
    /// down to find its way back: it puts this to `false` and whatever
    /// [`Editor::table_level`] was before the takeover is still there.
    /// Remembering the way back by hand would need clearing correctly at
    /// every exit, or `t q` would walk you into prose.
    ///
    /// [`Editor::table_level`]: crate::editor::Editor::table_level
    pub pane: bool,
    /// Where the table starts and stops.
    pub bounds: Bounds,
    /// How far the mode reaches — this table, or every table in the file.
    pub reach: Reach,
    /// **Where every record of this file starts**, when any of them runs over
    /// more than one line.
    ///
    /// `None` for every table anybody has written so far, and that is the
    /// cheap path: with no quoted line break in the file the *n*th record is
    /// the *n*th line, so nothing has to be counted or looked up.
    ///
    /// Warning: **Boundaries can only be found forwards.** Asking 「does the
    /// line before this one run on?」 and walking back fails: `field_runs_on`
    /// scans one line, so a file with several lines each carrying an unpaired
    /// `"` has every one of them looking unclosed, and a walk back from row 40
    /// can end at row 7, drawing row 7's text in row 40 and making `k` jump
    /// 7 → 1. Scanned from the top there is no such
    /// ambiguity: a record ends where its quotes balance, and the next one
    /// starts on the next line.
    ///
    /// Behind an `Rc` because the renderer asks for it once per drawn row.
    pub record_starts: Option<std::rc::Rc<Vec<usize>>>,
}

/// What splits one cell of a row from the next (#261).
///
/// **The splitter, and nothing else.** Which renderer draws the thing is a
/// separate question, and a type that answered both would leave every test
/// against it unclear about which of the two questions it was asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Separator {
    /// One character between cells: `,` in a CSV, a tab in a TSV, and — when
    /// the third tier of #261 lands — `&` in LaTeX or Typst. Every line of the
    /// file is a row.
    Delimiter(char),
    /// Markdown's own spelling: a `|` on both sides of every cell. **Only** a
    /// line that opens with one is a row, which is what lets a table live in a
    /// chapter without the paragraphs around it becoming cells.
    Pipe,
}

/// How much of a table is drawn (#283).
///
/// One of the four dimensions — `render`, `table`, `ruby`, `indent` — and they
/// all take the same three values, so that a reader who learns one has learnt
/// the others. `:render <level>` assigns this one; `t o` / `t b` / `t f` set
/// it directly, and the next `:render` washes that override away.
///
/// **The law that decides which level a feature belongs to**: `Basic` does not
/// hide, does not fold, and does not replace — it may only *add*, and what it
/// adds is never in the file. `Full` may do all three. That is why the walls
/// are `Full`: drawing the writer's `|` as `┆` is replacing a character.
///
/// The full-window grid is **not** a level. It is [`TableView::pane`], because
/// it is a different question: how much of a table is drawn, and whether it
/// has the screen to itself, are answered separately and `t q` only touches
/// the second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellWidth {
    /// The cap bites: what is past it comes off, and a `>` says so.
    Fold,
    /// Every cell as wide as it is, running off the side of the window.
    Whole,
    /// The cap bites and **the rest is drawn underneath**, inside the cell's
    /// own column — the grid's answer only, since the prose page's rows come
    /// from the shared wrap layer and it has no hanging indent to give.
    Wrap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TableLevel {
    /// 源碼模式 `t o` — the file as it is written. `|` and commas and all,
    /// and `hjkl` are letters: the grid is not there to take them.
    Off,
    /// `t b` — the columns line up because the text itself is padded (#212),
    /// and the table's own keys are available where a table is: `t d` drops a
    /// row, `Tab` steps to the next cell. **Nothing is hidden, folded or
    /// replaced** — every character the writer typed is still on the page, so
    /// a 縱書 chapter with no table in it is drawn exactly as `Off` draws it.
    ///
    /// **`hjkl` are letters here, and there is no second answer.** This level
    /// is a *document* that happens to line its columns up: it keeps a normal
    /// document's navigation and adds the table features that cost it
    /// nothing, visual alignment and `Tab` navigation. So the top-level letter keys
    /// are the page's, the grid's own work is on the `空格 t` menu, and the
    /// two table keys that are worth a keystroke of their own — alignment,
    /// and `Tab` from cell to cell — are the two that cost the page nothing.
    ///
    /// There is no toggle here: a toggle with no mark on the screen is a mode
    /// the reader cannot see. A grid you walk by cell
    /// is [`TableLevel`]'s neighbour `t t`, which is a different model and
    /// says so on the status line.
    ///
    /// **There is no level above this one.** It would only draw the `|` you
    /// typed as the wall `┆` it means — the column ruler is here (#379) and
    /// folding long cells is the `空格 t w` toggle. A grid is what `t t` is
    /// *for*, and a half-grid drawn into prose is the awkward middle: not
    /// faithful to what you typed, and not a table interface either.
    #[default]
    Basic,
}

/// **What the grid itself last put in the register.**
///
/// A run of N cells and an N-column row read the same in the file, and so do
/// N records and a block of cells copied out of a spreadsheet: there is
/// nothing in the text to tell either pair apart. The key that *filled* the
/// register knows, so it says so here, and `Editor::store` clears it — a
/// register filled by anything else cannot then be mistaken for a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Held {
    /// Cells of one record, left to right.
    Cells(Vec<String>),
    /// Whole records, as many as this.
    Records(usize),
}

/// The numbers a `t` or `g` sequence has been given, and how they were joined.
///
/// **`-` is a range, `,` is a list or a pair** (§5.7). One key doing both
/// jobs would make the two readings collide: `t20,20g` is row 20 *and*
/// column 20, two kinds of thing, where `t2-10/` is a span of one kind. So
/// they are different keys, and one sequence is one of them or the
/// other — never both, because nothing has been agreed about what a mixture
/// would mean.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Sequence {
    /// In the order typed, never empty — the one being typed is the last.
    numbers: Vec<usize>,
    /// `None` until a second number has been asked for.
    joint: Option<Joint>,
}

/// What the key between two of a [`Sequence`]'s numbers meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Joint {
    /// `2-10` — the first, the last, and everything between them.
    Span,
    /// `1,5,9` — these and no others; with exactly two of them, a pair.
    List,
}

impl Sequence {
    /// A sequence just begun: one number, still being typed.
    fn started() -> Self {
        Self {
            numbers: vec![0],
            joint: None,
        }
    }

    /// The number being typed — always the last one.
    fn last(&mut self) -> &mut usize {
        self.numbers.last_mut().expect("never empty")
    }

    /// The single number this is, if it is a single number.
    ///
    /// What `a`/`d` close over: `t1a` is one column, and `t2-5a` is not a
    /// sort key at all.
    fn one(&self) -> Option<usize> {
        match self.numbers.as_slice() {
            [n] => Some(*n),
            _ => None,
        }
    }

    /// The two numbers this names, if it names exactly two of them.
    ///
    /// `t20,20g` — row and column, and the comma is what says so.
    fn pair(&self) -> Option<(usize, usize)> {
        match (self.joint, self.numbers.as_slice()) {
            (Some(Joint::List), [a, b]) => Some((*a, *b)),
            _ => None,
        }
    }

    /// The span this names, for the keys that read one — `g2-5d`.
    fn span(&self) -> Option<(usize, usize)> {
        match (self.joint, self.numbers.as_slice()) {
            (None, [n]) => Some((*n, *n)),
            (Some(Joint::Span), [a, b]) => Some((*a, *b)),
            _ => None,
        }
    }

    /// Every column this names, 1-based and in the reader's order.
    ///
    /// The one reading both joints answer: `t3/` is one column, `t2-10/` is
    /// nine, `t1,5,9s` is three.
    fn columns(&self) -> Vec<usize> {
        match (self.joint, self.numbers.as_slice()) {
            (Some(Joint::Span), [a, b]) => {
                let (a, b) = (a.min(b), a.max(b));
                (*a..=*b).collect()
            }
            _ => self.numbers.clone(),
        }
    }

    /// What has been typed, read back for the HUD — `2-10`, `1,5,9`, `20`.
    fn spelled(&self) -> String {
        let joint = match self.joint {
            Some(Joint::Span) => "-",
            _ => ",",
        };
        // A number still at zero because only the joint has been typed is not
        // written out: `t2-` reads as `t2-`, not as `t2-0`.
        let mut out = String::new();
        for (at, n) in self.numbers.iter().enumerate() {
            if at > 0 {
                out.push_str(joint);
                if *n == 0 && at + 1 == self.numbers.len() {
                    break;
                }
            }
            out.push_str(&n.to_string());
        }
        out
    }
}

/// **Which of helix's moves put their landing in the middle** (helix-term's
/// `commands.rs`, read and measured in hx 25.07.1). Every other
/// move that leaves the page scrolls only as far as scrolloff asks
/// (`ensure_cursor_in_view`): `gg`, `G`, `ge`, `:N`, `30j`. vim's page has its
/// own rule ([`Editor::vim_landing_row`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Centring {
    /// In the middle when it landed off the page (`ensure_cursor_in_view_center`):
    /// a search hit, `n` `N`, `C-o` `C-i`, the jump list picker; and yumete's
    /// own ways to a place (`gf` on `file:12`, the outline, the search panel).
    OffPage,
    /// In the middle wherever it landed, while the cursor stays at this
    /// character (`align_view(.., Align::Center)`): `gd` `gD` `gy` `gi`, and
    /// whatever else yumete's `gd` follows; a picker's place.
    At(usize),
}

/// **Where a cursor that left the page is, for vim's page to follow it**
/// ([`Editor::vim_landing_row`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Landing {
    /// This many rows above the page's top row.
    Above(usize),
    /// This many rows below the page's top row (the height or more), or
    /// `None` when further than the page counted.
    Below(Option<usize>),
}

/// **`z` 那一層把光標放在哪一行**（`zz`/`zt`/`zb`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aim {
    /// `zt` — 頂上那一行。
    Top,
    /// `zz` — 中間。校對時按得最多的一個。
    Middle,
    /// `zb` — 底下那一行。
    Bottom,
    /// `zj`／`zk` — **光標這一行坐在第幾個屏幕行上**。
    ///
    /// 滾視窗和挪光標是同一件事的兩面：視窗往下滾一行，光標的文字没動，於是它
    /// 在屏幕上**往上**坐了一行。helix 的 `scroll_up`／`scroll_down` 就是這麼
    /// 定義的，所以這裏不必另開一個「視窗位置」的概念——那一個在渲染層，核心
    /// 改不動（§5.98 記着為什麼）。
    Row(usize),
}

/// **Which way a key moves the view sideways** (with wrapping off).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sideways {
    /// `n` columns right (`zl`), or left when negative (`zh`).
    Shift(isize),
    /// The cursor's column at the left edge (vim's `zs`).
    CursorAtLeft,
    /// The cursor's column at the right edge (vim's `ze`).
    CursorAtRight,
    /// The cursor's column in the middle (helix's `zm`).
    Center,
}

/// Where the table starts and stops (#261).
///
/// **The rule, not the answer.** The lines are walked from the cursor every
/// time they are wanted — a document is edited while the table is open, so a
/// stored pair of line numbers is wrong one keystroke later.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bounds {
    /// The first line to the last. A schema, or a name like `.csv`, is a person
    /// saying「this whole file is one table」, and naming that boundary as a
    /// value, rather than leaving it as the *absence* of `md_region()`, is
    /// what lets a CSV and a `|` table share a code path.
    WholeFile,
    /// Walked out from the cursor by [`crate::mdtable::region`]: up and down
    /// while the line is still a `|` row, and never into a fenced block.
    Md,
    /// A run of delimited lines **recognised where it stands** (#216).
    ///
    /// A 碼表 pasted into a chapter, a `dict.yaml` whose table begins under a
    /// `---` preamble, a LaTeX `tabular`: the file is not a table and never
    /// becomes one, but these few lines of it are. Walked out from the cursor
    /// the same way `Md` is — up and down while the line still holds the
    /// separator — and stopping at a blank line, which is *a* boundary and not
    /// the boundary, because a table often sits directly under its heading.
    ///
    /// **Recognised, not converted.** `:table-pipe` rewrites a block so that
    /// the file says what it is on every one of its own lines; this is the
    /// other answer, for the block that must stay byte for byte as it is.
    Block,
}

/// How far a table mode reaches (#275).
///
/// **The rule**, and the reason it is safe:
///
/// 有明確表格語法定義的文檔（csv tsv markdown），在文件任何位置按 `ti` `tt`
/// 都能進入表格視圖，對這個文件中所有的表格都生效。没有確切表格語法的文件，
/// 比如 txt、用空格制表符隔開的 yaml，只在制表符上按 `ti` `tt` 把這一段變成
/// 表格模式，離開表格立刻回到 prose 狀態。
///
/// A file whose syntax *says*「table」can be turned on with confidence. A file
/// where the editor is **guessing** from a run of tab characters should never
/// leave that guess standing on the screen after the reader has walked away
/// from it.
///
/// This is not [`Bounds`]. `Bounds` says which lines *this* table occupies —
/// asked freshly every time, because the document is being edited. `Reach`
/// says whether the mode survives the cursor walking out of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// The mode belongs to **the file**. Every table in it is read as a table,
    /// and walking into the prose between two of them leaves both drawn.
    File,
    /// The mode belongs to **this block**. Walk out of it and the file is prose
    /// again; to see it as a table once more, press again.
    Cursor,
}

impl TableView {
    /// Whether it is drawn as part of the document it sits in.
    pub fn in_prose(&self) -> bool {
        !self.pane
    }

    /// Whether this table takes the whole pane — the grid widget's own case.
    pub fn takes_the_pane(&self) -> bool {
        self.pane
    }

    /// Whether the mode belongs to the file rather than to one block (#275).
    pub fn is_file_wide(&self) -> bool {
        self.reach == Reach::File
    }

    /// Where the cells of one line are — what an edit takes.
    pub fn cells(&self, line: &str) -> Vec<(usize, usize)> {
        match self.separator {
            Separator::Pipe => crate::mdtable::cells(line),
            Separator::Delimiter(d) => crate::table::cells(line, d),
        }
    }

    /// Where the **boxes** of one line are — what a reader sees as one cell.
    ///
    /// The two differ only for a `|` table, where the spaces around the content
    /// are the column's own width. See [`Editor::row_cell_boxes`].
    pub fn boxes(&self, line: &str) -> Vec<(usize, usize)> {
        match self.separator {
            Separator::Pipe => crate::mdtable::boxes(line),
            Separator::Delimiter(d) => crate::table::cells(line, d),
        }
    }
}

/// The depth of a Chinese chapter heading, if this line is one.
///
/// 「第三章」, 「第四百一十二卷」, 「楔子」, 「後記」 — how a manuscript with no
/// markup says where a chapter begins, and the only thing `:toc` can go on in a
/// `.txt`. Deliberately narrow: a *short* line that begins with 第 and a number
/// and a chapter word, or that is one of a dozen names a book uses for its
/// front and back matter. A line of prose that happens to open with 第一章的
/// 那天 is 20 characters into a sentence and is not caught by this.
///
/// A book that numbers its chapters and writes no 章 at all is read by
/// [`bare_numbered_heading`] instead.
fn chapter_heading(line: &str) -> Option<Heading> {
    const NAMED: &[&str] = &[
        "序", "序章", "序言", "自序", "前言", "引子", "楔子", "小引", "凡例", "尾聲", "尾声",
        "終章", "终章", "後記", "后记", "跋", "附錄", "附录", "番外", "外傳", "外传", "目錄",
        "目录",
    ];
    let text = line.trim();
    let chars: Vec<char> = text.chars().collect();
    // A heading is a line by itself, and a short one. The longest real chapter
    // title in the corpora this was written against is well under this.
    if chars.is_empty() || chars.len() > 40 {
        return None;
    }
    // 序、楔子、後記: no number, so the whole line has to be the name.
    if NAMED.contains(&text) {
        return Some(Heading {
            depth: 2,
            key: text.to_string(),
            numbered: false,
        });
    }
    // A 卷 holds 章 the way a part holds chapters, so it sits above them.
    let depth = |unit: char| match unit {
        '卷' | '部' | '篇' | '集' => Some(1),
        '章' | '回' | '節' | '节' | '折' | '幕' | '話' | '话' => Some(2),
        _ => None,
    };
    let run = |from: usize| {
        chars[from..]
            .iter()
            .take_while(|c| DIGITS.contains(**c))
            .count()
    };
    // **Both spellings.** 第三章 and 第一卷 put the number between 第 and the
    // unit; 卷002 and 卷二十 put the unit first and drop 第 — which is how
    // 資治通鑑 writes all 294 of its 卷, and the book this feature was written
    // for. A unit with no number after it is prose: 「話說天下大勢」 opens 三國
    // 演義 and is not a chapter heading.
    let (unit, after, number) = match chars[0] {
        '第' => {
            let digits = run(1);
            if digits == 0 {
                return None;
            }
            let number: String = chars[1..1 + digits].iter().collect();
            (*chars.get(1 + digits)?, 2 + digits, number)
        }
        first if depth(first).is_some() => {
            let digits = run(1);
            if digits == 0 {
                return None;
            }
            let number: String = chars[1..1 + digits].iter().collect();
            (first, 1 + digits, number)
        }
        _ => return None,
    };
    // What comes after the unit is the title, and it has to be separated from
    // it — 第三章 or 第三章　風雪, but not 第三章魚 (which is prose).
    match chars.get(after) {
        None => {}
        Some(c) if c.is_whitespace() || matches!(c, '、' | '：' | ':' | '.' | '·' | '，') => {}
        Some(_) => return None,
    }
    // **The number, not the line**, so a book that writes the same chapter twice
    // running — 「第一卷　周紀一」 and then 「巻一 ◄ 資治通鑑」 at its end — is
    // one chapter in the outline. 巻 and 卷 are the same 卷.
    let same = |c: char| match c {
        '巻' => '卷',
        '节' => '節',
        '话' => '話',
        other => other,
    };
    depth(unit).map(|d| Heading {
        depth: d,
        key: format!("{}{}", same(unit), number),
        numbered: true,
    })
}

/// What a line of a manuscript says it is, when the manuscript has no markup.
struct Heading {
    /// 1 for a 卷, 2 for a 章 — how deep the row sits in the outline.
    depth: usize,
    /// **The number, not the line**, so that a chapter written twice running is
    /// one chapter. For 序 and 後記, which have no number, the name itself.
    key: String,
    /// 第三章 and 卷002 are numbered; 序 and 後記 are the front and back matter,
    /// and a book made of nothing but those has no chapters found yet.
    numbered: bool,
}

/// The characters a chapter number is written with, in any of the spellings.
const DIGITS: &str = "一二三四五六七八九十百千萬万零〇兩两0123456789０１２３４５６７８９";

/// The line with the navigation bar a web export printed around it.
///
/// 三國演義 writes every one of its 120 回 as 「◀上一回 第二回　張翼德怒鞭督郵
/// 　何國舅謀誅宦豎 下一回▶」 — the heading is in there, wearing the arrows the
/// web page walked on. 資治通鑑 wears a different pair and wears them on one
/// side: 「第一卷　周紀一 ► 卷二」.
///
/// **An arrow ends the title, and so does the word carrying it.** The frame is
/// half-width-space-separated tokens (a Chinese title's own spaces are 全角),
/// so 「下一回▶」 comes off whole and 「張翼德怒鞭督郵」 stays. A line with no
/// frame comes back as it went in.
fn without_navigation(line: &str) -> &str {
    const ARROWS: [char; 4] = ['◀', '▶', '◄', '►'];
    const ENDS: [&str; 4] = ["全書始", "全书始", "全書終", "全书终"];
    let navigation = |token: &str| token.contains(ARROWS) || ENDS.contains(&token);
    // The head — 「◀上一回 」, 「全書始 」 — comes off a word at a time.
    let mut text = line.trim();
    while let Some((first, rest)) = text.split_once(' ') {
        if !navigation(first) {
            break;
        }
        text = rest.trim_start();
    }
    // …and the tail, with the next chapter's name behind it, is cut off.
    let mut end = text.len();
    let mut at = 0;
    for token in text.split(' ') {
        if navigation(token) {
            end = at;
            break;
        }
        at += token.len() + 1;
    }
    text[..end].trim_end()
}

/// 「一 青衫磊落險峰行」 — a chapter that is a number and a title and nothing
/// else, which is how 天龍八部 writes all fifty of its chapters.
///
/// Returns the number, because one line like this on its own means nothing: a
/// year, a footnote marker and a list item all read the same. What makes it a
/// chapter is that the book counts **1, 2, 3 from the top**, and only the
/// caller can see that. So this is deliberately loose about the line and exact
/// about the number.
fn bare_numbered_heading(line: &str) -> Option<u32> {
    let text = line.trim();
    let chars: Vec<char> = text.chars().collect();
    // Same bar as a 第三章 heading: a heading is a short line by itself.
    if chars.len() > 24 {
        return None;
    }
    let digits = chars.iter().take_while(|c| DIGITS.contains(**c)).count();
    if digits == 0 {
        return None;
    }
    // The number and the title are two things, so something separates them —
    // 「一九九四年一月」 is one thing and is not a chapter.
    if !matches!(chars.get(digits), Some(c) if c.is_whitespace()) {
        return None;
    }
    // And a title is a name, not a sentence.
    let title: String = chars[digits + 1..].iter().collect();
    let title = title.trim();
    if title.chars().count() < 2 {
        return None;
    }
    if title
        .chars()
        .any(|c| "。，、；：！？「」『』（）〈〉《》.,!?".contains(c))
    {
        return None;
    }
    chinese_number(&chars[..digits].iter().collect::<String>())
}

/// 「五十」 → 50, 「一百二十」 → 120, 「38」 → 38.
///
/// Chapter numbers and nothing else: up to a 千, no 萬, no 零 in the middle
/// (「一百〇八」 is written 一百零八 and both read the same here). Anything it
/// cannot read is not a number it is willing to count chapters by.
fn chinese_number(text: &str) -> Option<u32> {
    if let Ok(n) = text.parse::<u32>() {
        return Some(n);
    }
    const ONES: &str = "〇一二三四五六七八九";
    let mut total = 0u32;
    let mut part = 0u32;
    let mut said_a_digit = false;
    for c in text.chars() {
        if let Some(d) = ONES.chars().position(|o| o == c) {
            part = d as u32;
            said_a_digit = true;
            continue;
        }
        let unit = match c {
            '十' => 10,
            '百' => 100,
            '千' => 1000,
            '零' => continue,
            // 兩 and 萬 and the full-width digits: not in a chapter number
            // this is willing to guess at.
            _ => return None,
        };
        // 十一 is eleven — a unit with nothing in front of it is one of it.
        total += if said_a_digit { part } else { 1 } * unit;
        part = 0;
        said_a_digit = false;
    }
    Some(total + part)
}

/// Where a picture goes when nobody said where (#189).
///
/// **Not beside the manuscript.** A picture is made to be sent to somebody and
/// then forgotten about; a chapter folder that fills up with them is a folder
/// the writer has to tidy. The downloads folder is where the rest of the
/// machine already puts things of that kind, and every status line names the
/// full path, so 「它到哪去了」 is answered before it is asked.
///
/// `XDG_DOWNLOAD_DIR` first, because a Linux desktop that has been told the
/// folder is called something else has been told in that one place. Then
/// `~/Downloads` if it is really there — and if it is not, home rather than a
/// folder invented in somebody's home directory, because a picture in the
/// wrong place can be moved and a folder that appeared by itself cannot be
/// explained. Failing even that, wherever the editor was started.
fn downloads_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("XDG_DOWNLOAD_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    let home = std::env::var("HOME")
        .ok()
        .filter(|h| !h.is_empty())
        .or_else(|| std::env::var("USERPROFILE").ok().filter(|h| !h.is_empty()));
    if let Some(home) = home {
        let home = PathBuf::from(home);
        let downloads = home.join("Downloads");
        if downloads.is_dir() {
            return downloads;
        }
        if home.is_dir() {
            return home;
        }
    }
    PathBuf::from(".")
}

/// **Which folder counts as the project** — the root every listing is
/// rooted at.
///
/// Up for a `.yumete` first — that is where a project already keeps its
/// config, its `words.txt` and its `tables/` — then for the nearest `.git`,
/// `.jj` or `.svn` (helix's version-control markers, with `.yumete` still
/// first), and it settles for the folder itself. Only a session with no named
/// file left in it falls back to `here`.
///
/// Warning: **Every path is resolved against `here` first.** A file opened as
/// `一.md` has a relative path and its `parent()` is the **empty** path;
/// skipped, a book opened by a bare name would never climb to its `.yumete`
/// and every listing would root itself in whatever directory the terminal
/// was standing in — quietly, since the answer is a real folder and a
/// plausible one.
///
/// A free function taking `here` rather than a method reading the process's
/// working directory, because that is the only way to test it: the other way
/// is to **move** the process, and every test running beside it would see.
///
/// Warning: **從工作路徑往上走，不看打開了哪幾個檔**（照 helix 的
/// `find_workspace`）。按緩衝區算的話，`gd` 跳進 rustup 的源碼之後「項目」整個
/// 跟着跑——選擇器、`:grep`、詞表、百科各自在不同的時刻算，答案還互相對不上。
/// 所以它是**工作路徑的函數**：`gd` 跳走它不
/// 動（工作路徑没動），`:cd` 一改它跟着改。
/// `book_root` for callers outside this crate — `main.rs` keys the session
/// by the project, and it has to answer the same question the editor will.
pub fn book_root_of(here: &Path) -> PathBuf {
    book_root(here)
}

pub(crate) fn book_root(here: &Path) -> PathBuf {
    let marked = |marks: &[&str]| {
        here.ancestors()
            .find(|d| marks.iter().any(|m| d.join(m).exists()))
            .map(Path::to_path_buf)
    };
    marked(&[".yumete", ".yumete.toml"])
        .or_else(|| marked(&[".git", ".jj", ".svn"]))
        .unwrap_or_else(|| here.to_path_buf())
}

/// Call `f` for every readable file under `root`, in path order, counting the
/// ones stepped over for being too big.
///
/// Skips what a manuscript directory holds but a writer never searches: hidden
/// directories (`.git`, `.yumete`), build output, files too big to be prose —
/// **and whatever the ignore files say** (#362). Symlinked directories are not
/// followed, so a loop cannot hang the editor.
///
/// **No skip list written out here**: three names (`.`-anything, `target`,
/// `node_modules`) do not read the `.gitignore` lying in the same directory,
/// so in a repository `:grep` would search the source tree along with the
/// book, and each new offender would need another name in the list.
/// [`ignore`] is ripgrep's own walker and answers the
/// question properly; `require_git(false)` because a manuscript folder is as
/// likely to have a `.gitignore` and no `.git` as the other way round.
///
/// **一趟走最多看幾個檔。**
///
/// 「位置」那一格是自由文本，隨手打一個 `/` 進去，没有上限的話編輯器就去遍歷整塊
/// 磁盤——没有進度、按不了取消，只能 `kill -9`。一本書幾百個
/// 檔，一個項目幾千個；到了這個數還没走完，走的就不是一本書了。
pub(crate) const WALK_CEILING: usize = 20_000;

/// **哪些文件算在裏面** —— 搜索面板底下那三格。
///
/// Warning: **只對走磁碟的範圍有效。** 本文件與緩衝區不經過 `walk`。
#[derive(Debug, Clone, Default)]
pub struct Sieve {
    /// 連隱藏文件（點開頭的那些）一起走。出廠關着。
    ///
    /// Warning: **這一格只管隱藏，不管忽略**：隱藏和忽略分開。一格撥五道閘的話，一個
    /// 想搜 `.gitignore` 裏那幾個目錄的人，要去撥一個名叫「隱藏」的開關。
    pub hidden: bool,
    /// 連 `.gitignore`、`.ignore` 裏的一起走，`target/` 與 `node_modules/` 也進。
    /// 出廠關着。
    pub ignored: bool,
    /// 只走這幾條 glob 配得上的，逗號隔開。空着就是不挑。
    pub include: String,
    /// 這幾條 glob 配得上的不走。
    pub exclude: String,
    /// **没有畫面要護的那一趟，一道閘都不加**。
    ///
    /// 編輯器裏那幾道闸（`WALK_CEILING` 那一族）護的是**畫面那條
    /// 線程**：走查跑在它上面，不封頂就是凍住。`ye --grep` 没有畫面——它慢一點只
    /// 是慢一點，而「悄悄少看了一半還說找完了」是另一回事——rg 印全部，不跳過大檔，
    /// 也不提早停。
    ///
    /// Warning: **面板那一趟也撥這一格**（§5.93）。它跑在旁邊的線程上，上面那條理由
    /// 對它不成立——掛着的話，搜一個詞命令行找到四處、進編輯器只剩一兩處，差的就是
    /// 那三到五秒。
    pub uncapped: bool,
}

impl Sieve {
    /// 兩格 glob 都寫對了嗎 —— 寫錯了呼叫方要說出來。
    pub(crate) fn is_sound(&self, root: &Path) -> bool {
        self.overrides(root).is_some()
    }

    /// **這一個檔過得了篩子嗎** —— 給走查之外的那一處用。
    ///
    /// Warning: **正在編輯的那一份是從內存掃的，不走 [`walk_prose`]**，所以篩子篩不到
    /// 它，要這一支：不然打開着 `a.md`、包含那一格寫 `*.txt`，那一
    /// 份的命中照樣出現在名單上，而框上寫着「只搜 .txt」。
    ///
    /// 寫錯的 glob 當成「什麼都不篩」——那一趟自有它的報錯那條路。
    pub(crate) fn lets_through(&self, root: &Path, path: &Path) -> bool {
        let Some(overrides) = self.overrides(root) else {
            return true;
        };
        if overrides.is_empty() {
            return true;
        }
        !overrides.matched(path, false).is_ignore()
    }

    /// 兩格 glob 做成一份 [`ignore::overrides::Override`]。
    ///
    /// Warning: **`ignore` 的 override 走的是 gitignore 的語義**，所以 `*.py` 配任何
    /// 深度的 `.py`，而 `docs/*.py` 釘在根上——和 VS Code 的「包含文件」框同形。
    /// 帶 `!` 的那幾條是排除，正是這個機制本來的用法。
    ///
    /// `None` 是「有一條寫錯了」，呼叫方要說出來，不許悄悄當成没寫。
    fn overrides(&self, root: &Path) -> Option<ignore::overrides::Override> {
        if self.include.trim().is_empty() && self.exclude.trim().is_empty() {
            return Some(ignore::overrides::Override::empty());
        }
        let mut build = ignore::overrides::OverrideBuilder::new(root);
        for one in globs(&self.include) {
            build.add(one).ok()?;
        }
        for one in globs(&self.exclude) {
            build.add(&format!("!{one}")).ok()?;
        }
        build.build().ok()
    }
}

/// **The globs in one include/exclude field**: split on the commas that are not
/// inside `{…}`, as VS Code's `splitGlobAware` does.
///
/// A plain `split(',')` would cut `*.{md,txt}` into `*.{md` and `txt}`,
/// neither of which parses, and report the whole search as written wrong.
pub(crate) fn globs(field: &str) -> impl Iterator<Item = &str> {
    let mut depth = 0usize;
    let mut start = 0;
    let mut cut = Vec::new();
    for (at, c) in field.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                cut.push(&field[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    cut.push(&field[start..]);
    cut.into_iter().map(str::trim).filter(|s| !s.is_empty())
}

/// **走過多少個條目就不往下走了** —— 二進制檔不算進 [`WALK_CEILING`]，可它們自己
/// 也要有個底。
///
/// 量出來的：`-uu` 走 yumete 這個倉是 51,673 個檔，其中 44,503 個是二進制（86%），
/// 文本只有 7,170。只數文本的話這一趟根本碰不到兩萬——可一塊兩百萬個檔的盤就算全
/// 是二進制，光探頭也要四十秒，所以走查本身也要攔。
pub(crate) const VISIT_CEILING: usize = 200_000;

/// **到了地板之後還肯多走多久**。
///
/// 一毫秒就走完那個數的話，可以多走——所以上面那兩個數是**地板不是天花板**：不管多慢都至少走這麼多，走完了看錶，還不到這個數就接
/// 着走。
///
/// Warning: **只有 [`walk_prose`] 肯等**。挑選器與 `[[` 補全走的是
/// 同一支 [`walk_inner`]，可它們在按鍵上同步跑、中間没有「正在找…」那一幀，到了
/// 地板就該停。
///
/// Warning: **代價是同一次搜索兩次跑可能給出不同的數目**（盤忙的時候少走幾個）。它只
/// 在本來就要被截斷的那種樹上發生——正常項目連地板都碰不到。
pub(crate) const WALK_GRACE: std::time::Duration = std::time::Duration::from_secs(3);

/// **走到這裏無論如何都停**：滿三秒算，五秒硬停。
///
/// 没有這一道的話最壞情況是「走完地板要多久」，而那是盤說了算的：這台機器上量過，
/// 二十萬個條目要 5.3 秒，兩萬個文本檔要 2.5 秒（暖盤；`-uu` 走 yumete 這個倉是
/// 51,673 個條目、1.37 秒，約三萬七千條目一秒，其中 86% 是二進制、只探 1 KB）。
/// 換一塊慢盤或者一個網絡掛載，同樣的地板可以凍住幾十秒——而這一趟是同步跑完的，
/// 按不了取消。
///
/// Warning: **所以上面那兩個數不是真的「地板」**：這一條
/// 不管有没有碰到地板都會停，慢盤上走不滿兩萬個檔就被切斷是正常的。而且真正的
/// 上界是「這個數**加上**再處理一個條目的時間」——錶只在 `flatten()` 交出一個條
/// 目的時候讀，卡死在 `readdir` 上的掛載誰也攔不住。
pub(crate) const WALK_DEADLINE: std::time::Duration = std::time::Duration::from_secs(5);

/// **走到這裏就停**——地板、寬限、硬停三條合成一句話。
///
/// Warning: **單獨一支是為了測得了它**。那三個常量是真實世界的數（兩萬個
/// 檔、二十萬個條目、三秒五秒），測試裏造不出那麼大一棵樹；而這一支是純函數，餵
/// 什麼數都行。走查那一半靠真機實測，判斷這一半靠這裏。
///
/// Warning: **只有搜索那一趟肯為了多走幾個檔多等三秒**。那個寬限是給
/// [`walk_prose`] 的；寫在共用的走查裏的話，挑選器和 `[[` 補全也繼承了——而那兩個
/// 是**按鍵上同步跑的**，中間没有「正在找…」那一幀，而且
/// 它們自己有走查的地板護着（`WALK_CEILING` 兩萬條）。量出來的（`$HOME`，同一個進程同一
/// 棵樹）：到地板就停是 `seen=20000 138ms`，等滿三秒是 `seen=323177 3.00s`。
///
/// Warning: **管道那一邊一條都不認**。那三道閘護的是畫面；
/// `ye --grep` 没有畫面，而「悄悄少看了一半」在那裏是一個錯的答案。連那五秒硬停
/// 也不認——它是「卡死不如交一半」的保險絲，而管道裏卡着的只是一個命令行程序，
/// Ctrl-C 就是了。
pub(crate) fn walk_is_done(
    seen: usize,
    visited: usize,
    spent: std::time::Duration,
    prose_only: bool,
    uncapped: bool,
) -> bool {
    if uncapped {
        return false;
    }
    if spent >= WALK_DEADLINE {
        return true;
    }
    let floored = seen >= WALK_CEILING || visited >= VISIT_CEILING;
    floored && (!prose_only || spent >= WALK_GRACE)
}

/// **走查走到哪一個檔了** —— 畫面讀，走查寫。
///
/// 一個共用的格子，不是一條通道。走一個檔發一則消息，在那個資料夾裏就是二十三萬
/// 則；而要答的問題只有「**此刻**在看誰」，所以舊的一則永遠没人要。寫是每個檔一
/// 次（比讀那個檔便宜得多），讀是畫面自己按它的節拍來，没人看的時候一文不花。
///
/// 量過的：`-uu` 開着的那個資料夾是 **239,125 個檔、38 GB**，命令行同一個詞頭
/// 30 秒一行都不印——走查没壞，是它不吭聲（§5.101）。
#[derive(Default)]
pub struct Progress {
    looked: std::sync::atomic::AtomicUsize,
    at: std::sync::Mutex<String>,
}

impl Progress {
    /// 走查每看一個檔叫一次。
    pub(crate) fn looking_at(&self, shown: &Path) {
        self.looked
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut held) = self.at.lock() {
            held.clear();
            held.push_str(&shown.display().to_string());
        }
    }

    /// 從頭數起。
    pub(crate) fn start_again(&self) {
        self.looked.store(0, std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut held) = self.at.lock() {
            held.clear();
        }
    }

    /// 看過幾個檔了。
    pub fn looked(&self) -> usize {
        self.looked.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// 此刻在看哪一個——還没開始走就是空的。
    pub fn at(&self) -> String {
        self.at.lock().map(|held| held.clone()).unwrap_or_default()
    }
}

/// 一趟走查交代了什麼。
#[derive(Debug, Default, Clone)]
pub(crate) struct Walked {
    /// **没走完就停了** —— 交出來的那張單子是半截的，呼叫方有義務說出來。
    pub cut: bool,
    /// **跳過了一個檔：它就是這一趟的輸出要去的地方**（見 [`is_our_own_output`]）。
    /// 名字留着，因為呼叫方要說出跳了哪一個——漏掉一個檔而不出聲是 `Walked`
    /// 自己的註釋禁止的事。
    pub own_output: Option<String>,
}

pub(crate) fn walk(root: &Path, f: &mut impl FnMut(&Path)) {
    walk_inner(root, &Sieve::default(), false, None, f);
}

/// [`walk`]，但篩子由呼叫方說——`ye --files` 的 `--hidden`/`--glob=`/`--exclude=`
/// 就是靠它。
pub(crate) fn walk_with(root: &Path, sieve: &Sieve, f: &mut impl FnMut(&Path)) -> Walked {
    walk_inner(root, sieve, false, None, f)
}

/// **One directory, not a tree** — what the explorer (`␣e`) lists.
///
/// The directories first and then the files, each in path order, each name on
/// its own without the root in front of it.
///
/// Warning: **the same rules as `␣f`, by construction.** It is the same
/// `WalkBuilder` with `max_depth(1)`, so hidden files, `.gitignore`, the
/// `target`/`node_modules` floor and the glob switches all answer the same
/// here as they do for the picker and for `ye --files`. Listing a directory
/// by hand with `read_dir` would have been four lines shorter and would have
/// shown a `target/` that `␣f` refuses to walk into.
pub(crate) fn list_one_level(root: &Path, sieve: &Sieve) -> (Vec<String>, Vec<String>) {
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    let Some(overrides) = sieve.overrides(root) else {
        return (dirs, files);
    };
    let walker = ignore::WalkBuilder::new(root)
        .overrides(overrides)
        .hidden(!sieve.hidden)
        .ignore(!sieve.ignored)
        .git_ignore(!sieve.ignored)
        .git_global(!sieve.ignored)
        .git_exclude(!sieve.ignored)
        .follow_links(false)
        .sort_by_file_path(|a, b| a.cmp(b))
        .require_git(false)
        .max_depth(Some(1))
        .filter_entry({
            let floor = !sieve.ignored;
            move |entry| {
                !floor
                    || !entry.file_type().is_some_and(|t| t.is_dir())
                    || !matches!(
                        &*entry.file_name().to_string_lossy(),
                        "target" | "node_modules"
                    )
            }
        })
        .build();
    for entry in walker.flatten() {
        // Depth 0 is the directory being listed.
        if entry.depth() == 0 {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        match entry.file_type().is_some_and(|t| t.is_dir()) {
            true => dirs.push(name),
            false => files.push(name),
        }
    }
    (dirs, files)
}

/// [`walk_with`], **but it can be told to stop** — the picker's walk runs beside
/// the key thread and has to end when the panel does.
///
/// Warning: **這是取消，不是封頂。** 挑選器那一趟撥的是 `Sieve::uncapped`（名單没有
/// 上限，見 `open_file_picker_in`），所以唯一停得下它的就是這一格——面板一關就撥
/// 上去，下一個條目上它自己收攤。没有這一格，一個 `/` 上開一次挑選器會留下一條
/// 遍歷整塊磁盤的線程。
pub(crate) fn walk_until_told(
    root: &Path,
    sieve: &Sieve,
    stop: &std::sync::atomic::AtomicBool,
    f: &mut impl FnMut(&Path),
) -> Walked {
    walk_inner(root, sieve, false, Some(stop), f)
}

/// [`walk`] for **prose**: a file whose first kilobyte holds a NUL is not
/// something this editor searches, and it does not count towards the ceiling.
///
/// Warning: **The picker does not use this one.** Opening a `.png` from `空格 f` is a
/// reasonable thing to do; searching inside it is not.
///
/// 判準照抄 helix：`BinaryDetection::quit(b'\x00')`
/// （`global_search`，符號搜索那一支 `syntax_workspace_symbol_picker` 同樣一行）。
/// 没有這一道，開着「搜索隱藏和忽略」搜 yumete 自己的倉要**從盤上讀 5.26 GB 的
/// `.o` 與 `.rlib` 進內存，再一個個因為不是 UTF-8 丟掉**；探頭 1 KB 只要 44 MB。
pub(crate) fn walk_prose(root: &Path, sieve: &Sieve, f: &mut impl FnMut(&Path)) -> Walked {
    walk_inner(root, sieve, true, None, f)
}

/// 頭 1 KB 裏有没有 NUL —— 讀不開的也當二進制，反正搜不了。
pub(crate) fn looks_binary(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut file) = std::fs::File::open(path) else {
        return true;
    };
    let mut head = [0u8; 1024];
    // Warning: **`read` 可以短讀，也可以回 `Interrupted`**。兩個都不是「這是二進制」：
    // 短讀會讓第 900 個字節上的 NUL 看不見（網絡文件系統上合法），而把 `Interrupted`
    // 當成二進制，那個檔就從搜索裏消失了，連 `skipped` 都不算。
    let mut got = 0usize;
    while got < head.len() {
        match file.read(&mut head[got..]) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return true,
        }
    }
    head[..got].contains(&0)
}

/// [`walk`] with the panel's three cells applied.
///
/// `Sieve::overrides` returning `None` means a glob the reader mistyped; the
/// walk then does nothing at all rather than quietly walking everything —
/// an answer gathered under a filter that was thrown away is the wrong answer
/// told confidently.
fn walk_inner(
    root: &Path,
    sieve: &Sieve,
    prose_only: bool,
    stop: Option<&std::sync::atomic::AtomicBool>,
    f: &mut impl FnMut(&Path),
) -> Walked {
    let mut walked = Walked::default();
    let Some(overrides) = sieve.overrides(root) else {
        return walked;
    };
    let started = std::time::Instant::now();
    let walker = ignore::WalkBuilder::new(root)
        .overrides(overrides)
        // Warning: **忽略那一半是四道閘。** `ignore` 把它拆成了 `.ignore`、
        // `.gitignore`、全局 git 排除、`.git/info/exclude` 四項——只開頭一項，
        // `target/` 照樣搜不到，而開關上寫着「忽略」。隱藏那一半只有一道。
        .hidden(!sieve.hidden)
        .ignore(!sieve.ignored)
        .git_ignore(!sieve.ignored)
        .git_global(!sieve.ignored)
        .git_exclude(!sieve.ignored)
        .follow_links(false)
        // In path order, so a listing of a novel's chapters comes back in
        // chapter order rather than in whatever order the file system holds
        // them. Also what makes the walk single-threaded and reproducible.
        .sort_by_file_path(|a, b| a.cmp(b))
        .require_git(false)
        // The floor under the ignore files, not a list to keep adding to: a
        // folder with no `.gitignore` at all still holds no prose in these
        // two, and the cost of looking is a whole build tree.
        .filter_entry({
            // Warning: **開了忽略那一半，這道地板也要讓開**。它本來是
            // 「没有 .gitignore 的文件夾也不該搜 build 產物」的兜底，而那一半說的
            // 是「忽略的也搜」。`target/` 與 `node_modules/` 不是隱藏文件，所以
            // 它歸忽略那一半管，不歸隱藏那一半。
            let floor = !sieve.ignored;
            move |entry| {
                !floor
                    || !entry.file_type().is_some_and(|t| t.is_dir())
                    || !matches!(
                        &*entry.file_name().to_string_lossy(),
                        "target" | "node_modules"
                    )
            }
        })
        .build();
    let mut seen = 0usize;
    let mut visited = 0usize;
    for entry in walker.flatten() {
        // Warning: **走到地板、而且錶也到了，纔停。** 停下來交出走到的那些，比卡死強：
        // 交出來的是真的，而卡死的時候屏幕上一個字都没有。地板與錶的分工見
        // [`WALK_GRACE`]。
        //
        // Warning: **這一句要排在「是不是文件」前面**。排在後面的話**錶只在交出一個
        // 文件的時候讀**——一棵全是目錄的樹一次都讀不到，兩道地板和那五秒硬停通通
        // 不存在：四十六萬個空目錄、一個文件，`空格 f` 凍 **13 秒**，正是
        // [`WALK_CEILING`] 要擋的那一幕；走到一半（二十萬個目錄）更糟——3.8 秒走完，
        // `cut` 是 false，名單還說自己是全的。`visited` 本來就該是「看過幾個條目」，不是「看過幾
        // 個文件」；那是 `seen`。
        visited += 1;
        // **叫停就停**，而且和那幾道閘不一樣：這不算「半截」，是面板關了没人要了。
        if stop.is_some_and(|one| one.load(std::sync::atomic::Ordering::Relaxed)) {
            break;
        }
        if walk_is_done(seen, visited, started.elapsed(), prose_only, sieve.uncapped) {
            walked.cut = true;
            break;
        }
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let path = entry.path();
        // Not what this editor just wrote. `:export html` puts the book's own
        // words into a `.html` beside it, and `:grep` then found every one of
        // them twice — the second time in a file the writer cannot edit.
        if is_build_output(&entry.file_name().to_string_lossy()) {
            continue;
        }
        // **And not where this very output is going**. `ye --grep word . >
        // out.txt`, run inside the directory it searches, would read `out.txt`
        // as it writes it: every line written becomes a line to find, and the
        // file grows for as long as the disk lasts (hundreds of GB, with
        // nothing said while it happens).
        //
        // GNU grep refuses this (「input file X is also the
        // output」). The test is the file's identity, not its name, so a
        // symlink or a second path to it is caught too.
        if is_our_own_output(path) {
            walked.own_output = Some(entry.file_name().to_string_lossy().into_owned());
            continue;
        }
        // **没有「太大就不搜」那一道闸**。超過某個大小的檔整個跳過而**不說**的話，
        // 一次搜索漏掉一個檔而一聲不吭，正是 `Walked` 自己的註釋禁止的那件事。
        //
        // 代價量過：一個 9,193 個檔、共 13.3 GB 的倉裏，154 個超過 4 MB 的就佔了
        // 12.7 GB。仍然搜全部：搜索默認是本文件，換到搜索路徑也要按 Enter——走整棵樹
        // 那一趟是人按下 Enter 要的，不是編輯器自己跑的。
        //
        // ⚠ 兩道闸還在，別把這一條讀成「什麼都讀」：二進制那一道（頭 1 KB 有 NUL
        // 就不讀）把 `.ygram`、`.tar` 那些擋在路外，而 [`WALK_CEILING`] 那幾道護的是
        // 畫面線程。挑選器按檔名挑，一個字節也不讀，兩道都不走。
        if prose_only && !sieve.uncapped && looks_binary(path) {
            continue;
        }
        seen += 1;
        f(path);
    }
    walked
}

/// What 自動認詞 is asked to read: **this file, and the folder around it**.
///
/// Warning: **Two passes, not one corpus** (#453). Concatenating the folder and
/// reading it once looks equivalent and is not. Measured on 宇浩's own docs,
/// 「宇夢」 comes 8th of 60 candidates in the file that is about it, 46th of
/// 181 in its folder, and **disappears entirely** from the 969 a whole
/// repository yields — where the list is headed by 习习, 火火, 宀八, the
/// 字根 pairs of a few hundred 拆分表. Its count is 24 at every scope: nothing
/// was diluted. What the wider read costs it is the **cap** (the commonest few
/// hundred are kept) and the **pruning** (a longer string that holds it, common
/// elsewhere, absorbs it).
///
/// Neither is fixed by weighting counts — a multiplier cannot un-absorb a word,
/// and it would invent frequencies that are not in the text. What fixes it is a
/// quota: the file is read on its own, and its share of the list is never taken
/// by the folder's.
#[derive(Debug, Clone)]
pub struct DetectAsk {
    /// The text of the file being written, which is read on its own.
    ///
    /// Warning: **一份 `Rope`，不是 `String`**。存 `rope.to_string()` 的話開一個檔
    /// 就把整本書複製一份，**而且留着**，直到前端來取。量過：361 MB 的檔，
    /// `Buffer::open` 之後 780 MB，存 `String` 的話 `open_file` 回來 1162 MB。而前端常常決定不跑（同一個檔五分鐘內就跳過），
    /// 那一份白複製。`Rope` 的 `clone` 是共享那棵樹，近乎免費。
    pub text: ropey::Rope,
    /// The folder it is in, read after it — `None` when the buffer has no path
    /// and there is no folder to speak of.
    pub folder: Option<PathBuf>,
}

/// Read a project and work out the words it uses that a dictionary has not
/// got — **with no editor anywhere near it** (#448).
///
/// The counting is three hundred milliseconds on a long novel and the reading
/// is four, so this is the half that has to happen on a thread; everything it
/// touches is a path and a string, which is what makes that possible. The
/// front end calls it, hands the answer back with
/// [`Editor::set_detected_words`], and the writer never waits.
///
/// `joins` is the same oracle [`crate::discover::words`] always takes: a
/// segmenter built in the calling thread, to leave out what is not news. A
/// smaller dictionary there than the one in force only leaves a few redundant
/// words in the list — words already joined cannot be joined harder.
///
/// 讀一個檔，**最多 `room` 個字節**，而且切在字符邊界上。
///
/// Warning: **「讀到一共 16 MB 就停」擋不住一個 2 GB 的檔。** 那一條是在每一個檔
/// **之前**問的，而 `read_to_string` 一口氣把整個檔吐進內存——一個 2 GB 的純文本檔
/// 會讓 `:word-discover-project` 跑 **99 秒、峰值 8.2 GB**，而它跑在畫面那條線程上。
/// 搜索是按行流著讀的，認詞不是，所以保護放在**讀的那一步**上。
///
/// 比按檔大小摔整個檔好：一個 2 GB 的稿子前面那幾兆字照樣數得着，而內存封頂在
/// [`DISCOVER_MAX_BYTES`]，跟檔多大没關係。
fn read_some(path: &Path, room: usize) -> Option<String> {
    use std::io::Read;
    if room == 0 {
        return None;
    }
    let mut got = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(room as u64)
        .read_to_end(&mut got)
        .ok()?;
    // 切在字符邊界上：最後那個字可能被 `take` 攔成了半個。
    match String::from_utf8(got) {
        Ok(text) => Some(text),
        Err(bad) => {
            let upto = bad.utf8_error().valid_up_to();
            let mut got = bad.into_bytes();
            got.truncate(upto);
            String::from_utf8(got).ok()
        }
    }
}

/// Answers the words, how many files were read, and **how many 漢字 they held**
/// — the last is what [`crate::discover::cap`] is measured against.
pub fn detect_words_in(
    root: &Path,
    joins: &dyn Fn(&str) -> bool,
) -> (Vec<crate::discover::Found>, usize, usize) {
    detect_words_within(root, joins, DISCOVER_MAX_BYTES)
}

/// [`detect_words_in`], reading at most `budget` bytes in all — the one place
/// the budget is spent, so a test can reach it with a small file.
fn detect_words_within(
    root: &Path,
    joins: &dyn Fn(&str) -> bool,
    budget: usize,
) -> (Vec<crate::discover::Found>, usize, usize) {
    let mut text = String::new();
    let mut files = 0usize;
    walk(root, &mut |path| {
        if text.len() >= budget {
            return;
        }
        // 二進制不認詞，而且讀它是白讀（`read_to_string` 會把整個扔進內存再因為
        // 不是 UTF-8 丟掉：實測一個 600 MB 的檔花 652 MB 峰值）。
        if looks_binary(path) {
            return;
        }
        let Some(more) = read_some(path, budget.saturating_sub(text.len())) else {
            return;
        };
        files += 1;
        text.push_str(&more);
        // The join, so a word cannot be found across the seam between two
        // chapters that never touch.
        text.push('\n');
    });
    let han = crate::discover::han_count(&text);
    (crate::discover::words(&text, joins), files, han)
}

/// How often a recovery copy is written while typing (Feature #79).
///
/// Five seconds is the most work a crash can cost, and short enough that the
/// writer never thinks about it; the write is atomic and off the rope's own
/// chunks, so it costs nothing at prose speed.
const SWAP_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);

/// How long one round of recovery copies may spend writing (#317).
///
/// 「costs nothing at prose speed」 above is true of *one* buffer. A hundred
/// chapters left dirty by a whole-book `:replace` is a hundred serialisations
/// and two hundred fsyncs, and the measurement was **1.593 s in the input
/// thread**. So a round writes the buffer being typed into, then as many of
/// the others as thirty milliseconds buys, and the rest wait their turn.
const SWAP_BUDGET: std::time::Duration = std::time::Duration::from_millis(30);

/// How soon the next round is due while a backlog is still draining (#317).
///
/// Not [`SWAP_INTERVAL`]: five seconds a buffer would leave a hundred chapters
/// uninsured for eight minutes. A sixth of a second keeps the drain to a few
/// seconds of wall clock while the input thread stays free between rounds.
const SWAP_BACKLOG_INTERVAL: std::time::Duration = std::time::Duration::from_millis(150);

/// How often the disk is asked whether the file moved, under `:reload-auto` (on)
/// (Feature #214).
///
/// Two seconds, not five: this one answers a question the writer is *waiting*
/// on — they alt-tabbed away, ran a script, and came back to see whether the
/// page caught up. The cheap path is one `stat`.
const DISK_INTERVAL: std::time::Duration = std::time::Duration::from_secs(2);
/// **What the server says could come next, and where it was asked** (#53 ④).
///
/// Warning: **The caret's place is part of the answer.** 「什麽接得下去」 is a
/// question about one spot in one file, and the moment the caret leaves that
/// spot the answer is about somewhere else. Keeping the list alive across a
/// move would offer `count` where `count` cannot go.
#[derive(Debug, Clone)]
pub(crate) struct Offering {
    /// **Which buffer** it was asked about.
    ///
    /// Warning: 光標的位置單獨認不出一份稿子。只記 [`Self::at`] 的話，每一道閘問的都
    /// 是「`offering.at == sel.head()`」——換一個緩衝區，光標恰好也在那一格上，這張
    /// 單子就當成是這一份的，`Tab` 一下把**另一份檔算出來的那一段**蓋進眼前這一份。
    /// `gd` 那一支同理。
    pub(crate) buffer: u64,
    /// Where the caret was when this was asked.
    pub(crate) at: usize,
    /// What the server offered, in the server's own order (it ranks them).
    pub(crate) items: Vec<crate::lsp::Offer>,
    /// Which one is chosen, and so written into the text: `None` until the
    /// first `Tab`, `C-n` or `Down`, as helix's menu starts with no selection.
    /// Always a real index when set, because an empty list is 「no offering」
    /// and is never stored.
    pub(crate) chosen: Option<usize>,
    /// **What the chosen one replaced**, so the next choice and `C-c` can put
    /// it back. `None` while nothing is chosen.
    pub(crate) prefill: Option<Prefill>,
    /// **The server's whole answer**, when the list is one, so
    /// the next letter narrows it here instead of waiting for a new answer.
    /// `None` for words and paths, which are worked out afresh each time.
    pub(crate) server: Option<ServerList>,
}

/// **A choice written into the text while the panel stays open** (helix's
/// `preview_completion_insert`): what `start..end` held before, and where the
/// caret stood when the list was asked for.
#[derive(Debug, Clone)]
pub(crate) struct Prefill {
    pub(crate) start: usize,
    /// The end of what the choice wrote; the caret stands here.
    pub(crate) end: usize,
    pub(crate) asked_at: usize,
    pub(crate) original: String,
}

/// A language server's completion answer, kept whole. See
/// [`Editor::narrow_the_server_list`].
#[derive(Debug, Clone)]
pub(crate) struct ServerList {
    /// Every item, with the spans the server gave.
    pub(crate) all: Vec<crate::lsp::Offer>,
    /// `isIncomplete`: ask again as the word grows, narrowing meanwhile.
    pub(crate) incomplete: bool,
    /// The line and the UTF-16 column it was asked at: the spans are moved by
    /// however far the caret has gone since.
    pub(crate) line: usize,
    pub(crate) column: usize,
}

impl Offering {
    /// 這張單子是**這一份稿子、這一格**上問出來的嗎。
    fn stands_here(&self, editor: &Editor) -> bool {
        (self.buffer, self.at) == (editor.current_buffer().id(), editor.sel.head())
    }
}

/// Where a shell line's word starts and what it may become.
type ShellChoices = Option<(usize, Vec<String>)>;

/// Where a search landed, for the status line's `[3/17]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SearchStand {
    pub(crate) buffer: u64,
    pub(crate) revision: u64,
    pub(crate) from: usize,
    pub(crate) to: usize,
    pub(crate) nth: usize,
    pub(crate) total: usize,
}

/// The editor: a non-empty list of open buffers and the index of the active one.
pub struct Editor {
    buffers: Vec<Buffer>,
    current: usize,
    mode: Mode,
    /// **選區——複數的那一個**（#405，方案在 `local/development.md §5.13`）。
    ///
    /// 讀寫選區的三百多處走 `self.sel.head()`/`set_head()` 那四支門面，它們問的
    /// **永遠是主選區**。要作用在全部選區上的入口見 `edit_each`／`each_selection`。
    sel: crate::selection::Selections,
    /// **剛纔看的是哪一份稿子**（`ga`）。緩衝區的 **id**，不是下標。
    last_file: Option<u64>,
    /// **正則那一族在等什麽**（`s`/`S`/`A-k`/`A-K`，#405 Phase 2）。
    ///
    /// Warning: **它們借的是搜索那一扇提示行**（`Mode::Search`），所以拼音、簡繁、模糊、正則
    /// 四個開關一起白拿，中文也照打——那一扇本來就開輸入法（`Mode::composes`）。這一格
    /// 記的是「Enter 按下去要做哪一件」，`None` 就是普通的搜索。
    sift: Option<crate::editor::multi::Sift>,
    /// **這一趟是第幾段選區**（`#` 寄存器，#405 Phase 3）。
    ///
    /// `edit_each` 逐段跑的時候填上，跑完清掉。`"#p` 於是在第一段貼「1」、第二段貼
    /// 「2」——**編號列表那個用例就是這麼解開的**（§5.13.1）。
    ///
    /// Warning: **算的是文檔次序，不是執行次序。** `edit_each` 從後往前做，而讀者數的是從上
    /// 往下第幾個。
    edit_nth: Option<usize>,
    /// The text being typed after `:` / `/` (without the leading punctuation).
    command_line: String,
    /// Where the caret is on the prompt, in characters from its start.
    ///
    /// Not only the end: a typo in a long `:%s` is fixed where it is, not by
    /// backspacing through all of it.
    command_caret: usize,
    /// Which row of the `::` search is under the highlight (Feature #224).
    ///
    /// Reset to the top by every keystroke that changes the query: the row
    /// that was third for `竖` is not the row that is third for `竖排`, and
    /// keeping the number would leave the highlight pointing at something
    /// nobody chose.
    lookfor_focus: usize,
    /// The `:` lines run this session, newest last.
    command_history: Vec<String>,
    /// **The last `:` line run in this session**, for an empty line's Enter
    /// and its grey guess. Not the kept history's last line: that may be the
    /// `:wq` that ended the session before, and a stray `:` Enter at start
    /// would run it again.
    last_command_here: Option<String>,
    /// The `/` patterns searched for this session, newest last.
    search_history: Vec<String>,
    /// How far back through a history `Up` has walked.
    history_at: Option<usize>,
    /// Whether the walk through the history in progress keeps to shell lines,
    /// decided by the line it started from.
    history_shell: bool,
    /// A transient message for the status line (errors, confirmations).
    status: String,
    /// A pending multi-key operator (goto `g…` or find `f`/`t`/`F`/`T`).
    pending: Pending,
    /// **範圍寫反了的那一條 `:s`**，等 `y` 再跑。
    ///
    /// 存的是**那一行原文**：`execute` 只收字串，没有「跑一條已解析命令」的入口，而
    /// 原文再跑一遍是最老實的一種重放——按 `y` 的人要的正是「我剛打的那一句，照
    /// 對調過的範圍做」。
    swap_asked: Option<String>,
    /// 問過了，這一趟不必再問（[`Self::swap_asked`] 那一問的答覆）。
    swapping_is_fine: bool,
    /// The `:s …c` walk `Pending::Confirm` is the keyboard half of.
    confirming: Option<Confirming>,
    /// **The `:` command just run failed as vim's fail with an error**, and
    /// under vim the rest of its `|` line is not run.
    command_failed: bool,
    /// The count typed before a pending operator, kept because the count is
    /// consumed by the key that *opens* the operator — `10g` has already spent
    /// the 10 by the time the second `g` arrives.
    operator_count: Option<usize>,
    /// Whether motions extend the selection (Helix select mode, toggled by `v`).
    extend: bool,
    /// **vim's `V`** — extend mode that means *whole lines* (B3).
    ///
    /// vim's linewise visual: the selection grows by lines however far along
    /// one the caret is, and a verb takes those lines entire. Not this
    /// editor's 「select this line」, which cannot grow: `Vjj` would take one
    /// line, and a vim hand types it.
    vim_lines: bool,
    /// The unnamed register, and the named ones (Helix `"a`).
    ///
    /// Named registers are what let a second yank happen without losing the
    /// first — copy a paragraph to `a`, go and fetch something else, and it is
    /// still there.
    register: String,
    /// What the grid put in the register, and the text it put there — see
    /// [`Held`]. Believed only while the register still holds that very text.
    register_grid: Option<(String, Held)>,
    /// Warning: **一格一串值，不是一個字串**：N 段選區各存自己那一截，同
    /// [`Self::register_parts`]。讀的時候段數對不上就交接起來的那一整份。
    registers: HashMap<char, Vec<String>>,
    /// **無名寄存器裏，每一段選區各自那一份**。
    ///
    /// `edit_each` 逐段 `store`；寄存器是一個字串的話，N 段選區剪下來只剩一份活着，
    /// `d` 之後 `P` 把同一截貼到每一段上——三行上 `wCCd;P` 出來的是「甲一行…／
    /// 乙**一**行…／丙**一**行…」，讀起來像通順的句子，什麽都不會提醒寫的人。helix 的
    /// 寄存器是一段選區一份，同一串鍵在那裏逐字節還原。
    ///
    /// [`Editor::register`] 照舊是「整份」（按文檔次序接起來）：選區只剩一段的時候
    /// `P` 貼的就是它，`C-r` 與那張寄存器單子也讀它。
    ///
    /// ⚠ **具名寄存器是一份**（`"a`），不分段。
    register_parts: Vec<String>,
    /// [`Self::register_parts`] 是哪一趟存下的——見 [`Editor::store`]。
    parts_round: u64,
    /// 多選區的編輯跑過幾趟了。只用來分辨「這一趟是新存的，還是上一趟留下的」。
    edit_round: u64,
    /// What the unnamed register held before, newest first.
    ///
    /// Every yank and every delete overwrites one register, so the text you cut
    /// three edits ago is gone — and "where did that paragraph go" is a thing a
    /// writer asks. Vim answers it with numbered registers you have to know the
    /// numbers of; this keeps the same list and lets you *look* at it.
    yanks: Vec<String>,
    /// The register the *next* yank, delete or paste will use, set by `"`.
    /// Cleared as soon as it is used, so it never leaks into the command after.
    pending_register: Option<char>,
    /// **A count typed before vim's `"x`**, multiplied into the one typed
    /// after it when the command comes: `2"a3p` puts six times, as `2d3w`
    /// takes six words.
    register_count: Option<usize>,
    /// While every selection is edited in turn, whether all of them are
    /// whole lines: helix's `c` keeps a line to write on only then.
    every_selection_whole_lines: Option<bool>,
    /// How many copies the next paste puts in as one piece (`3p`), as helix
    /// and vim both do it: one block, not three pastes each after the last.
    paste_copies: usize,
    /// Whether the next paste takes the cursor line's indent (vim's `]p`).
    paste_fixes_indent: bool,
    /// Whether the next paste leaves the cursor just past what it put
    /// (vim's `gp` `gP`).
    paste_goes_past: bool,
    /// **How Insert's `C-r` puts the register it waits for**: `C-r C-r`
    /// (`'r'`) literally, as `C-r` already does; `C-r C-o` (`'o'`) and
    /// `C-r C-p` (`'p'`) as `P` puts it, lines above the line and a block
    /// as a block, `C-p` fixing the indent (`:h i_CTRL-R_CTRL-O`).
    insert_register_how: Option<char>,
    /// Where this Insert began, for vim's `C-u` and `C-w`, which take back
    /// what was typed before going further (`:h i_CTRL-U`).
    insert_began: Option<usize>,
    /// Where vim's Insert starts over, by line and column: the cursor as
    /// `C-u` or `C-w` was pressed, which nvim's own mappings of the two
    /// (`<C-G>u` before each) make the start `` `[ `` names when the Insert
    /// ends. Kept by line and column as vim keeps it, not moved by edits.
    insert_restart: Option<(usize, usize)>,
    /// The open files the session file last named, so the autosave tick
    /// writes it again only when they change.
    session_names: Vec<std::path::PathBuf>,
    /// Set while a yank stores its text, so the store can tell a yank from
    /// a delete (vim's `"0` is the one, `"1` the other).
    storing_a_yank: bool,
    /// **vim's `:h quote1` exception**: a delete made with `%` `(` `)`
    /// `` ` `` `{` `}` goes into `"1` (and `"-` too, when it stays in one
    /// line), however short it is. Set while that operator runs.
    use_reg_one: bool,
    /// Set while an operator takes a match of no width that stands before
    /// a line break (`dgn` on `/^$`): the break is the character it takes,
    /// where any other operator landing on a break takes nothing.
    take_the_break: bool,
    /// **The operator a `/` or `?` line was opened for** (`d/eta⏎`), and its
    /// count: Enter on that line runs the operator up to the match instead
    /// of moving there. It borrows the search line whole, so the IME and
    /// the pattern switches work in it as they do after a plain `/`.
    operator_search: Option<(char, Option<usize>)>,
    /// **The count a `/` or `?` line was opened with** (`3/bar⏎`): vim's
    /// Enter goes to that match, counted from the cursor.
    search_count: Option<usize>,
    /// **Where a linewise operator began**, when that is not the cursor:
    /// a paragraph's or sentence's first character, a mark's line. vim's
    /// `` `[ `` after `>ip` is there (`oap->start`), not at the line's start.
    lines_from: Option<usize>,
    /// Keys recorded since `q` was pressed, if a macro is being recorded.
    recording: Option<Vec<Key>>,
    /// How long the recording was when the keys being pressed now began:
    /// what stopping it keeps, so the keys that asked to stop are not part
    /// of the macro, whichever they are.
    recording_from: usize,
    /// The runs of the recording that are one commit each, written into the
    /// macro as commits ([`crate::input::macro_text_with_commits`]).
    recording_commits: Vec<std::ops::Range<usize>>,
    /// **A wait asked to extend**: `extend_next_char` from a binding in
    /// Normal mode extends when its character arrives, after the command
    /// itself has finished (and `g w`'s label likewise).
    motion_extend: Option<bool>,
    /// **Which twin is running**: `Some(true)` while a `vim_` command runs
    /// (`vim_paste_after`), `Some(false)` while its helix twin does, `None`
    /// outside both, where the keymap in use answers ([`Editor::as_vim`]).
    acting_as_vim: Option<bool>,
    /// The register the recording goes into: helix's `"aQ` (`@` without a
    /// `"`), vim's `qa`. A macro lives in a register as text, as in both.
    recording_into: char,
    /// The register last recorded into, which vim's `Q` plays.
    last_recorded: Option<char>,
    /// The register last played, which vim's `@@` plays again.
    last_played: Option<char>,
    /// Whether a macro is being replayed, so it cannot record or replay itself.
    replaying: bool,
    /// **The keys a macro playing has still to press**, as vim's typeahead
    /// holds them: a macro played inside one (vim's recursive `@a`) puts
    /// its keys in front of the rest instead of playing them on a deeper
    /// call, so it runs until a motion fails, however deep it goes. Each
    /// key carries how deep in macros played inside macros it was queued.
    macro_queue: std::collections::VecDeque<(crate::input::MacroStep, usize)>,
    /// How deep in macros played inside macros the key being pressed is.
    macro_depth: usize,
    /// **Where the queue is pressed from**: the `:normal` depth, alias
    /// state and binding depth of the player. A macro played from deeper —
    /// a `:normal @b` or a binding the macro's keys run — plays where it
    /// stands, as vim's typeahead runs it before the `:normal` or binding
    /// goes on.
    macro_level: (usize, bool, usize),
    /// **A motion failed while a vim macro played**: vim beeps and flushes
    /// what is left of the macro (`:h q`, `beep_flush`), so `10@a` whose `j`
    /// meets the last line stops there instead of writing on that line ten
    /// times. Set by [`Editor::fail_the_motion`], read by the player.
    macro_failed: bool,
    /// How deep `:normal` is running keys (`Editor::run_normal`): a failing
    /// vim motion ends that line's keys as it ends a macro, and the keys
    /// are no part of a recording.
    normal_depth: usize,
    /// How deep key bindings are running their commands
    /// (`Editor::run_binding`): under the vim keymap a failing motion ends
    /// the binding's keys as it ends a macro, since vim's beep flushes the
    /// rest of a mapping and what plays it.
    binding_depth: usize,
    /// Whether the binding running now is the reader's, not the keymap's
    /// own (`Editor::run_binding`).
    binding_is_mine: bool,
    /// The reader's own key bindings are left out of the trees while
    /// `:normal!` runs its keys.
    plain_keys: bool,
    /// What the last yank copied, lit until its moment is up
    /// ([`Editor::yank_flash`]).
    yank_lit: Option<edits::YankFlash>,
    /// How much of the buffer is on screen: lines, and 縱 across. Set by the
    /// renderer, which is the only part that knows, so `C-d` can mean "half of
    /// what you can see" rather than a fixed number.
    /// **The yumete flavour** (`:keymap-yumete-flavor`, `[keys] flavor`): a
    /// level and the items switched apart from it, laid over whichever keymap
    /// is in force. Each item
    /// is asked through [`Editor::flavor_on`], which knows the keymaps it
    /// belongs to.
    ///
    /// Warning: **it is not a third keymap.** A keymap is a whole table that
    /// follows its upstream; this is a list of differences, a few cases only,
    /// so the most of the helix and vim keymaps stays and it is easy to
    /// maintain.
    ///
    /// Warning: **`[keys.normal]` still wins.** That layer rewrites a key before
    /// any of this is read, and the command's report says so.
    flavor: yumete_cjk::Flavor,
    page_lines: usize,
    /// **vim's 'scroll'**: how many lines `C-d` and `C-u` move once a count
    /// set it (`3 C-d`), with the window's height then. Each window has its
    /// own, and a window of another height goes back to half of it, as vim
    /// resets 'scroll' when a window is resized.
    half_page: Option<(usize, usize)>,
    /// The windows a session put back, by their place when it was saved,
    /// for the folds it kept ([`Editor::restore_windows`]).
    windows_restored: Vec<(usize, crate::window::WindowId)>,
    /// Which line the page starts at — see [`Editor::set_page_top`].
    page_top: usize,
    /// `A-J` — 併行的時候把補出來的那一格留在選區裏（helix 的
    /// `join_selections_space`）。只在那一個鍵按下去的那一瞬間是真。
    pub(crate) select_the_seam: bool,
    page_columns: usize,
    /// The last search pattern and direction (Feature #14).
    last_search: String,
    search_forward: bool,
    /// **Which match `/`, `n` or `N` landed on, and of how many** (vim's
    /// `searchcount()`): the buffer and its revision, the match's span, its
    /// number and the total. The status line shows it while the caret is
    /// still inside that match in that text.
    search_stand: Option<SearchStand>,
    /// **The lines that search found a hit on**, from the same pass that
    /// counted them for [`Self::search_stand`], ascending, one entry a line:
    /// what the scrollbar marks while that count is shown.
    search_hit_lines: Vec<u32>,
    /// Normal-mode bindings from the config (Feature #23): a run of keys,
    /// in the internal spelling, and the commands it runs.
    key_aliases: HashMap<String, Vec<String>>,
    /// The layers `key_aliases` is laid from (#428): the reader's own lines
    /// (the preset's are under them), and select mode's.
    user_aliases: HashMap<String, Vec<String>>,
    user_select: HashMap<String, Vec<String>>,
    /// **The reader's lines for one keymap only** (`[keys.helix.normal]`,
    /// `[keys.vim.insert]`…): helix's first, vim's second, laid
    /// after the shared `[keys.*]` while that keymap is in force.
    keymap_user: [KeymapLines; 2],
    /// The shared `[keys.insert]`, before the keymap's own are laid on it.
    user_insert: HashMap<String, Vec<String>>,
    /// A table grid's own lines (`[keys.table]`), laid into the table trees.
    user_table: HashMap<String, Vec<String>>,
    /// The names the reader gave their own groups, by the keys that open
    /// them (`label` in a `[keys.normal.…]` table), internal spelling.
    key_labels: HashMap<String, String>,
    /// Insert mode's bindings (`[keys.insert]`), internal spelling, and the
    /// keys of one held while the next key decides (`j` of `jk`).
    insert_aliases: HashMap<String, Vec<String>>,
    insert_held: String,
    /// A prompt's, a picker's, its list's, a sidebar's, a field's and a preview's bindings (`[keys.prompt]`…),
    /// by `yumete_cjk::actions::Place`, internal spelling.
    place_bindings: [HashMap<String, Vec<String>>; 6],
    /// `[keys] inherit`: the reader's Normal and Insert lines follow them
    /// into the sidebar and the prompts (see `places.rs`).
    place_inherits: bool,
    key_preset: yumete_cjk::KeyPreset,
    /// vim 的 `whichwrap`：哪些鍵走得出一行的兩頭。見
    /// [`yumete_config::Editor::which_wrap`]；helix 鍵位下讀都不讀。
    which_wrap: String,
    /// The keys typed so far of an alias that may still be completed (#428).
    alias_held: String,
    /// **The key trees** (`keymap.rs`): Normal mode's, select
    /// mode's, and each with `[keys.table]` over it, laid with the bindings.
    normal_tree: keymap::KeyTree,
    select_tree: keymap::KeyTree,
    table_tree: keymap::KeyTree,
    table_select_tree: keymap::KeyTree,
    /// The keys of a run of the reader's held inside a group, and the group.
    node_held: Option<(Pending, String)>,
    /// The groups a key went through to the one open now, for Backspace to
    /// go back to.
    node_trail: Vec<Pending>,
    /// How the reader's tables were written (`[keys.normal]`, `[keys.select]`,
    /// `[keys.table]`): their groups, the order of their lines.
    key_shapes: yumete_cjk::KeyShapes,
    /// The trees are laid once at the end of [`Editor::lay_keys_once`], not
    /// by each setter inside it.
    keys_on_hold: bool,
    /// The count typed before the group open now, for the reader's keys in
    /// it (`3 Space b d`): the group's own rows read theirs as they always did.
    group_count: Option<usize>,
    /// **The digits typed *inside* a held sequence**.
    ///
    /// vim writes `d10w`, and those digits are not part of the alias's name —
    /// they are a count, and they arrive after the operator rather than before
    /// it. Kept apart from [`Editor::count`] so that both can be written at
    /// once: `2d3w` is six words, the way vim multiplies them.
    alias_count: Option<usize>,
    /// Whether a key alias is being played out — so one cannot call itself,
    /// and so a macro records the key that was pressed rather than the key
    /// *and* everything it stands for.
    expanding_alias: bool,
    /// The keys being played are ones the reader typed, held for a binding
    /// they did not finish (vim's `Z` of `ZZ`): typed keys, not a binding's.
    replaying_held: bool,
    /// Digits typed after vim's `z` (`z5l`, `z12<CR>`), waiting for the key
    /// that says what they count.
    z_digits: Option<usize>,
    /// The word segmenter driving `w`/`b`/`e` and the segmentation overlay
    /// (Feature #24). Defaults to [`CategorySegmenter`]; a dictionary segmenter
    /// can be installed via [`Editor::set_segmenter`].
    segmenter: Box<dyn Segmenter>,
    /// `[editor] word_completion`: Latin letters before the word list opens
    /// by itself, half as many 漢字, `0` never (see `suggest.rs`).
    word_completion: usize,
    /// `:redraw` asked for the whole terminal to be drawn again.
    redraw: bool,
    /// Each open buffer's words, for that list.
    word_index: HashMap<u64, suggest::WordIndex>,
    /// The words were read during this stay in Insert mode: they are read
    /// once per stay, not on every key, and read again after `Esc`.
    words_read_in_insert: bool,
    /// This Insert put a line break after a last line that had none, so
    /// the line it opened is the empty line after the file's last break
    /// until something is typed on it (see [`Editor::leave_insert`]).
    opened_past_the_end: bool,
    /// Insert's `C-o` made that line a real one for its Normal command:
    /// the buffer and its revision right after, so the way back to Insert
    /// can tell whether the command left the break as it was put (see
    /// [`Editor::lend_the_line_opened_past_the_end`]).
    lent_past_the_end: Option<(u64, u64)>,
    /// The words of every line read so far, by the line's hash.
    line_words: HashMap<u64, suggest::LineWords>,
    /// Each open buffer's text as one string, at the revision it was read,
    /// for the repeated runs of 漢字 completion offers (see `suggest.rs`).
    run_texts: HashMap<u64, (u64, String)>,
    /// Where readings come from for `:ruby-auto` (Feature #234). Defaults to
    /// [`NoReader`], which knows nothing; the front end installs a reader over
    /// 宇浩's 字料層 once the data is loaded, exactly as it does the segmenter.
    reader: Box<dyn Reader>,
    /// The project's own words, shared with the segmenter wrapped around the
    /// one in force — so reloading the list reaches a segmenter already handed
    /// out.
    project_words: std::rc::Rc<RefCell<yumete_cjk::WordList>>,
    /// The half of [`Self::project_words`] that came out of the writer's own
    /// `.yumete/words.txt` — **yumete never writes that file** (#448). Kept
    /// apart from what autodetect found so that reloading one does not throw
    /// the other away.
    own_words: yumete_cjk::WordList,
    /// `[editor] hard_wrap`: the width `:hard-wrap` fills to when none is
    /// given; `0` is unset.
    hard_wrap: usize,
    /// `[editor] line_numbers`, as the config set it at startup.
    line_numbers_baseline: LineNumbers,
    /// What `:line-numbers` chose for this session, over the baseline.
    line_numbers_chosen: Option<LineNumbers>,
    /// 雙鏈: the project's `[[links]]`, read when first asked.
    links: Option<crate::links::Index>,
    /// The thread reading them, until it answers.
    links_building: Option<std::sync::mpsc::Receiver<crate::links::Index>>,
    /// Which face the links panel shows.
    links_look: crate::links::Look,
    /// The sections and neighbours folded away in it.
    links_shut: std::collections::BTreeSet<String>,
    /// What each row of the panel folds by, beside the rows themselves.
    links_row_keys: Vec<Option<String>>,
    /// Unlinked mentions last found: `(node, generation, hits)`.
    links_mentions: RefCell<Option<(usize, u64, Vec<crate::links::Mention>)>>,
    /// 作品百科 (#287) — this book's wiki and the global one, as last read.
    wiki: crate::wiki::Wiki,
    /// How wiki names are marked on the page (§5.8.4).
    wiki_mark: crate::wiki::Mark,
    /// The half autodetect found in the manuscript, which lives **only here**:
    /// no file, no buffer, nothing to accept or refuse. `:word-discover`
    /// writes a copy out to be read, and that copy is not read back.
    detected_words: yumete_cjk::WordList,
    /// **The text** autodetect has been asked to read, taken by the front end
    /// — the counting is a few hundred milliseconds on a long chapter and it
    /// belongs on a thread that is not drawing the page.
    ///
    /// Warning: **The text, not a root** (#452). This handed over a project root and
    /// the front end walked it, which made 自動認詞 answer a question about the
    /// *repository*: in 宇浩's own tree 「宇夢」 never surfaced, because a few
    /// hundred 拆分表 drowned the chapter — 「一堆拆分表形成杂音」. The three
    /// statistics are ratios, so what is read decides what is found, and what
    /// is being written is one file. `:word-discover-working` and its two wider
    /// spellings are how a reader asks for more.
    detect_request: Option<DetectAsk>,
    /// `:theme-fill` — whether a 品色 run gets a ground. The front end holds
    /// the colours, so it holds this too; `None` in the `Some` means 「the
    /// other one」.
    fill_request: Option<crate::command::Switch>,
    /// Whether the window has room for a picker — see `note_picker_room`.
    no_picker_room: Option<bool>,
    /// What the segmenter in force has already cut, held by the same handle it
    /// is (#321) — so `forget_the_words` can throw it away when the dictionary
    /// or the book's own list changes and the text does not.
    word_memo: std::rc::Rc<RefCell<yumete_cjk::SegmentMemo>>,
    /// Whether the segmentation overlay (word background tint) is shown.
    show_segmentation: bool,
    word_mark: yumete_cjk::WordMark,
    /// How loudly the editor says what you have typed, beside the caret
    /// (Feature #284).
    hud: Hud,
    /// How readily characters join into words (`:word-level`), kept so a
    /// segmenter installed later arrives at the level the reader chose.
    word_level: yumete_cjk::WordLevel,
    /// `:word-list-reload` asking the front end to build the dictionary again
    /// — it owns the IME and the data directory; the editor owns neither.
    words_request: bool,
    /// How a table's columns are told apart (Feature #157).
    table_rules: crate::table::Rules,
    /// `[editor] table_row_lines`: how many lines a row of the grid may take,
    /// `0` for no cap.
    table_row_lines: usize,
    /// **Typewriter mode** (Feature #166): the row being written stays in the
    /// middle of the screen and the paper moves under it, the way a typewriter
    /// works and the way every focus mode since has.
    typewriter: bool,
    /// 焦點模式: everything but the 段 being written stands back a rung
    /// (Feature #246). A drawing setting — motion and wrapping never see it.
    focus: bool,
    /// How far one notch of the mouse wheel moves (Feature #222), counted in
    /// whichever unit the page is set in — 縱 vertically, rows horizontally.
    ///
    /// Kept here rather than read out of the config at the front end, because
    /// `:wheel` has to be able to change it while the editor is running, and
    /// the config is not written back.
    wheel_step: usize,
    /// The detail panel's width, when the reader has said one (Feature #187).
    /// `None` follows the config.
    /// Whether a row of column numbers is drawn above the header.
    ///
    /// **The keys need it.** `t3/`, `t20,20g`, `t1a2d8as` all name a column by
    /// number, and a 28-column 拆分表 gives no way to count to 17 except by
    /// counting. One row, and the numeric keys become usable.
    table_numbers: bool,
    /// How deep the outline lists, set by `:sidebar-outline-level N`; `None` lists every
    /// level.
    outline_levels: Option<usize>,
    /// Whether a 碼表 is loaded, as last reported by the front end.
    ime_available: bool,
    /// Whether a 字料層 (全息拆分表) is answering — the other half of
    /// [`Editor::ime_available`], and not the same question.
    chaifen_available: bool,
    /// Whether the answer is being **shown in the other work area** (`gw`,
    /// `g?`, `t?`) or **gone to** (`gd`, `g/`, `t/`). Set as the key is pressed
    /// and read wherever the landing happens — including a page later, when a
    /// search's `n` walks to the next hit.
    definition_preview: bool,
    /// A `:shot` waiting for the frame it is a picture of.
    screenshot_request: Option<ShotJob>,
    /// A character whose 字料 the front end has not looked up yet (#215).
    dictionary_query: Option<String>,
    /// **`gd` 在代碼檔上問出去的那一句**（#53 ②）——檔、行、列。
    ///
    /// 和字典那一問同一個形狀（#215）：編輯器不握有答案，服務器纔有，而只有前端
    /// 跟服務器說得上話。所以問題停在這裏，前端下一趟循環取走、發出去，答案回來
    /// 時叫 [`Editor::go_to_definition`]。
    ///
    /// Warning: **列是 UTF-16 碼元**，因爲那是問出去的那一頭要的單位。
    definition_query: Option<(PathBuf, usize, usize)>,
    /// **`gr`'s question, and where it was asked from** (#54).
    references_query: Option<(PathBuf, usize, usize)>,
    asked_refs_from: Option<(u64, usize)>,
    /// `Space h`'s question for the server, and where it was asked from.
    highlights_query: Option<(PathBuf, usize, usize)>,
    asked_highlights_from: Option<(u64, usize)>,
    /// **The symbol pickers' question for the language server** (`空格 s`/`S`),
    /// and which picker the answer is for.
    symbols_query: Option<symbols::SymbolAsk>,
    symbols_wanted: Option<symbols::SymbolWant>,
    /// **A binding asked to leave**: a bound `:quit`, or a run of
    /// keys ending in one, sits several calls below [`Editor::on_key`], which
    /// is the only one that can say so; it reads and clears this.
    quit_from_binding: bool,
    /// `:lsp-rename`'s question: where, and the new name.
    rename_query: Option<(PathBuf, usize, usize, String)>,
    /// `:lsp-restart`, `:lsp-stop` or `:lsp-info`, until the front end
    /// takes it: the servers live there.
    lsp_control: Option<LspControl>,
    /// The selections `A-o` grew from, newest last: `A-i` takes them back.
    grown_from: Vec<Vec<crate::selection::Range>>,
    /// `=`'s question: the file, the span's two ends (line, UTF-16 column),
    /// the indent's width and whether it is spaces.
    format_query: Option<FormatQuery>,
    /// Where `=` was asked from: the buffer and its revision.
    asked_format_from: Option<(u64, u64)>,
    /// `空格 a`'s question: the file and the span, in (line, UTF-16 column).
    actions_query: Option<ActionsQuery>,
    /// What the server offered last, for the picker's choice to name.
    offered_actions: Vec<crate::lsp::Action>,
    /// A picked action's command, for the front end to send.
    command_query: Option<(String, String, String)>,
    /// **`gd` 問出去的那一刻，光標在哪個緩衝區的哪一格**。
    ///
    /// 答案是隔幾百毫秒纔回來的，而那幾百毫秒裏人没有停下來。答案一回來就
    /// `open_file` ＋ `set_cursor` 的話，按下 `gd` 之後順手按 `i` 開始打字的人，
    /// **打到一半緩衝區在腳底下換了**，後面每一個字都落進那個定義所在的檔。懸停
    /// （`hovered`）與補全（`completion_at`）各記一格問這件事，同理。
    asked_where_from: Option<(u64, usize)>,
    /// Which place [`Editor::definition_query`] asks for (`gd`, `gD`, `gy`,
    /// `gi`).
    definition_kind: crate::lsp::Goto,
    /// **Normal 模式下按過 Esc，要前端把挂起信號再發一遍**。
    ///
    /// 在別的窗口用系統輸入法打完字切回來，輸入法還開着、鍵被吞掉——前端那頭記着
    /// 「已經挂起了」而事實上没有（見 `yumete_tui::system_ime`）。信念會漂，所以
    /// 給人留一條重新聲明的路：Normal 模式下再按一次 Esc。
    ///
    /// Warning: **只在 Esc 没有別的事可做的時候。** Esc 先收窗口、先收選區；那幾件都
    /// 不是這一件，而一個鍵一次只該做一件事。
    say_it_again: bool,
    /// **The key that opened the group waiting now**, as a sign writes it,
    /// when a key at the top level did: a Space group moved to `;` echoes
    /// `;`. Cleared when nothing waits.
    group_opened_by: Option<String>,
    /// Where the global `config.toml` is, for `:config-open`: the frontend
    /// says (`set_config_file`), since where it lives is XDG's business.
    config_file: Option<std::path::PathBuf>,
    /// **`:reload-config` 按過了** —— 前端下一趟取走（`take_config_reload`）。
    ///
    /// 核心不知道配置檔在哪，也不該知道：那是 XDG 的事，歸前端。核心只記「有人
    /// 要求了」，同十一支 `take_*_request` 一個形狀。
    config_reload: bool,
    /// The reload is `:reload-config` itself, which puts back what commands
    /// changed; the settings panel's reload after a save does not.
    config_back: bool,
    /// **`:check-config` 按過了** —— 同上，前端下一趟取走並開一頁報告。
    config_check: bool,
    /// **`:settings` 按過了** —— 前端下一趟取走並開那扇面板。
    ///
    /// Warning: **那扇面板的狀態不在核心裏**（它讀 `yumete_config::settings_ui` 那張表，
    /// 而核心不依賴 `yumete-config`），所以這裏只是一張條子。
    settings_request: bool,
    /// The setting `:settings <name>` named, for the panel to open on.
    settings_target: Option<String>,
    /// 那扇面板此刻開着 —— 前端進出時說一聲。
    ///
    /// 核心要知道，是因為 `:w` 與 `:q` 在它開着的時候說的是**它**：面板上按 `:w`
    /// 想存的是設定，不是眼前這個緩衝區。
    settings_open: bool,
    /// **What the `:genda` family asked of the typing page**, for the front
    /// end that holds it to take; the page itself is the front end's.
    genda_asks: Vec<crate::genda::Ask>,
    /// The article `:genda` read off the buffer when it was typed, or
    /// `:genda-top` counted: `(name, text)`.
    genda_article: Option<(String, String)>,
    /// The typing page is open: `:q` closes it rather than the editor.
    genda_open: bool,
    /// `:yume-words` asked for the words page, for the front end to open.
    word_page_request: bool,
    /// The words page is open: `:q` closes it rather than the editor.
    word_page_open: bool,
    /// `:q` while the words page is open.
    word_page_close: bool,
    /// The typing page's switches, as it last said them.
    genda_switches: crate::genda::Switches,
    /// **`空格 k` 問出去的那一句**（#53 ③）——同上一個形狀。
    hover_query: Option<(PathBuf, usize, usize)>,
    /// **`C-n` 問出去的那一句**（#53 ④）——同上一個形狀。
    completion_query: Option<(PathBuf, usize, usize)>,
    /// **Where the caret was when that question was asked** (#53 ④).
    ///
    /// Warning: **The answer is about that spot, not about wherever the caret is by
    /// the time it comes back.** A list that arrived after two more letters
    /// were typed is a list of what could follow the word as it was — showing
    /// it would offer `counted` after `counting`. Kept separate from the query
    /// because the query is *taken* by the front end and this has to outlive
    /// it until the answer lands.
    completion_at: Option<usize>,
    /// **Where the question now out was asked**: set when
    /// the front end takes the query to send. `completion_at` moves on with
    /// every letter, and while the server is busy a newer question waits
    /// unsent, so the answer that arrives belongs to this one.
    completion_sent: Option<usize>,
    /// **Whether that question was asked by hand** (`C-n`) rather than by the
    /// letter just typed (#53 ④).
    ///
    /// Warning: **What it decides is whether silence is reported.** 「這裏接不下什麽」
    /// is the answer to a question somebody asked; said after every pause in
    /// typing it is a status line that flickers all day and is never read.
    completion_by_hand: bool,
    /// **服務器提的那些候選，和問它時光標在哪**（#53 ④）。
    offering: Option<Offering>,
    /// **服務器對光標下那個東西說的話，和問它時光標在哪**（#53 ③）。
    ///
    /// Warning: 位置要記下來，因為這一則是**問出來的**：光標一走它就該没。跟着光標自己
    /// 冒出來的診斷不是這一種——那一種是文件的事實，走到哪都還在。
    /// **那一則說明，連它說的是哪一段**（範圍是字偏移）。
    ///
    /// 只記「問的時候光標在第幾個字」的話，在 `counted` 裏走一格那一則就作廢、重問、
    /// 重畫——在同一個名字裏走，說明要留在屏幕上。服務器說得出它說的是哪一段
    /// （`Hover.range`，兩家都給），所以判準是「光標還在那一段裏」。服務器不給的
    /// 時候退回一個字。
    hovered: Option<(std::ops::Range<usize>, crate::lsp::Told)>,
    /// **手動叫出來的那一種信息，和叫的時候光標在哪**（#426）。
    ///
    /// 光標一走就作廢——那一則是問出來的，問題已經過去了。`None` ＝ 没人叫過，
    /// 那就看即時的那一種。
    info_asked: Option<(crate::sidebar::Info, usize)>,
    /// **按 `Esc` 把浮窗按下去的那一格**。
    ///
    /// 光標還在這一格上就不浮；挪開就又浮得出來。這只是暫時關掉浮窗——所以它不是一個
    /// 開關，記的是「在這裏我不想看」。
    /// 對邊欄不起效（邊欄只由人開由人關）。
    info_hushed: Option<usize>,
    /// **工作路徑**——`空格 F` 搜的那個目錄，`:cd` 改它。
    ///
    /// Warning: **不是進程的 cwd。** 真去 `chdir` 會悄悄改掉別處七八個讀
    /// `current_dir()` 的地方（項目根的退路、`:grep` 的退路、百科與詞表的查找），
    /// 而這一格只管一件事。helix 也是自己記一格（`helix_stdx::env`），同理。
    /// 立起來的時候記下 cwd，之後只有 `:cd` 動得了它。
    working_dir: Option<PathBuf>,
    /// `:cd -` 回得去的那一個。
    working_dir_before: Option<PathBuf>,
    /// **`:info <名>` 指定的那一種即時信息**，`None` ＝ 按稿子算（散文百科、
    /// 代碼診斷、表格數據）。見 [`Editor::info_live`]。
    info_live: Option<crate::sidebar::Info>,
    /// 跟着走的時候，上一次問的是哪一格——同一格不重複問。
    docs_asked_at: Option<usize>,
    /// 光標最後一次動是什麽時候，跟着走的那一問等它停穩（`DOCS_SETTLE`）。
    docs_moved: Option<std::time::Instant>,
    /// **浮着的那一則從第幾行畫起**——`PageUp`/`PageDown`/
    /// `C-u`/`C-d` 翻它，同 helix（`Popup::handle_event`：那四個鍵滾浮窗，
    /// 別的鍵一按就關）。五種裏畫成散文的三種都收這四個鍵（#426）。
    info_scroll: usize,
    /// **`:diagnostics-all` 頂上那一行**：哪個語言服務器、在哪、什麽狀態。
    ///
    /// Warning: **前端寫進來的**——`Servers` 住在那一側，核心看不見它。同 `says`
    /// 那一條的理由。空着就是「還没有服務器接上」，而那與「接上了、一句話都没說」
    /// 是兩回事，`:diagnostics-all` 分得出來纔說得清。
    server_line: Option<String>,
    /// **語言服務器從什麽時候起没回話**，`None` ＝ 没在等（#426）。
    ///
    /// 給狀態行上轉圈那八個點用。Warning: **前端寫進來的**，同 `server_line` 那
    /// 一條的理由：`Servers` 住在那一側，核心看不見它。存的是**起點**而不是
    /// 「第幾格」——轉到第幾格是時間算得出來的，存它就會有兩處轉得不同步。
    server_busy_since: Option<std::time::Instant>,
    /// **This file should have a language server and has none running**: one
    /// is configured for its language, and it is not installed, would not
    /// start, or exited. The front end writes it, for the same reason as
    /// `server_busy_since`; the status line's cell draws it as a quiet `?`.
    server_missing: bool,
    /// The character the 字典 panel is about, and the answer if one has come.
    ///
    /// Three states, because three things can be true. `None`: nobody has
    /// asked. `Some(ch, None)`: asked, and the front end has not answered yet
    /// — the panel shows the character alone. `Some(ch, Some([]))`: answered,
    /// and the 拆分表 has nothing for it, which the panel has to say out loud
    /// rather than draw as an empty box.
    dictionary: Option<(String, Option<Found>)>,
    /// **The windows**: how the editing area is divided, as a tree of ids
    /// ([`crate::window::Windows`]).
    windows: crate::window::Windows,
    /// The text area the windows were last laid out in, as the front end
    /// drew it: what "as many as fit" is measured against. `None` before the
    /// first frame (and in tests), when a split is not refused.
    text_area: std::cell::Cell<Option<crate::window::Area>>,
    /// The rows at the foot of each window that are its status line, as
    /// the front end last drew them: what a window's height is counted
    /// over.
    status_rows: std::cell::Cell<u16>,
    /// What each window **other than the live one** is showing: its buffer
    /// and its place (Feature #176). The live window's state is the editor's
    /// own (`current`, `sel`, `extend`); its entry here is stale until the
    /// keys leave it, which is when it is written.
    panes: std::collections::HashMap<crate::window::WindowId, Pane>,
    /// The window that holds the keys.
    live: crate::window::WindowId,
    /// **The windows the keys have been in, the latest first**, the live one
    /// not among them. Closing a window hands the keys to the
    /// first of these still standing, as VS Code and tmux do; ids are never
    /// reused, so a closed one is only skipped.
    window_history: Vec<crate::window::WindowId>,
    /// **哪幾欄上鋪一道底紋**（`[editor] rulers`，`:rulers`，#424）。空 ＝ 一道都不鋪。
    ///
    /// 在給定的欄上鋪一道底紋（比如 80），`:rulers 80 100 120` 鋪多道。Warning: **是底紋不是綫**——一條真的竪綫
    /// 要佔一欄，那一欄就寫不了字；鋪底紋不佔地方。
    rulers: Vec<usize>,
    /// Whether the line-number band carries a ground of its own.
    number_fill: bool,
    /// Whether a quiet mark is drawn after every line that ends in a line
    /// break (`:view-line-breaks`).
    line_breaks: bool,
    /// Whether a page written to a measure stands in the middle of its window
    /// (`:view-centre`).
    centre: bool,
    /// `:view-zen`: the page alone, centred at the writing width.
    zen: bool,
    /// Whether every text window keeps its rightmost column for a scrollbar
    /// (`:view-scrollbar`).
    scrollbar: bool,
    /// Which kinds of mark the scrollbar carries (`:view-scrollbar-marks`).
    scrollbar_marks: ScrollbarMarks,
    /// Whether each Markdown or Typst window keeps its top row for the path
    /// of the heading its caret is under (`:view-heading-path`). Off until
    /// the front end says otherwise: the default is the config's.
    heading_path: bool,
    /// Whether the window with the keys has a cell past the end of a full row
    /// (the scrollbar's column, or the gap between two pages), so the caret
    /// resting after a row that fills the width stands there instead of on a
    /// row of its own. Told by the front end each time it lays the windows
    /// out.
    cell_past_the_row: std::cell::Cell<bool>,
    /// 改動條：行號旁邊那一格說不說「這一行跟 git 那一份不一樣」（#55/#298）。
    diff_gutter: bool,
    /// 每個 buffer 一份 git 逐行差，連着**算它的時候那個 revision**。
    ///
    /// 鍵是 buffer 的 id 而不是它在清單裏的位置：`:bd` 關掉一個，後面每一個都往
    /// 前挪一格，而快取要跟着那一本書走。revision 是「還用不用再喊一次 git」的
    /// 全部判準——存了兩次中間一個字没改，第二次就不再喊。
    vcs: HashMap<u64, (u64, crate::vcs::Changes)>,
    /// `HEAD` 裏那一份的正文，按 buffer 存着。取它要一個子進程，而它只在存檔、
    /// 換檔、或者 git 那邊動過的時候纔變——**每一次停手**都重取一遍就白花了。
    vcs_base: HashMap<u64, String>,
    /// 上一次**問過** git 的時候，這個 buffer 是哪個 revision。
    ///
    /// Warning: 不能拿 `vcs` 裏有没有答案當「問過了」：不在 git 倉裏的檔問出來是
    /// 「没話說」，那一條會被刪掉——於是它永遠看着像没問過，空閒的鐘就每 300
    /// 毫秒喊一次 git，喊到天亮。
    vcs_asked: HashMap<u64, u64>,
    /// **`HEAD` 上一次問的時候指着哪裏**。
    ///
    /// 提交之後檔案没變、`revision` 也没變，所以光看它們永遠不會重算——而改動條
    /// 說的正是「跟 `HEAD` 比」。見 [`crate::vcs::Changes::head_mark`]。
    vcs_head: HashMap<u64, String>,
    /// `:view-blame`: whether the cursor's line says who last committed it.
    blame_on: bool,
    /// Each buffer's blame by its id, once asked: `None` when git had nothing
    /// to say, kept so a file outside git is not asked about again until it
    /// is opened or saved.
    blame: HashMap<u64, Option<crate::blame::Blame>>,
    /// **每個路徑的真名**，問過一次就記住。
    ///
    /// 「這個檔開着没有」是按真名比的，不按拼法——`./甲.md` 與 `甲.md` 是同一個
    /// 檔。可是那個比法對**每一個**已開的緩衝都問一次文件系統，而 `R` 又對每一個
    /// 要改的檔問一次「開着没有」：三千個檔就是四百五十萬次 `realpath`。
    ///
    /// Warning: **問不出來的不記在這裏。** 盤上還没有那個檔的時候 `canonicalize` 會失敗，
    /// 而它待會兒可能就有了（`:w` 寫一個新檔）——記下來就永遠當它没有。
    canonical: RefCell<HashMap<std::path::PathBuf, std::path::PathBuf>>,
    /// **The paths found missing just now**, and when: asked again only
    /// after [`Editor::MISSING_FOR`], or at once after a save or a rename,
    /// which may have made them. A buffer never saved is looked up every
    /// turn, and the disk is not asked every turn.
    canonical_missing: RefCell<HashMap<std::path::PathBuf, std::time::Instant>>,
    /// 語言服務器說了什麽不對（#53/#54），按**路徑**存。
    ///
    /// Warning: **鍵是路徑，不是 buffer id。** 服務器說的是一個檔，而它說的時候那個檔
    /// 不一定開着——rust-analyzer 看一個 crate，報回來的多半是你還没打開的那幾
    /// 個檔。路徑收得下這些，buffer id 收不下。
    problems: crate::problem::Problems,
    /// 剛纔那個**文本對象**没找到東西（`mi(` 外面没有括號、`miw` 不在一個詞上）。
    ///
    /// Warning: 一個字的選區和「没動」在數據上**一模一樣**（`anchor == cursor` 兩者都
    /// 成立），所以操作符不能靠比較位置來判斷對象有没有命中——`wdiw`（光標停在
    /// 一個空格上）就是這麽被拒掉的。對象自己說。
    object_missed: bool,
    /// What is drawn in a paragraph's opening squares, if anything.
    indent_hint: crate::zong::IndentHint,
    /// `[editor] auto_pairs`: which brackets and quotes close themselves.
    auto_pairs: AutoPairs,
    /// `[editor] undo_steps`: whether typing in Insert is one undo step or
    /// one a sentence.
    undo_steps: UndoSteps,
    /// The key just typed stepped over a closer: typing, not a move, so the
    /// selection `i` or `a` keeps stays kept.
    stepped_over: bool,
    /// An undo or redo just put every selection back where the history kept
    /// it: the follow-the-edit net must not move them again.
    selections_restored: bool,
    /// **Where vim's `u` comes back to for the operator running**: the
    /// start of what it acts on (`oap->start`), which is not where the
    /// caret stands while the verb selects its text. [`Editor::snapshot`]
    /// takes it over the caret while it is set.
    undo_lands_at: Option<usize>,
    /// Where vim's `u` comes back to as a line and a byte column, beside
    /// [`Self::undo_lands_at`], when the column is carried onto another
    /// line ([`crate::buffer::Buffer::land_pending_at`]).
    undo_lands_bytes: Option<(usize, usize)>,
    /// The character `IndentHint::Symbol` draws there.
    indent_symbol: String,
    /// A pending count prefix, so `3w` moves three words (Helix counts).
    count: Option<usize>,
    /// The keys of the command being watched, and the revision it started at.
    ///
    /// `.` repeats the last **change**, and a change here is not one shape: it
    /// is `r` plus a character, `d` on a selection, `ms(`, `mr\"'`, a whole
    /// typing session. Rather than enumerate them, the editor watches: a
    /// command that leaves the buffer different from how it found it *was* a
    /// change, and its keys are what `.` plays back.
    edit_keys: Vec<Key>,
    /// The keys that select again what a vim Visual operator acted on,
    /// put in front of [`Self::edit_keys`] when that operator is a change.
    edit_visual: Option<Vec<Key>>,
    /// The mark being waited for is to be gone to exactly (vim's `` ` ``).
    recall_exact: bool,
    /// The `:` line was opened by vim's `:` from Visual mode.
    line_from_visual: bool,
    /// `[editor] heading_folds`: each heading folds its section.
    heading_folds: bool,
    /// `[editor] block_comment_lines`: a block comment over whole lines in
    /// prose puts its marks on lines of their own.
    block_comment_lines: bool,
    /// Which buffer the command started in, and that buffer's revision.
    ///
    /// The buffer too: after `gn` the revision belongs to a *different* file,
    /// so a pure motion looked like a change and `.` came to mean 「switch
    /// buffer」 — which for someone walking a hundred chapters is the common
    /// case.
    edit_revision: (u64, u64),
    /// The last change's keys.
    last_edit_keys: Vec<Key>,
    /// Whether the last change was made in Visual mode or on a block, so
    /// `.` repeats it over as much text and with its own count.
    last_edit_visual: bool,
    /// **Whether the command being watched went into Insert** (#413).
    edit_was_insert: bool,
    /// The last change that was a typing session — the key that went into
    /// Insert and what was typed. helix's `.` repeats this and only this
    /// (`EditorView::last_insert`); vim's repeats [`Self::last_edit_keys`].
    last_insert_keys: Vec<Key>,
    /// What the IME last committed into a `r` (§5.2.3 ②), so `.` can repeat it.
    ///
    /// The code letters are eaten by the IME and never reach [`Editor::on_key`],
    /// so replaying the keys of an IME replace replays `r` and nothing else.
    /// The text is remembered here and [`Editor::repeat_edit`] finishes it.
    last_replacement: String,
    /// The last `:s` replacement under the vim keymap, as written once its
    /// own `~` was filled in: the next one's `~` stands for it.
    last_vim_substitute: String,
    /// The last `:s` as written: its pattern, its replacement and its
    /// flags, for vim's `:&`, `&` and `g&` to run again.
    last_substitution: Option<(String, String, String)>,
    /// vim's offset of the last `/` or `?` line (`/pat/e`), which `n` and
    /// `N` keep.
    search_offset: search::SearchOffset,
    /// vim's `v` or `V` typed between an operator and its motion (`dvj`,
    /// `dVw`), which the motion takes.
    forced_motion: Option<char>,
    /// Places named by a letter, and reachable from any file (`M a`, `' a`).
    marks: HashMap<char, Spot>,
    /// Whether `.` is playing one back, so it cannot record itself.
    repeating_edit: bool,
    /// The Insert session being recorded, so `C-w` can take a word back out
    /// of it.
    insert_recording: String,
    /// **What the last Insert session typed**, vim's read-only `".`.
    last_inserted: String,
    /// What vim's Insert `C-a` put in, which `.` puts in again: by the
    /// time `.` replays the key, `".` holds the whole Insert it was part of.
    inserted_again: String,
    /// **The indent autoindent wrote and nothing typed after it** (vim's
    /// `:h autoindent`, helix's `try_restore_indent`): `Esc` or Enter on such
    /// a line takes it back out, and under vim so does leaving the line.
    /// The buffer, its revision once written, where the caret stood, how many
    /// characters, and whether `insert_recording` ends with them.
    fresh_indent: Option<(u64, u64, usize, usize, bool)>,
    /// The buffer and its revision when this Insert began, when the command
    /// that began it changed nothing first: helix takes an indent back only
    /// when the line break that wrote it is all the Insert has done.
    insert_untouched: Option<(u64, u64)>,
    /// **`5ix` 要五個 `x`** — how many *more* times the text typed in this
    /// insert session goes in when it ends (0 = once, the usual).
    ///
    /// vim's rule, and vim's alone: helix's `i` ignores a count, so this is
    /// only ever set under the vim preset.
    insert_again: usize,
    /// **出插入態的時候光標要往回退一格嗎**（照 helix 的 `restore_cursor`）。
    ///
    /// `a` 記這一格，`A`／`i`／`o` 不記——這不是我們定的，是量出來的：真的 helix 裏
    /// `append_mode` 置 `doc.restore_cursor = true`（`helix-term/src/commands.rs`）
    /// 而 `insert_at_line_end` 不置，於是 `a` `Esc` 回到最後一個字上、`A` `Esc` 停在
    /// 行尾那一格。vim 不看這一格：它的 `Esc` 無條件往左退一格。
    restore_caret: bool,
    /// **The block `C-v` has up**, under the vim keymap (see
    /// `editor/block.rs`). `None` the rest of the time.
    block: Option<block::Block>,
    /// What a block's `I`, `A` or `c` copies to the other lines on `Esc`.
    block_insert: Option<block::BlockInsert>,
    /// The block and operator that insert began with, for `.`.
    block_op: Option<(block::Size, char)>,
    /// A block's `r`, waiting for its character.
    block_replace: bool,
    /// The keys `.` will play for the block change just finished.
    block_repeat: Option<Vec<crate::input::Key>>,
    /// **The register holds a block**: `p` puts it back one piece a line.
    /// Any other store clears it.
    register_block: bool,
    /// **How many columns wide the block in the register is**: a piece from
    /// a short line is narrower, and `p` pads it out to this where text
    /// follows (vim's `y_width`).
    register_block_width: usize,
    /// **The named and numbered registers that hold a block**, each with its
    /// width: `"cy` and `"0`/`"1`/`"-` of a block put it back as one, as
    /// the unnamed register's [`Self::register_block`] does. Any other
    /// write to the register clears its entry.
    block_registers: HashMap<char, usize>,
    /// The registers holding a charwise Visual yank that ends in a line
    /// break (`v$y`), `"` for the unnamed one: vim pastes those as text, not
    /// as lines.
    charwise_breaks: std::collections::HashSet<char>,
    /// Whether linewise Visual (`V`) was on when this key arrived: the key's
    /// own arm spends [`Self::vim_lines`] before the text is stored.
    lines_at_key: bool,
    /// **This insert keeps the selection ahead of the caret** — the one `i`
    /// opened under the helix keymap (measured against helix 25.07.1: `w` `i` `X` `Esc` leaves `foo ` selected after the `X`).
    ///
    /// The anchor is the selection's *exclusive* far end while typing, so the
    /// half-open span the insert-mode page draws is exactly the selection;
    /// [`Editor::step_back_out_of_insert`] turns it back into the last
    /// character. Typing in front shifts it ([`Editor::insert_str`]); a
    /// deletion or a move is carried by [`Editor::insert_key_carrying_the_tail`].
    insert_keeps_tail: bool,
    /// **The selection in Insert mode is one the Windows keys made**
    /// (`windows_keys.rs`): what is typed replaces it. It holds only while
    /// the two ends differ.
    windows_selecting: bool,
    /// **這一趟插入要留住錨點**——`a` 開的那一種（照 helix）。
    ///
    /// helix 的光標本來就是一個寬度 1 的選區，而 `a` 說的是「在**選區**後面插入」
    /// （`book/src/keymap.md`：Insert after selection）：它把頭往前推一格，插入點
    /// 落在選區**裏面**，於是打進去的字自然被圈進來。打完 `Esc`，剛寫的那一段就是
    /// 選區，下一個動作直接作用在它上面——這是 selection → action 那個模型的回報。
    /// helix 自己的測試釘着：`("#[foo|]#", "abar<esc>", "#[foobar|]#")`。
    keep_anchor_while_inserting: bool,
    /// **vim 的 `R`：打一個字蓋一個字**（只在 vim 鍵位下）。
    ///
    /// 不是一個新的 `Mode`：`Mode` 上有幾十處窮盡的 `match`，而這一件事只在
    /// 「文字落進緩衝區」那一個漏斗上分岔（[`Editor::insert_str`]），退格那一處
    /// 再分一次。狀態欄那一格由 [`Editor::mode_label`] 問它，報 `REP`。
    /// **延伸關掉那一刻的那一段**，`gv` 拿它重選（vim）。
    /// **背景跑着的那一趟搜索**（§5.93）。
    searching: Option<Searching>,
    /// 正在長的那張挑選器名單——見 [`Filling`]。
    filling: Option<Filling>,
    /// 這一趟搜索走不走背景——只有 `run_owed_search` 撥上去，見那裏。
    in_the_background: bool,
    /// 第幾趟。新的一趟把它加一，舊線程交回來的一概丟掉。
    search_generation: u64,
    /// **走查走到哪了**（§5.101）。三條走查路（管道、前景、背景）都
    /// 往它寫，畫面和命令行各按自己的節拍讀。
    search_progress: std::sync::Arc<Progress>,
    /// **插入態的 `C-o`：做一個 Normal 命令就回來**（vim）。
    ///
    /// 記的是「回哪一個模式」，不是一個布爾——將來若有第二種進得去的模式，這一格
    /// 不用改。按下去先回 Normal；那一鍵走完，`on_key` 的出口把模式放回來。
    one_normal_key: Option<crate::input::Mode>,
    /// The mode a `:`, `/` or `?` line begun by Insert's `C-o` goes back to
    /// when it ends ([`Self::go_back_after_the_line`]).
    back_after_the_line: Option<crate::input::Mode>,
    /// The line `C-o` was pressed on when the cursor stood past its last
    /// character (vim's `ins_at_eol`): coming back on that line's last
    /// character puts the cursor past it again.
    one_normal_eol: Option<usize>,
    overwriting: bool,
    /// 蓋掉的字，一個進去的字一格——原處没有字（蓋到行尾外面去了）就是 `None`。
    /// 退格照這張單子倒着還回去，同 vim。
    overwritten: Vec<Overwrote>,
    /// Whether the insert was opened with `o` (`Some(true)`) or `O`
    /// (`Some(false)`) — those repeat 「a new line, and this on it」, not just
    /// the text.
    insert_opened: Option<bool>,
    /// The last `f`/`t`/`F`/`T`, replayed by `A-.`.
    last_find: Option<(FindKind, char)>,
    /// Columns of indentation added by `>` and removed by `<`.
    indent_width_global: usize,
    /// What Tab types in Insert mode — spaces, or a TAB (Shift-Tab the other).
    tab_spaces_global: bool,
    /// Set by `:yume-annotation`, cleared once the TUI has passed it to the
    /// IME. The core owns no IME, so a command that configures one leaves a
    /// request here rather than reaching across the layers. The inner `None`
    /// asks which mode is in force.
    annotation_request: Option<Option<String>>,
    /// A pending `:scheme` request, waiting for the front end to reach the IME.
    scheme_request: Option<String>,
    /// **這一趟的項目根。** 會話檔名是它的哈希，所以名字本身要另記一份——
    /// 見 `session.rs` 的 `PROJECTS_FILE`。
    session_root: Option<PathBuf>,
    /// **換到那個項目去接着幹**。
    ///
    /// 核心答不了這一件：yumete 是終端裏的一個進程，換項目就是換工作路徑，而
    /// 工作路徑、項目配置、`:grep` 的範圍、LSP 全掛在進程上。所以核心只把
    /// 「去哪」放在這裏，前端收拾乾淨（存會話、救草稿、還原終端），`chdir`
    /// 過去，再 `exec` 它自己——進程被換掉，終端上直接就是那邊的 yumete，一個
    /// 回車都不用按。
    reopen_request: Option<PathBuf>,
    /// **`:info` 在等前端把那一頁擺出來**。
    ///
    /// 同 `scheme_request`：表上有一行只有前端答得出來（哪幾個語言服務器在看着這
    /// 一份），所以核心把表排好，前端填那一格再開。
    file_info_request: bool,
    /// **正在填的那一次調用的簽名**（`textDocument/signatureHelp`）：每一個
    /// 重載、畫的是哪一個、畫成什麼樣（見 [`page::SignatureFloat`]）。出插入態、
    /// 服務器說光標離開了那一次調用、按 `Esc` 都把它丟掉。
    signature: Option<page::SignatureFloat>,
    /// 簽名那一問在等前端發（`(` 和 `,` 按下去的時候放進來）。
    signature_query: Option<(std::path::PathBuf, usize, usize)>,
    /// 剛剛拿哪一處問過簽名——回空的話要在同一處補問一句 hover。
    signature_asked_at: Option<(std::path::PathBuf, usize, usize)>,
    /// 問簽名的那一下，那個 `(`（或 `,`）在第幾格、是哪一個字。
    ///
    /// 那一格不再是它了，浮著的那一則就是上一次調用的答案（見 `signature_here`）。
    signature_on: Option<usize>,
    /// 那一句補問的 hover，等前端取走（見 `show_signature`）。
    signature_doc_query: Option<(std::path::PathBuf, usize, usize)>,
    /// **When to ask for the signature again**: 120 ms after the
    /// last edit or caret move while one is up, as helix and VS Code do.
    signature_due: Option<std::time::Instant>,
    /// The question out is one of those, or the one asked on entering Insert:
    /// an empty answer closes the signature instead of falling back to hover.
    signature_again: bool,
    /// **Each language server's own trigger characters** (`signatureHelp
    /// Provider.triggerCharacters`), by language. `(` and `,` until one says.
    signature_triggers: HashMap<String, Vec<String>>,
    /// A view line is being replayed: see [`Editor::execute_quietly`].
    quiet_view: bool,
    /// A pending `:theme`, waiting for the front end that owns the palette.
    theme_request: Option<(Option<String>, Option<crate::command::Mood>)>,
    /// The values now of the settings the front end holds, for the key
    /// menus to show (`menu_values.rs`).
    front_values: HashMap<&'static str, String>,
    /// The theme and fill requests standing came from a replayed session, so
    /// the front end answers them without a word of its own: the status line
    /// is the resume's, not the theme's name.
    theme_replayed: bool,
    /// **命令行打到一半就看得見的那一條**（照 helix 的三個 prompt 事件）。前端每幀取一次。
    trial: Option<Trial>,
    /// 眼下有没有一條預覽在場——退出去的時候要不要還原，問的是它。
    previewing: bool,
    /// Text waiting to be put on the system clipboard, which only the front end
    /// can reach (it owns the terminal).
    clipboard_request: Option<String>,
    /// A pending read *from* the system clipboard, and whether the text goes
    /// after the selection or before it.
    ///
    /// A request rather than a call, like the IME's: reading the clipboard
    /// means asking the platform, and the core has no platform. Writing goes
    /// out through the terminal itself (OSC 52), but almost every terminal
    /// refuses to *read* that way, so this one really does need the front end.
    clipboard_read: Option<Pasting>,
    /// **開粘貼面板那一刻問一次系統剪貼板**，為的是右邊那半扇畫得出東西。
    ///
    /// Warning: **一扇一次，不是一格一次。** 只有前端讀得了系統剪貼板，而讀一次是
    /// `pbpaste` 一個行程——高亮每挪一格就讀，那是把一個有副作用的動作綁在方向
    /// 鍵上。所以問的時機是面板開那一下，答案存着，面板關了就扔。
    clipboard_peek: bool,
    /// 上一次問來的那一份，`None` ＝ 還没答或者讀不着。
    clipboard_seen: Option<String>,
    /// How much of the result is shown: the source, the source coloured, or
    /// the page with the markup taken off it.
    render: Render,
    /// The numeric argument of the sequence being typed — `g3d`'s 3, `g2-5d`'s
    /// 2 and 5, `t1,5,9s`'s three columns. See [`Sequence`].
    sequence: Option<Sequence>,
    /// The columns a sort has been told about so far, 1-based, `true` for
    /// descending — `t1a2d8a` is three of them, waiting for its `s`.
    ///
    /// **A prefix-free grammar**: in `t1s2S8s` the very first `s` would
    /// already be a whole command, so a multi-column sort could not be typed
    /// at all. `a`/`d` close a column
    /// without asking for anything to happen, and `s` is the one key that acts.
    sort_keys: Vec<(usize, bool)>,
    /// Whether the move that just happened was a **jump** — a search hit, a
    /// mark, `gg`, `:42` — rather than a step. Where the page puts it is
    /// [`Centring`]'s question.
    jumped: bool,
    /// Whether helix's page centres the move that just happened ([`Centring`]).
    centring: Option<Centring>,
    /// 光標上一幀坐在第幾行——見 [`Editor::sat_at`]。
    sat_at: std::cell::Cell<Option<usize>>,
    /// The scrolloff the page was last drawn with, for the scrolls that push
    /// the cursor in by it (`zj`, `C-f`).
    scrolloff_seen: std::cell::Cell<usize>,
    /// The scrolloff the config asks for, before a short page halves it:
    /// vim keeps half the window above the cursor but rounds the half below
    /// up (`note_scrolloff`).
    scrolloff_asked: std::cell::Cell<Option<usize>>,
    /// Where the cursor was, and the text's revision, when a scroll last
    /// placed the page: until either changes, vim's page stays where the
    /// scroll left it.
    scrolled_at: std::cell::Cell<Option<(usize, u64)>>,
    /// The page's sideways scroll as last drawn: the columns off its left
    /// and the columns of text it shows (`note_sideways`).
    side_seen: std::cell::Cell<(usize, usize)>,
    /// How many rows the float on screen can still scroll, as last drawn:
    /// `None` when the front end could not measure it (`note_float_room`).
    float_room: std::cell::Cell<Option<usize>>,
    /// The same for the 信息 panel in a sidebar (`note_sidebar_room`).
    sidebar_room: std::cell::Cell<Option<usize>>,
    /// The gutter's columns beside the page: vim's `zH` `zL` halve the
    /// window with them.
    side_gutter: std::cell::Cell<usize>,
    /// The sideways scroll a key asked for, taken by the next frame.
    side_aim: std::cell::Cell<Option<usize>>,
    /// **`z` 那一層要把光標放在第幾行**（`zz`/`zt`/`zb`）。
    ///
    /// Warning: **這個編輯器没有 viewport。** `Editor::scroll` 的文檔自己寫着：它移的是光標，
    /// 不是視圖——視圖自己滾了，下一幀光標要留在屏幕上的時候會被拉回去。視口住在 TUI
    /// 那一側（`Seats`）。
    ///
    /// 所以 `zz` 不是「滾動」，是**往 [`Editor::page_inset`] 上加一次覆蓋**：那一支本來
    /// 就在回答「光標該坐在頁面第幾行」（跳轉落中間、打字機模式居中都走它）。
    ///
    /// Warning: **一次性的，和 `jumped` 同一套**：按下去的時候立起來，下一個鍵按下去的時候
    /// （`on_key` 開頭）放倒。中間那一幀已經畫過了，視口就停在那裏——再下一幀
    /// `page_inset` 回 `None`（光標舒舒服服在頁面上），没人會把它拉回去。
    aim: Option<Aim>,
    /// **The same, for a window without the keys** that the wheel scrolled
    /// where it stands ([`Editor::scroll_window`]): the row its caret sits
    /// on, which its page is drawn around as the live window's page is
    /// drawn around [`Self::aim`], and dropped with it at the next key.
    pane_aims: HashMap<crate::window::WindowId, Aim>,
    /// A pending `:format` or `:run <name>`, waiting for the front end — the
    /// editor knows *what* was asked for and the front end knows how to run a
    /// program.
    language_run: Option<LanguageRun>,
    /// A pending `:preview`, waiting for the front end — starting a typesetter
    /// is running a program, which only the front end can do.
    preview_request: Option<Preview>,
    /// Where the typesetter that **is running** put its page.
    ///
    /// A preview server is a thing with a life of its own: it holds a port and
    /// a few hundred megabytes for as long as it runs. The editor knows it is
    /// there so it can say so on the status bar, hand the address back when
    /// asked, and refuse to start a second one.
    preview_at: Option<String>,
    /// **The preview the browser shows**, by its tab's id: the same
    /// following or locked preview a window shows, drawn by the typesetter's
    /// own page in the browser. The front end starts, moves and stops what
    /// serves it to match.
    browser: Option<u64>,
    /// **The Typst books worked out so far** — see [`books`].
    books: RefCell<books::Books>,
    /// **What the previews were last steered by** ([`Self::steer_previews`]):
    /// while it is the same, they stand where they belong.
    steered: Option<u64>,
    /// How many times a buffer's document was worked out, for the tests
    /// that count it.
    #[cfg(test)]
    documents_asked: std::cell::Cell<usize>,
    /// **What draws a TeX formula for `:export html`**, handed
    /// over by the front end, where RaTeX lives. `None` leaves `$…$` as
    /// written.
    formula_painter: Option<crate::export::Painter>,
    /// **How the Markdown preview draws a text**, for
    /// `:export-as-preview`: handed over by the front end, which owns the
    /// theme and the preview's fonts. `None` until it is.
    preview_look: Option<crate::as_preview::Looker>,
    /// **How the Markdown preview is drawn as a PDF**, for
    /// `:export-as-preview pdf`: handed over by the front end, which owns
    /// the layout. `None` until it is.
    preview_pdf: Option<crate::as_preview::PdfMaker>,
    /// **A PDF being typeset for `:export-as-preview`**, on a
    /// thread of its own.
    typesetting: Option<files::Typesetting>,
    /// How big a page window draws the page (`:preview-fit`).
    preview_fit: PreviewFit,
    /// Whether the page is drawn in the theme's colours rather than as
    /// printed (`:preview-theme`, `[editor] preview_theme`).
    preview_theme: bool,
    /// Whether the Markdown preview is set vertically while the text window
    /// is (`:preview-vertical`, `[editor] preview_vertical`).
    preview_vertical: bool,
    /// The fonts the Markdown preview is set in (`[editor]
    /// preview_font_family`); empty, the export's.
    preview_fonts: String,
    /// The scroll keys pressed in a page window, for the front end.
    page_steps: Vec<PageStep>,
    /// A count typed in a page window, for `G` and `gg` (`5G`).
    page_count: Option<usize>,
    /// A count typed in a sidebar under vim, for the `C-w` after it.
    sidebar_count: Option<usize>,
    /// The first `g` of a `gg` in a page window.
    page_g: bool,
    /// The first `Z` of vim's `ZZ` or `ZQ` in a preview.
    page_z: bool,
    /// A link the reader followed to a page on the web (`gL`), waiting for
    /// the front end — only it can hand a URL to the machine, and only ever as
    /// one argument to `open`/`xdg-open`.
    open_request: Option<String>,
    /// A pending `:sh` or `:!`, waiting for the front end.
    shell_request: Option<Shell>,
    /// `C-z` was pressed: the front end gives the terminal back to the
    /// shell until `fg` (helix's `suspend`).
    suspend_request: bool,
    /// The last command `:!` ran, after its own `!` were replaced: what the
    /// next `!` stands for (vim's rule).
    last_bang: Option<String>,
    /// **Where a pipe's output goes back**, read when the command was asked
    /// for: vim leaves Visual mode before the answer comes, and the
    /// selection then is one character. Held with the buffer and its
    /// revision, so an answer for text that has since changed is not put in.
    pipe_at: Option<PipeAt>,
    /// The grid this file is being read as, when a schema says it is a table.
    ///
    /// A view, never a copy: the text stays the truth, and this only says how
    /// to find the cells in it.
    ///
    /// **Which table, not which level** (#283). It answers 「where are the
    /// cells around the cursor」, and that is discovered per buffer — every
    /// open clears it, and walking out of a guessed block clears it. What the
    /// *reader asked for* is [`Editor::table_level`], which survives all of
    /// that because a preference that clears itself is not a preference.
    ///
    /// **The live window's.** Every other window keeps its own in its
    /// [`Pane`] and is drawn from it ([`Editor::table`]).
    table: Option<TableView>,
    /// The one thing opening a file had to say, kept apart from the status.
    ///
    /// **Because the front end wipes the status on its way out of setup**, and
    /// cannot tell 「本檔案格式似乎是 Tab 分欄」 (#380) apart from the chatter
    /// that wipe exists to remove. Set only by a door that guessed, taken by
    /// whoever draws the first frame, and never twice.
    open_notice: Option<String>,
    /// How much of a table is drawn — the reader's standing answer (#283).
    ///
    /// Untouched by opening a file, by walking out of a table, by there being
    /// no table at all. `TableLevel::Basic` in a file with no table draws the
    /// same page `Off` does, to the character, because every gate below asks
    /// `table_here()` first — which is what makes it safe as the factory
    /// value, and what lets `:render` assign it without knowing anything about
    /// the file.
    table_level: TableLevel,
    /// Whether the detail panel is wanted — **`None` until somebody says**.
    ///
    /// It only appears where there is something to say, so this is "show it
    /// when there is", not "show it". And where it opens unasked depends on
    /// where the reader is standing: a level that folds cells away (全, 全窗)
    /// needs it, because it is then the way to read one whole; 基本 folds
    /// nothing, so the panel would be repeating what is already on the page
    /// while taking a fifth of the width to do it: at 基本 (`t b`) it does not
    /// open by default.
    ///
    /// `t i` writes an answer here and that answer outlives the level — the
    /// same bargain `t w` makes about folding: what the reader asked for is
    /// not something a change of level may quietly undo.
    show_detail: Option<bool>,
    /// Whether the grid's edit guard is lifted for the operation in hand.
    table_bypass: std::cell::Cell<bool>,
    /// Where buffers with no file keep their recovery copies.
    drafts_dir: Option<PathBuf>,
    /// Whether a recovery copy left on disk is offered: false for `--shot`,
    /// whose frame must not depend on what a crash left on this machine.
    reads_drafts: bool,
    /// **這一份是哪一版**——`:version` 要印它。
    ///
    /// 前端告訴核心的，同 [`Editor::keep_drafts_in`]：版本號是構建期塞進可執行檔的
    /// （`YUMETE_VERSION`），核心編譯的時候還不知道。
    build: String,
    /// **全局配置那個檔，和數據目錄**——`:version` 要印它們。
    ///
    /// Warning: **也是前端告訴的。** 這兩個走 XDG，而 `yumete-core` 有意不依賴
    /// `yumete-config`——「只有前端知道數據目錄在哪」（`main.rs` 那一段註釋）。
    /// 項目那一份不在這裏：核心自己認得 `.yumete` 這個記號（見 `project_root`），
    /// 算得出來。
    /// **這一次是空手打開的，還没人動過**——開場屏畫不畫看它。
    ///
    /// 前端在啓動時說一句（它纔知道命令行上有没有給檔名）；一有東西寫進緩衝區、
    /// 或者開了一個檔，就自己滅掉。
    opened_empty: bool,
    /// **開場屏底下那一句**——現在只有「用的是哪一套鍵位」。空着就不畫。
    start_note: String,
    where_config: Option<PathBuf>,
    where_data: Option<PathBuf>,
    /// Where keys come from, for the two hints an unbound key may give
    /// (`key_sources`).
    key_sources: key_sources::KeySources,
    /// The hint the last key gave and what it was given for, so the rest of
    /// a burst keeps it up; taken into [`Self::key_hint_before`] at each key.
    key_hint_shown: Option<(key_sources::KeyHint, String)>,
    key_hint_before: Option<(key_sources::KeyHint, String)>,
    /// `[editor] remember` / `--private`: whether `places.txt`,
    /// `projects.txt` and the session are read and written at all.
    remembers: bool,
    /// `[editor] history`: whether a save keeps a version of the file
    /// (local history, `versions`). Only while [`Self::remembers`] too:
    /// `--private` and `--shot` keep nothing.
    keeps_history: bool,
    /// The second local history takes as the time, held still by a test;
    /// `None` reads the system clock.
    history_clock: Option<i64>,
    /// Whether a version that could not be kept has been said already —
    /// once a session, as the recovery copy's failure is.
    history_warned: bool,
    /// How the open `:history` picker reads its rows.
    history_mode: crate::versions::HistoryMode,
    /// **The commits the open `:history` picker lists**: a commit row
    /// carries its hash, and the rest — the version before it, who wrote
    /// it, the whole message — is asked here.
    history_commits: Vec<crate::vcs::Commit>,
    /// **The commits the open revision picker lists** (bare
    /// `:git-changed`): a row carries its hash, and who wrote it and the
    /// whole message are asked here for the preview's head.
    revision_commits: Vec<crate::vcs::Commit>,
    /// **The whole message of the revision row previewed last**, by its
    /// hash: the list holds first lines only, and a message is read from git
    /// once, when its row is first under the highlight.
    revision_message: RefCell<Option<(String, String)>>,
    /// **The buffer the `:history` list was made of.** A list is of one
    /// file: every row of it — a saved version, an unsaved state, a commit —
    /// is read, opened and put back only while the keys are in that file.
    history_of: Option<u64>,
    /// How the row under the highlight reads, kept until the highlight, the
    /// reading or the buffer's text changes ([`versions::Reading`]).
    history_read: RefCell<Option<(String, std::rc::Rc<versions::Reading>)>>,
    /// **The revision `Space B` comes back to**: the base of the
    /// changed-files list opened last, and the file opened from it last.
    compared: Option<revisions::Compared>,
    /// What the revision row under the highlight lists, kept by its base
    /// while the highlight stays ([`revisions::FilesOf`]).
    revision_files: RefCell<Option<(String, revisions::FilesOf)>>,
    /// The selection `mr` set aside while it shows the pair it found
    /// (helix's `surround_replace`); the next key puts it back.
    surround_shown: Option<crate::selection::Selections>,
    /// The name vim-surround's `t` or `f` is asking for on the value line,
    /// and what it is for; the answer is the editor's, not a front end's.
    surround_asking: Option<surround::SurroundAsk>,
    /// What the pair waited for goes around: the text, its lines, or a
    /// block's pieces (vim-surround's `ysj`, `yS`, `VS`, `C-v S`).
    surround_around: surround::Around,
    /// The data directory, for the global word list. Set by the front end.
    data_dir: Option<PathBuf>,
    /// Where this project's session is remembered — which files were open and
    /// where the cursor was in each.
    session_file: Option<PathBuf>,
    /// The view the front end asked the session to keep: `:` commands such as
    /// `theme heibai`, written beside the session (see `save_session`).
    /// `None`: nobody asked, and the view file is left as it is.
    session_view: Option<Vec<String>>,
    /// The layout a grid turned the page away from, so leaving gives it back.
    turned_for_table: Option<Layout>,
    /// The side-by-side view of two texts (#518), when one is open.
    diff_view: Option<diff_view::DiffView>,
    /// The file `:diff-mark` set aside to be compared with.
    diff_marked: Option<diff_view::DiffMark>,
    /// `:diff-fold`: a side-by-side view folds its long unchanged runs away.
    diff_fold: bool,
    /// Where the cursor was before each far jump, and how far back we have
    /// walked through them.
    /// A gap between 縱 set at runtime, overriding the config's.
    ///
    /// Its own setting, and nothing else's.
    zong_gap: Option<usize>,
    /// Which 縱 and rows keep the margin lane (`:view-margin`).
    margin: yumete_cjk::Margin,
    /// Whether every 句 opens a 縱 of its own (`:view-sentence`, Feature #237).
    sentences: bool,
    /// How many squares open a paragraph (首行縮進), as configured.
    indent: usize,
    /// Whether the blank line between two indented paragraphs comes off the
    /// page — 全 only (#283).
    ///
    /// The indent itself is 中階: two squares *added* at the head of a
    /// paragraph, and every character the writer typed still there. Folding
    /// the blank line the indent stands in for is the 全 half of the same
    /// idea, and 中階 does not fold.
    indent_folds: bool,
    /// Whether a cell wider than [`crate::mdtable::MAX_COLUMN`] has its tail
    /// folded away — `t w` is the switch (#283).
    ///
    /// Off, the columns go to their natural width and run off the side of the
    /// window, which is what the reader asks for when a cell is the thing
    /// being read rather than scanned — the reason this is a switch and not a
    /// constant.
    ///
    /// **`None` is 「nobody has said」**, and the place answers for itself:
    /// the 全 page folds, 基本 does not (「`basic` 不藏、不摺、不替換」), and
    /// the `t t` grid caps at its own width wherever it is opened from. `t w`
    /// writes a `Some`, and from then on the reader's answer travels with them
    /// — a bare `bool` could not hold both 「基本 folds nothing unasked」 and
    /// 「基本 folds when asked」, which is the whole of the question.
    cell_folds: Option<CellWidth>,
    /// Whether this key **meant** to go to another table — `t ]` and `t [`.
    ///
    /// 全窗表格 holds the cursor to the table it is showing
    /// ([`Editor::hold_the_pane`]), and the two keys whose whole job is to
    /// leave for the next one would otherwise be held with everything else.
    /// A one-shot, cleared at the end of every key: 「this move was asked
    /// for」 is about the key that is being handled, not about the editor.
    crossed_tables: bool,
    /// How many pages the vertical page is cut into, one above the other (段組).
    pages_vertical: usize,
    /// How many pages the horizontal page is cut into, side by side.
    pages_horizontal: usize,
    /// How many of those the window has room for this frame.
    pages_on_screen: usize,
    /// What the last `Enter` search found, **and which document it found it
    /// in** (Feature #191).
    ///
    /// A bare `Vec<(usize, usize)>` of char offsets is the most dangerous
    /// thing this editor can hold: it survived a buffer switch and an edit,
    /// while `n` and `N` belonged to it, so 「第 3/78 處」 could be said about a
    /// character in a file that was never searched — and the next `d` deleted
    /// it. The rule the marks and the jump list already follow, applied here:
    /// **a stored position names the buffer it is in**, and a revision that
    /// has moved means the answer is gone rather than wrong.
    hits: Option<Hits>,

    /// **This window's jump list** (`C-o`/`C-i`): each other window keeps its
    /// own in its [`Pane`], as helix keeps one per view and vim one per
    /// window.
    jumps: Vec<Jump>,
    jump_at: usize,
    /// **The tabs this window has shown**, the newest last (helix's
    /// `docs_access_history`): where it goes back to when its tab
    /// is closed. Each other window keeps its own in its [`Pane`].
    seen_here: Vec<u64>,
    /// The buffer was switched during this key: the place it opened at is
    /// not a place anyone jumped from.
    just_switched: bool,
    /// `C-o`/`C-i` are switching buffers themselves, and note nothing.
    walking_jumps: bool,
    /// Which line holds the row with each key, and what the document looked
    /// like when that was worked out.
    ///
    /// Without it, drawing the detail panel would scan the whole file once per
    /// component of the cell under the cursor — three passes over eight
    /// megabytes, every frame. Keyed by revision, so an edit rebuilds it and a
    /// stale index can never send anybody to the wrong row.
    key_index: RefCell<Option<KeyIndex>>,
    /// What Ruby mode is editing the reading of.
    ruby_target: Option<RubyTarget>,
    /// What the command row says before a value being typed (`Mode::Value`).
    value_label: String,
    /// **The value line takes keys as they are, no IME**: the
    /// settings panel's `:` line, a command as the editor's own `:` is.
    value_plain: bool,
    /// **The value line is a search through text**, so it opens in whatever
    /// 中/英 the writer was in, as `/` does, rather than in 英.
    value_keeps_language: bool,
    /// The value typed, handed back: `Some(text)` on Enter, `None` on Esc.
    value_answer: Option<Option<String>>,
    /// How many half-width characters share a slot in vertical layout (緃中横);
    /// `0` for none.
    tatechuyoko: usize,
    /// Whether 句讀 hang in the margin (標點旁置).
    hanging: bool,
    /// **How `:export` sets a page**: the `[export]` settings,
    /// which the words of one `:export` override for that export. Nothing
    /// of the editing window's — its layout, its hanging, its 縱 length, its
    /// ruby — reaches an export.
    export: crate::export::Settings,
    /// The other work area, while it is being drawn (#281). See [`Viewing`].
    viewing: Cell<Option<Viewing>>,
    /// The wrap width a window being peeked at should fold to — its own
    /// width, not the live window's (windows beside each other).
    viewing_wrap: Cell<Option<usize>>,
    /// The question the editor has stopped to ask, if it has (#295).
    query: Option<Query>,
    /// **A question nobody asked for has not been drawn yet**
    /// ([`Editor::ask_about_a_project_program`]): until the front end says
    /// it has ([`Editor::the_question_was_seen`]), no key answers it.
    query_unseen: bool,
    /// One write may go through with the oversize gate already answered (#306).
    /// Set only for the duration of the write the reader said 「yes」 to.
    oversize_answered: bool,
    /// Files on the command line that could not be told, waiting for the
    /// encoding picker the one before them has open.
    encodings_to_ask: Vec<crate::encoding::Undecided>,
    /// End-of-line diagnostics: the least severity drawn after a line —
    /// `Warn` for basic, `Hint` for full, `None` for off (the factory value:
    /// a grammar checker has something to say on nearly every line of prose).
    end_of_line_diagnostics: Option<crate::problem::Severity>,
    /// Whether vim modelines are read (`[editor] modeline`).
    modeline: bool,
    /// Whether `.editorconfig` files are read (`[editor] editorconfig`).
    editorconfig: bool,
    /// The last folder looked in for them, when there is one. The tests'
    /// own folder, so that no file above it is read.
    editorconfig_stop: Option<std::path::PathBuf>,
    /// Word ranges already worked out, per line, against a hash of that line.
    segment_memo: memo::LineMemo<Vec<(usize, usize)>>,
    /// 平仄 in the margin (Feature #247), and the answers already worked out.
    ///
    /// A drawing setting, like [`Self::focus`]: it changes what is in the
    /// margin beside the writing and never what the writing is.
    meter: bool,
    meter_memo: memo::LineMemo<Vec<crate::meter::Mark>>,
    /// Inline notes on the marks a Chinese manuscript got wrong (#248), and
    /// the answers already worked out.
    ///
    /// The first producer of [virtual text](crate::drawn) that is neither the
    /// writer's own typing nor a table's geometry: the editor saying something
    /// *about* the text, in the text's own place, as it is written.
    notes: bool,
    note_memo: memo::LineMemo<Vec<crate::drawn::Run>>,
    /// **製表符把格寬補到哪裏，算過就記著**。
    ///
    /// 量出來的：一行 47 萬字、裏面有 97 個製表符的檔，一幀 0.43 秒；同樣長、同樣
    /// 內容、**一個製表符也没有**的是 0.04 秒。差別在於：那一支要把整行走一遍字簇
    /// 才算得出每一個製表符的列，而折行每量一行就問一次——十幾行就是十幾遍。
    /// 答案只跟著正文與那幾個輸入變，所以記起來就是一次改動算一遍。
    tab_memo: memo::LineMemo<Vec<crate::drawn::Run>>,
    /// **一行的前綴寬度索引，算過就記着**。見 [`crate::wrap::Widths`]。
    ///
    /// 量出來的：一行 1242 萬字、折行關掉的檔上，光標在行尾按一下 `h` 要 223 ms
    /// （行首 5.5 ms）。`crate::wrap::position` 一幀問四五次，每一次都把光標前面
    /// 那一整段逐字素走一遍，而「不折行的一行就是一段」正是那一段最長的時候。
    ///
    /// 戳裏除了 revision 還有 [`yumete_cjk::ambiguous_is_wide`]：那是個進程全局，
    /// 一翻 `—` `…` 這一類字就從一格變兩格，而索引記的正是格數。
    width_memo: memo::LineMemo<std::rc::Rc<crate::wrap::Widths>>,
    /// Which lines are folded away, against the buffer they were worked out
    /// for. One pass over the file per edit — the answer is not line-local (a
    /// blank line inside a fence is code, not a paragraph break), and asking
    /// per line would walk the document once per line.
    fold_cache: RefCell<Option<FoldMap>>,
    /// The folds of the window and buffer in view, worked out
    /// once per change; see [`folds`].
    fold_view: RefCell<Option<folds::FoldView>>,
    /// Moves on whenever a fold opens, closes, comes or goes.
    fold_generation: u64,
    /// Set by vim's jumps (`G`, `gg`, `:N`, `C-o`, `C-i`) and the fold
    /// keys: a cursor landing inside a closed fold leaves it closed.
    fold_stays_closed: bool,
    /// Where a jump into a closed fold meant to go — buffer, the fold's
    /// first line, the place — for `zo` to put the cursor back there.
    fold_return: Option<(u64, usize, usize)>,
    /// The columns a fold's line fills, as the front end last said.
    fold_width: std::cell::Cell<usize>,
    /// **How wide the grid drew each column of its table**, as the front end
    /// last said, with the table's first row to say which table: what a
    /// wrapped cell's rows are cut at (`cell_rows`). Unsaid, the cap.
    drawn_columns: std::cell::RefCell<Option<(usize, Vec<usize>)>>,
    /// The Markdown runs of each paragraph, cached the same way and for the
    /// same reason: the renderer asks for every paragraph on screen, every
    /// frame, and the answer only changes when the paragraph does.
    /// Keyed by the buffer's **id** and the line — the key every line memo
    /// uses (#348), because a bare `line` would say that line 3 of every file
    /// is the same line: `*強調*` in a Markdown chapter would come back as
    /// emphasis in a `:syntax text` manuscript that holds the same words.
    markup_memo: memo::LineMemo<Vec<crate::markdown::Span>>,
    /// The readings laid out on each paragraph, cached the same way.
    ///
    /// **Everything that draws a page asks this, and so does the wrap** — a
    /// reading comes off the page where it is laid out, so it decides where a
    /// row breaks, and `crate::wrap` asks it two to five times a keystroke.
    /// Reading it costs the paragraph materialised into characters and walked
    /// once, which on a chapter written as one 1,000,000-character paragraph
    /// was 2.6 ms an ask and 13 ms of every `j` (#315).
    ruby_memo: memo::LineMemo<Vec<crate::ruby::Ruby>>,
    /// The block of every line, against the buffer it was worked out for and
    /// that buffer's revision.
    block_cache: RefCell<Option<BlockCache>>,
    /// The lines of a Typst file that begin inside an open bracket, and what
    /// they begin inside, in line order — written by the same walk as
    /// `block_cache` and good for as long as it is.
    typst_frames: RefCell<Vec<(usize, std::rc::Rc<[crate::markdown::typst::Frame]>)>>,
    /// What the last block scan of a Typst file read, line by line, for the
    /// next scan to start from where the text changed.
    typst_scan: RefCell<Option<render::TypstScan>>,
    /// The lines a Typst manuscript may be cut before into pieces, in order —
    /// written by the same walk as `block_cache`.
    typst_cuts: RefCell<std::rc::Rc<Vec<usize>>>,
    /// Whether fenced code is coloured by its own grammar (#420, `:view-code`).
    code_colours: bool,
    /// **一行長過多少字就不上色**（`:view-long-line`）。
    ///
    /// `None` ＝没有上限（vim 的 `synmaxcol=0`）。出廠 [`Editor::LONG_LINE`]，那個
    /// 數怎麽量出來的寫在它自己那裏。
    ///
    /// 量出來的：同樣 1.5M 字，切成 15000 行是每幀 0.04 秒，擠成一行
    /// 是 0.33 秒，壓縮過的 `.js`（一行 150 萬 ASCII）是 2.54 秒。**慢的不是檔有多大，
    /// 是這一行有多長**——每幀的裝飾活是按整行算的。vim 的 `synmaxcol` 說的正是
    /// 這件事：「This helps to avoid very slow redrawing for an XML file that is one
    /// long line.」
    long_line: Option<usize>,
    /// Where the fences are, and their code parsed — see `fences.rs`.
    code_cache: RefCell<fences::CodeCache>,
    /// **The live count's last answers**: the whole buffer's,
    /// keyed by buffer and revision, and the selection's, keyed by its span
    /// too — so a frame that changed nothing counts nothing.
    count_cache: RefCell<(Option<WholeCount>, Option<PickedCount>)>,
    /// The count up to each line of the buffer the 大綱 is showing, so a
    /// heading's count is two lookups. Keyed as the one above.
    line_counts: RefCell<Option<(u64, u64, Vec<usize>)>>,
    /// **Bibliographies read for citation keys**, by file, with the time
    /// each was read at.
    bib_cache: RefCell<HashMap<PathBuf, ReadBibliography>>,
    /// **The headings of the file a `[[page#` names**, kept while that file
    /// (on disk, or in the buffer holding it) has not changed, since the
    /// panel asks on every frame it is open.
    page_headings: RefCell<Option<(PathBuf, PageStamp, PageHeadings)>>,
    /// **Prose files a language server serves**: they get the
    /// diagnostics lane a code file always has, or a spelling server's
    /// complaints would have nowhere to show.
    served: std::collections::HashSet<PathBuf>,
    /// The drawn padding of the table last asked about (Feature #212).
    ///
    /// One table at a time: the page asks per line, every line of a table
    /// needs the widths of all the others, and a document has at most a
    /// screenful of table on it at once.
    pad_cache: RefCell<Option<(PadKey, PadWork)>>,
    /// Which `|` table the cursor is in, against the buffer, its revision and
    /// the line the answer was worked out for.
    ///
    /// The region is asked for several times a frame — the command row, the
    /// status line, and every key that has to know whether the grid's rules
    /// apply here. Walking out from the cursor is cheap for a table of ten
    /// rows and is not cheap for a table of ten thousand, and the answer is
    /// the same all three times.
    md_cache: RefCell<Option<MdCache>>,
    /// Where the `|` table **the padding is drawing** begins and ends, against
    /// the buffer and its revision.
    ///
    /// [`Self::md_cache`] answers the same question for the table the *cursor*
    /// is in, and only while a `t` view is open; the drawn padding asks it of
    /// every line of every table on the page, view or no view. Its own memo
    /// (`pad_cache`) holds a window of rows, so this walk is asked once per
    /// window rather than once per key — but a window is fifty rows and the
    /// walk is the whole table, so on a ten-thousand-row one that was a 5 ms
    /// hitch every time the page slid off the remembered rows (#320).
    pipe_region: memo::Recent<(u64, u64, crate::mdtable::Region)>,
    /// **How deep the bands of each turned table on the page are**, against
    /// a hash of everything they were measured from ([`Editor::turned_bands`]).
    band_cache: memo::Recent<(u64, std::rc::Rc<crate::zong::TableBands>)>,
    /// The last shell line completed and its answer, so a frame drawn without
    /// a key between does not read the folder again.
    shell_memo: RefCell<Option<(String, std::path::PathBuf, ShellChoices)>>,
    /// Every `|` table in the file, against the buffer and its revision.
    ///
    /// **Per document, not per line** (#275). `table_lines_at` is asked once
    /// per visible row per frame — five or six times, through
    /// `wrap::Measure::with_unwrapped` — and walking out from that row costs
    /// the length of the table it lands in: a 20 000-row table took 1.9
    /// seconds a frame, and 500 rows 55 ms, which is every keystroke. Walking
    /// the file once per edit is O(file) and answers every row of the frame.
    md_tables: RefCell<Option<MdTables>>,
    /// Whether Markdown is coloured at all (Feature #96).
    /// 所見即所得 (Feature #104): the markup comes off the page, except on the
    /// construct the cursor is in.
    /// **The inline candidate** (Feature #211), as `(line, column, what is
    /// drawn there)` — the one piece of [virtual text](crate::drawn) the core
    /// is *told* rather than works out.
    ///
    /// It comes from outside: the input method is offering it and the core has
    /// no way to know. Everything else on the page that the file has no bytes
    /// for is derived here — a table's padding (#212), an inline note (#248) —
    /// and all of it goes out through [`Editor::drawn_on_line`], so that
    /// everything which asks where a character is (the wrap, the caret, `j`,
    /// the mouse) asks about the same page.
    candidate: Vec<(usize, usize, String)>,
    /// **The grey guess after the caret** (`ghost.rs`), and what it was made
    /// for. Told, as the candidate is: the model's answer comes from outside.
    ghost: Option<ghost::Ghost>,
    /// How much of the guess fits on the caret's row, for the state it was
    /// worked out in — asked by every measure of the frame, worked out once.
    ghost_fit: RefCell<Option<(u64, String)>>,
    /// **Whether a pause in Insert asks for a guess** (`:ghost-text`, `[ghost_text]
    /// on`). The front end keeps the timer and the connection; it reads this.
    ghost_text: bool,
    /// The writer asked for a guess now (`ghost_text_ask`), for the front end
    /// to take ([`Editor::take_ghost_wish`]).
    ghost_wished: bool,
    /// The command-line completion in progress: the prefix Tab started from, and
    /// which match is selected. The prefix is kept because the typed text is
    /// replaced by each candidate in turn, so the line itself can no longer say
    /// what was being completed.
    completion: Option<(String, usize)>,
    /// The reference completion Tab is walking in the text itself — `[^` and
    /// `](#` (#418). Kept for the same reason the command line's is: each Tab
    /// replaces what the last one wrote, so the buffer can no longer say what
    /// the writer had typed.
    reference: Option<complete::Walking>,
    /// **A reference panel closed by hand** (`Enter`, `C-y`, `C-c`, `C-e`):
    /// the buffer, its revision and the caret when it was closed. A reference
    /// is worked out afresh from the text on every frame, so without this the
    /// panel `C-c` just put away would be back on the next one; any edit or
    /// move opens it again.
    completion_dismissed: Option<(u64, u64, usize)>,
    /// Which spellings of a reading **count as one** (Feature #65) — what the
    /// word count subtracts, what `:ruby` edits, what `:ruby-auto` writes.
    ///
    /// Separate from [`Editor::ruby_drawn`] since #283, because the middle
    /// level needs both answers at once: a reading is *known* at 中階 and it is
    /// not *drawn*, so the tags stay on the page and the count is still of the
    /// text a reader sees. One field could only say one of those.
    ruby: Dialects,
    /// Whether a known reading is laid out beside its base — 全 only.
    ///
    /// Drawing it means taking the tags off the page, and that is replacing,
    /// which 中階 does not do.
    ruby_drawn: bool,
    /// **Whether the brace form is read** (`:ruby-markdown`):
    /// `None` until the writer says, which reads it in a Markdown file and
    /// not elsewhere — a `{a|b}` in a Typst file is the writer's braces.
    ruby_markdown: Option<bool>,
    /// **Which way the reader asked for the text to run** (Feature #61).
    ///
    /// Warning: **Not necessarily how it is drawn.** A program file is always drawn
    /// across (`Editor::layout`), and this is what the page goes back to when
    /// one is closed — a program file never opens 竪排, and that must not turn
    /// the novel the reader is writing horizontal too.
    layout_wanted: Layout,
    /// 竪排時 `hjkl` 依照行文邏輯還是視覺方向——見
    /// [`yumete_cjk::VerticalKeys`]。方向鍵不歸它管。
    vertical_keys: yumete_cjk::VerticalKeys,
    /// How many graphemes fit in one 縱. The renderer lowers this when the
    /// terminal is too short to draw a full 縱.
    zong_length: usize,
    /// Whether the previous key was a 縱-crossing motion, so a run of them
    /// keeps one goal slot instead of resetting it at every short 縱.
    zong_motion: bool,
    /// Whether long paragraphs soft-wrap in horizontal layout (Feature #77).
    soft_wrap: bool,
    /// Whether a recovery copy is kept of each document (Feature #79).
    autosave: bool,
    /// When the recovery copies were last written, so typing does not write a
    /// file on every keystroke.
    last_swap: Option<std::time::Instant>,
    /// Whether the writer has already been told that recovery copies cannot be
    /// written, so the status line says it once rather than every few seconds.
    swap_warned: bool,
    /// The exit status to leave with: 0, or what `:quit-error` asked for.
    exit_code: u8,
    /// Where the round-robin over the *other* buffers resumes (#317).
    swap_cursor: usize,
    /// Whether the last round ran out of budget with copies still owed, so the
    /// next one is due in [`SWAP_BACKLOG_INTERVAL`] rather than
    /// [`SWAP_INTERVAL`] (#317).
    swap_backlog: bool,
    /// Whether every file opened from here on is locked (Feature #213).
    ///
    /// What `--readonly` sets. Kept on the editor rather than handed to each
    /// buffer at birth because `:open` opens buffers too, and a session started
    /// to *read* a directory of chapters should not go writable at the second
    /// file.
    readonly_default: bool,
    /// **A pager session** (`ye --pager`): `q` in Normal mode with nothing
    /// pending leaves, as it does in `less`, before any keymap is asked. A
    /// session flag rather than a binding, so no keymap's `q` changes.
    pager: bool,
    /// **Input still arriving** (`ye --pager` on a command that has not
    /// ended): where it comes from and the buffer it goes to. See
    /// [`Editor::collect_inflow`].
    inflow: Option<files::Inflow>,
    /// Whether a clean buffer re-reads itself when the file changes on disk
    /// (Feature #214). `:reload-auto` (on).
    reload_auto: bool,
    /// When the disk was last asked about it, so a held-down `j` does not
    /// `stat` the file a thousand times.
    last_disk_check: Option<std::time::Instant>,
    /// Whether the writer has already been told that the file underneath them
    /// changed and their own edits are in the way — said once per change, not
    /// once per keystroke.
    reload_warned: bool,
    /// The open picker, if `Space f` or `Space b` is up (Feature #90).
    picker: Option<crate::picker::Picker>,
    /// The picker closed last, as it was: `Space '` opens it again (helix's
    /// `last_picker`).
    last_picker: Option<crate::picker::Picker>,
    /// `[editor] picker_browse`: a picker's list has the keys, and typing
    /// happens only on the filter line `/` opens (see `picker_browse.rs`).
    picker_browse: bool,
    /// Whether that filter line has the keys now. Read only with
    /// `picker_browse` on; off, a picker is always being typed into.
    picker_box: bool,
    /// The filter in force when the filter line was opened, and the entry
    /// highlighted with the row it stood on: its `Esc` puts them back.
    picker_box_was: (String, Option<(crate::picker::Item, usize)>),
    /// The file under the highlight while a key of the picker runs a
    /// command line: a command that works on 「this file」 and is given no
    /// path works on it.
    picked_for_commands: Option<PathBuf>,
    /// **What the value line open over a picker's list is for**: the name
    /// of a file to make (`a`) or the new name of the entry (`r`). `None`
    /// for every other value line.
    file_asking: Option<file_ops::FileAsk>,
    /// A folder that stands in for the system's trash, so a test moves
    /// files there and never into the reader's Trash. `None`: the system's.
    trash_folder: Option<PathBuf>,
    /// What is known of the preview of the entry the picker is standing on,
    /// kept until it moves ([`preview_paging::Seen`]): the head read, its
    /// file's size, whether it has more rows than the pane.
    preview_seen: RefCell<Option<preview_paging::Seen>>,
    /// Where the highlighted entry's preview has been paged to, and the
    /// text read for that ([`preview_paging`]).
    paged: RefCell<Option<preview_paging::Paged>>,
    /// The rows the preview pane has for the text, as the front end last
    /// drew it; `None` when it drew no pane, and before any frame.
    preview_rows: Cell<Option<usize>>,
    /// What the previews have read, counted for the tests.
    preview_reads: preview_paging::Reads,
    /// The two panel slots, indexed by [`crate::sidebar::Side`] — Feature #94,
    /// #293.
    ///
    /// An array and not two named fields, because everything that walks them
    /// walks both and must not know which is which: the side a panel opens on
    /// is [`Editor::side_for`]'s answer, one function, and the day it reads a
    /// setting instead of returning `Left` nothing else here changes.
    panels: [Option<crate::sidebar::Sidebar>; 2],
    /// What each slot's pushed rows were built from — see
    /// [`Editor::keep_the_lists_current`].
    panel_built: [Option<sidebar::Built>; 2],
    /// A 大綱 rebuild put off while the typing goes on: what it will be built
    /// from, and since when that has stood.
    panel_owed: Option<(sidebar::Built, std::time::Instant)>,
    /// How long the last 大綱 took to build, which decides whether the next
    /// one follows the key or waits for the typing to stop.
    outline_cost: std::time::Duration,
    /// Tests that are about what the outline shows, not when: a busy test
    /// runner can make any build look slow and put it behind the pause.
    /// Always `false` outside tests.
    pub(crate) outline_never_waits: bool,
    /// How many times a slot's rows were built from the text.
    panel_builds: u64,
    /// Each text's headings as last read for its path row
    /// ([`Editor::heading_path_at`]), by the buffer's id: read once for a
    /// text and kept while it stands, behind a cell because the frame that
    /// asks only reads the editor.
    heading_paths: RefCell<std::collections::HashMap<u64, render::PathHeadings>>,
    /// Since when a text's headings have waited for the typing to stop
    /// before being read again, for the loop to wake at the end of the wait.
    heading_path_owed: Cell<Option<std::time::Instant>>,
    /// How many times a text's headings were read for its path row.
    heading_path_builds: Cell<u64>,
    /// The panel each side showed when it was last closed, which opening the
    /// side again brings back, not always the first.
    last_view: [Option<crate::sidebar::View>; 2],
    /// Which slot **and which layer** the keys are going to, if any.
    panel_focus: Option<crate::sidebar::Side>,
    /// **每一側多寬**，三檔。記在這裏而不是記在 `Sidebar` 上，因為寬度是**那一格**
    /// 的屬性：換視圖不變，關掉再開也記得上次的寬度。常駐層（字典、懸停、詳情）借的是
    /// 同一格，所以也吃這一檔——一個格子一套規矩。
    width: [crate::sidebar::Width; 2],
    /// **上一幀的窗口有多大**，前端每一幀告訴一次（欄、行）。
    ///
    /// 編輯器本身没有視口（見 [`Editor::scroll`]），這一格不是視口——它只用來答
    /// 一個問題：**這扇面板擺得下嗎**。出廠是「大得很」，所以没有前端的時候
    /// （測試、`:export`）一切照舊。
    window: (u16, u16),
    /// **Which slot each panel lives in**, indexed by
    /// [`crate::sidebar::Panel`] (#293).
    ///
    /// One per panel rather than one per group: a reader may want the outline
    /// across from the tree, or the 字典 stacked under it. Two on one side
    /// share that slot — `Tab` walks them.
    /// The search panel's form and what it found (#419).
    search: crate::search_panel::Search,
    /// **為「看一眼」開出來的那一份緩衝**，記的是它的號。
    ///
    /// 在結果名單裏 `jk` 走一步，正文就跳到那一處——跨檔的時候得先把檔開出來。
    /// 走完一本書會開出幾十份，所以同一時間只留一份：走到下一處，上一處那一份
    /// 就還回去（`let_go_of_the_search_preview`）。`Enter` 把它釘住。
    search_preview: Option<u64>,
    /// **上一次替換動過哪幾份緩衝**，記的是它們的號。
    ///
    /// `R` 一次能改好幾個檔，而 `u` 只撤回**當前那一份**——不記的話按一下 `u`，一個
    /// 檔回去了、別的檔照舊改着，編輯器還說「已經到最早了」，接着 `:write-all` 就把
    /// 没撤回的那幾個寫進磁盤。記下來，`u` 纔撤得回一整批。
    replaced_in: Vec<Undone>,
    /// **那句「換不換」問的是哪一個檔**，`None` ＝ 問的是全部。
    ///
    /// `R` 和站在檔名那一行上的 `r` 都先問一句——不確認的那個鍵會**一聲不吭就把整個檔
    /// 換掉**，而它正是標籤最容易被截掉的那一個。問句要說清楚問的是哪一個。
    replace_this_file: Option<(std::path::PathBuf, Option<u64>)>,
    /// **存檔時缺的那個行尾補不補**（`[editor] insert_final_newline`）。
    ///
    /// 出廠開着，和 vim、helix 一致。關掉就回到逐位元組往返。
    insert_final_newline: bool,
    /// **手上這一筆取的是整行嗎**——`dd`／`yy` 撥上，`store` 看它一眼。
    ///
    /// 末行沒有終止符的時候 `rope.slice` 取不到換行，而貼回去那一支是靠「結尾有沒有
    /// 換行」認整行的——不記的話末行 `yy` 之後 `p` 貼進了同一行裏。vim 的寄存器自己記着
    /// 「這是整行」（linewise），這一端用那個換行當記號，所以補上它。
    yank_whole_lines: bool,
    /// **欠着一趟走磁盤的搜索**，掃描期間表頭不許完全靜止。
    ///
    /// 走一遍一本書要幾百毫秒到幾秒；在按鍵那一支裏跑完的話，屏幕在那段時間裏一動
    /// 不動，按的人分不出它在幹活還是卡住了。所以按鍵只記一筆「欠着」，
    /// **前端畫完一幀**（那一幀的表頭寫着「正在找…」）**再回頭把它跑掉**。
    ///
    /// 同一個辦法在載入碼表那裏用過（`lib.rs` 的 `loading_the_table`）。
    owed_search: bool,
    /// **還欠着的那一批替換**：下一個要動的是名單上第幾個檔。
    ///
    /// `R` 動的是每一個有命中的檔，而三千個檔那一趟要十幾秒，那十幾秒裏屏幕不許一動
    /// 不動。同 [`Editor::owed_search`] 的辦法：先畫一幀說話，再做一小批，做完再畫
    /// 一幀。取消走 `Esc` 那一問（[`Self::replace_paused`]）。
    owed_replace: Option<usize>,
    /// **按了 `Esc`，正等人答那一問**。欠着的那一批還在
    /// `owed_replace` 裏，只是這會兒不往下做——答「繼續」就接着走。
    replace_paused: bool,
    /// **這一批要動的那幾個檔，開工那一刻抄下來的。**
    ///
    /// Warning: **不許每一批重讀 `search.files`**。兩批之間前端會叫
    /// `refresh_the_edited_file`，而那一支動得了那張表：換完一個檔它那幾處就没了，
    /// 那一行跟着出表。名單一動，記在手裏的那個下標指的就是別人了，中間那個檔**一聲不響地跳過
    /// 去**，而收尾照樣報「換完了」。
    replace_queue: Vec<(Option<std::path::PathBuf>, Option<u64>)>,
    /// 這一批到此刻換掉了幾處，跨幀累着。
    replace_tally: usize,
    /// How many files this batch could not touch because they are read-only.
    /// Their hits were counted in the question, so the answer
    /// says where the difference went.
    replace_skipped: usize,
    /// 這一批開始的時候人在哪一份緩衝上——換完要回去。
    replace_home: u64,
    /// **屏幕上的落腳點和它們的標籤**（`gw`，#406）——亮着的時候整個鍵盤都是標籤。
    ///
    /// Warning: 不是 `jumps`：那個是 `C-o`/`C-i` 走的跳轉表（#45），兩件事。
    labels: Vec<labels::Jump>,
    /// 標籤已經被打進去的那幾個字母。
    jump_typed: String,
    /// **按「那裏寫的什麼」跳，走到哪一步了**（`gx`/`gz`，§5.73）。
    ///
    /// Warning: 和 `labels` 不是一回事：那個是 `gw`——屏幕**發**號碼；這個是打**那裏
    /// 寫的字**。兩種機制，各存各的。
    seeking: Option<seek::Seeking>,
    /// **欠着一次 `gx`/`gz`**（`true` ＝ 只問中文）：和 `owed_jump` 同病，落腳點只在
    /// 這一屏上，而屏幕畫了哪一段要等前端畫完一幀纔知道。
    owed_seek: Option<bool>,
    /// **欠着一次 `gw`**：按鍵記一筆，前端畫完一幀交了範圍再跑（見 `labels.rs`）。
    owed_jump: bool,
    /// **這一頁畫了哪一段**（字符下標），前端每幀交過來一次（`set_page_span`）。
    page_span: (usize, usize),
    /// **The row that page starts on**, told with the span
    /// ([`Editor::set_page_top_row`]): a filler row of a side-by-side diff
    /// starts where the line it follows ends, so the span alone names the
    /// line's last row instead.
    page_top_row: Option<crate::wrap::Anchor>,
    /// **一句幾秒之後自己走掉的話**：什麼時候走，和走的是哪一句。
    ///
    /// 不太重要的消息帶一個「顯示時間」，比如幾秒，過了就從命令行消失，不遮擋按鍵
    /// 提示。
    ///
    /// Warning: **連那句話一起記下來**，不只記一個時刻：狀態行到處都在被直接賦值，
    /// 只記時刻的話，鐘一響就會把後來那一句不相干的話也抹掉。
    status_fades: Option<(std::time::Instant, String)>,
    /// Where the cursor was when the 字典 was asked, so the answer can go when
    /// the cursor leaves without anybody having to take it away (#293).
    dictionary_anchor: Option<usize>,
    /// **一條釘住的詞條，和釘它的時候光標在哪**。
    ///
    /// `:wiki <詞條名>` 挑完一條之後，那一條停在眼前——側欄裏或者浮窗裏——**直到
    /// 光標一動**。和字典
    /// 那一份同一個辦法（[`Editor::dictionary_anchor`]）：記下當時的光標，走開了
    /// 就當場丟掉。
    ///
    /// 存的是**名字**不是序號：百科隨時可能重讀（存一個百科檔就重讀），序號會過
    /// 期，而名字是這個功能自己的鍵（`Wiki::by_name`）。
    wiki_pinned: Option<(String, usize)>,
    /// **信息那一格讀到第幾行**——那一格唯一的一格狀態，而它有這一格是因為讀完
    /// 一份長答案正是它存在的理由（#293、#426）。
    ///
    /// Warning: 和 [`Editor::info_scroll`]（浮窗那一份）是兩格，因為它們是兩個
    /// 容器：邊欄走得進去、按 `j`/`k` 一行一行讀，浮窗走不進去、只收 `C-u`/
    /// `C-d`。合成一格的話從邊欄退回浮窗會把讀到哪帶過去，而那兩件事没有關係。
    panel_scroll: usize,
    /// **百科那一頁讀到哪了**，以及讀的是站在哪個字上的那一條，`j/k/J/K` 翻得動。
    ///
    /// Warning: **百科是一段文章，不是一張單子。** 邊欄裏別的視圖都是行的列表，`j` 走
    /// 下一行；這一個没有行可走（`View::Wiki` 不產生 rows），要的是**滾動**，所以
    /// `j` 不落在 `sidebar.step()` 上。
    ///
    /// 記着光標在哪，是因為光標一走詞條就換了——換了還停在第七行，讀的是另一條
    /// 的中間。
    /// Warning: **`Cell`，因為底在哪只有前端知道。** 一條詞條有多少**屏幕**行，要把
    /// 它按邊欄的寬度折一遍纔數得出來（表格還不折），而折是畫的時候做的事。
    /// 所以畫完那一趟順手把夾好的值寫回來——`G` 也是這麽落地的（存進去
    /// `usize::MAX`，前端走到底、算出總數、寫回真正的那個數）。拿**源碼行數**去夾
    /// 的話，長條目的後三分之二到不了，短條目按住 `j` 能把整頁滾成空白。
    wiki_scroll: std::cell::Cell<(usize, usize)>,
    /// What an unnamed file's markup is taken to be, from the project's config.
    default_syntax: Option<crate::syntax::Syntax>,
    /// Which markup a file is in, by extension or by exact name.
    syntax_by_name: HashMap<String, crate::syntax::Syntax>,
    /// The directory a `檔名:行號:` listing was gathered from, so `gf` on one of
    /// its lines resolves the same relative path it printed.
    ///
    /// Warning: **挑選器不借這一格**：它也往這裏寫自己的根的話，`:check` 出一張單子、
    /// 中間按一下 `空格 f`，再回去 `gf` 就解錯了地方。挑選器的根存在 `Picker::root` 上。
    listing_root: Option<PathBuf>,
    /// **這一份報告說的是哪一個檔，每一行又跳到它的第幾行**。
    ///
    /// `:git-diff` 的行上沒有檔名——整份報告說的就是這一個檔，每一行再寫一遍是把
    /// 緩衝區自己的名字抄四十遍。所以跳轉由這裏答。
    ///
    /// 第二個數是**現在這份檔**的行號，1-based，`0` ＝ 這一行跳不了。舊稿那一
    /// 行印的是它在 `HEAD` 裏的號（`537`），而那一行在現在這份檔裏已經沒有
    /// 了，所以它跳到「這一處改動現在在哪」——同 magit／fugitive（§5.12.66）。
    listing_jumps: Option<(PathBuf, Vec<usize>)>,
    /// **The list `]q` `[q` walk**: the last listing shown, by buffer id,
    /// with the two slots above as they were for it.
    ///
    /// Warning: **the slots are kept with it**, because they are shared:
    /// a later report that writes `listing_root` without being a listing
    /// would otherwise send `]q` on an older listing to the wrong directory.
    last_listing: Option<results::LastListing>,
    /// **The lines of each file the last listing points at**, worked out
    /// the first time a scrollbar asks and kept for as long as that listing
    /// is the last one: its rows are read and its paths resolved once, not
    /// on every frame.
    listing_marks: std::cell::RefCell<Option<results::ListingMarks>>,
    /// **The files this session has been in, newest first**.
    ///
    /// What `空格 f` puts at the top of its list. Alphabetical is chapter
    /// order, which is the right answer for reading a book and the wrong one
    /// for coming back to what you were writing five minutes ago — so the
    /// picker asks this, and every editor with a file picker asks something
    /// like it. Held in memory only: it is a fact about this afternoon, like
    /// the session, and a stale one is worse than none.
    visited: Vec<PathBuf>,
    /// The reader's own 用字 groups, from `[editor] usage_groups` (#233).
    ///
    /// The built-in table cannot hold a novel's own names, and a novel's own
    /// names are what a manuscript slips on: 阿嬌 in chapter two and 阿姣 in
    /// chapter nineteen is invisible to every checker there is.
    usage_groups: Vec<String>,
    /// 字 each open file held when this session opened it (Feature #244).
    ///
    /// What a day's writing is counted *from* when the log has no row for
    /// today yet: a chapter first saved at four in the afternoon did not have
    /// all of its 字 written since four. Keyed by path, because that is what a
    /// row of the log names, and a buffer's index moves.
    opened_with: HashMap<PathBuf, usize>,
    /// Seconds east of UTC, asked of the system once and kept (Feature #244).
    time_offset: Option<i64>,
    /// The last pattern, compiled. `n` and `N` ask for the same one over and
    /// over, and compiling a regex costs more than running it once.
    compiled: RefCell<Option<(String, Regex)>>,
    /// Whether a pattern with no capital in it ignores case (#301).
    ///
    /// On, because of what this editor is for: a manuscript is 漢字, which has
    /// no case at all, so almost every search takes the insensitive branch for
    /// free. The 西文 that is in a manuscript is mostly names and initialisms —
    /// `TODO`, `ISBN`, 人名 — and those are exactly the searches that *want*
    /// the case, which is what typing a capital asks for.
    smart_case: bool,
    /// The text width the renderer is wrapping at, in cells. `None` until the
    /// terminal size is known; motion falls back to logical lines then.
    wrap_width: Option<usize>,
    /// How far a TAB advances: to the next multiple of this (#374).
    ///
    /// A stop rather than a width, and the difference is the whole point on a
    /// 碼表: `dl` and `bkd` are two and three cells, and a tab of a fixed four
    /// puts their second column at six and seven — not lined up, which is all
    /// a tab-separated file is for. To the next multiple of eight they both
    /// land on eight — the old Unix default.
    tab_stop_global: usize,
    /// The width the *writer* wants to write to, if they have said one.
    ///
    /// A measure, in the typesetter's sense: not how wide the terminal is, but
    /// how wide a line of this book should be — where the text wraps and where
    /// the margin begins. `None` means the page is as wide as the window.
    ///
    /// Warning: **橫排的，只管橫排**。兩種排版共用一格的話，橫排是行寬，一切到竖排
    /// 同一個數就變成「一列幾個字」，`:view-wrap 40` 改的是哪一件事要看當時是什麽
    /// 排版——一個命令不該是兩件事。竖排那一個在 [`Self::zong_measure`]。
    measure: Option<usize>,
    /// **一列寫幾個字**（竖排，`:view-wrap-height`）。`None` ＝ 窗口有多高就寫多長。
    ///
    /// 和 [`Self::measure`] 各管各的排版，所以在橫排裏設它、切過去就生效，不會被
    /// 橫排那個數蓋掉。
    zong_measure: Option<usize>,
}

/// What should happen after a key press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyOutcome {
    /// Stay in the editor.
    Continue,
    /// Leave the editor.
    Quit,
}

/// **打到一半就看得見的那幾條**：`:theme mogao` 打到一半就暫時換上 mogao，好讓
/// 人預覽那個主題。
///
/// Warning: **這是一張白名單，永遠不許反過來寫**。預覽的意思是「這條命令在你按下
/// Enter 之前就跑了」——`:w`、`:quit`、`:pipe`、`:convert` 跑一次就回不去了。
/// 所以没有「預設可預覽」這回事：一條命令進了這張表纔預覽，而進表的前提是它
/// **還原得回去**。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shown {
    /// `:theme <名字>`——眼下唯一的一條。
    Theme(String),
}

/// 一次預覽的三步，同 helix 的 `PromptEvent`（`ui/prompt.rs`）。
///
/// 還原歸**命令行**管，不歸命令管：每一條命令自己寫一遍「退出去要放回什麼」，
/// 就是每一條都有機會寫錯的意思。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trial {
    /// 行變了：照這個樣子先畫出來。
    Show(Shown),
    /// 按了 Enter：留着，記下的舊樣子不必再留。
    Keep,
    /// 按了 Esc，或者名字被退格退没了：放回原來那個。
    Undo,
}

/// **What the reader asked of the language servers** (`:lsp-restart`,
/// `:lsp-stop`, `:lsp-info`). The servers are the front end's, so the editor
/// only writes the request down ([`Editor::take_lsp_control`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LspControl {
    /// Stop the current file's servers and start them again.
    Restart,
    /// Stop them, and leave them stopped until `:lsp-restart`.
    Stop,
    /// A page about every server this session has.
    Info,
    /// **`:workspace-trust`, or `y` on the question**: the programs a
    /// project folder carries itself (`.venv/bin`, `.pixi/envs/…`, the
    /// filters its repository's settings have git run) may run. `None` is
    /// the folder the current file's servers would be taken from, or the
    /// one that holds its repository's settings.
    Trust(Option<PathBuf>),
    /// **`:workspace-exclude`, or `x`**: never take them, and never ask.
    Exclude(Option<PathBuf>),
    /// **`:workspace-untrust`**: forget either answer, so the folder is asked
    /// about again.
    Untrust,
    /// **`n` or `Esc` on the question**: not in this session; the next one
    /// asks again.
    NotNow(PathBuf),
}

/// What should happen after a command runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandOutcome {
    /// Stay in the editor.
    Continue,
    /// Leave the editor (a `:q` / `:q!` that was allowed to proceed).
    Quit,
}

/// What a write actually did — the three are different things, and `:wq` in
/// particular has to be able to tell「the chapter is on disk」from「a copy of it
/// is somewhere else」.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Wrote {
    /// The buffer's own file is on disk.
    Saved,
    /// A copy went elsewhere; the buffer is still where it was, still modified.
    Copied(PathBuf),
    /// **Nothing was written**: the save would multiply the file, so the
    /// question of #295 is now standing and the answer decides (#306). Callers
    /// that go on to do something after a save — quit, or move to the next
    /// buffer — have to stop here, which is why this is a variant rather than
    /// a silent `Ok`.
    Asked,
}

/// A question the editor has stopped to ask before doing something it cannot
/// take back, and the answers it will take (Feature #295).
///
/// **The editor is stopped while one stands**: every key goes to the answer
/// until one of the choices is taken, so there is no state in which the
/// question is on the screen and the keys are still editing the manuscript
/// behind it. That is the whole safety of it — a modal question that can be
/// typed past is a status line with a border.
///
/// The body says **numbers**, never 「幅度較大」: what is being weighed is how
/// much bigger the file gets, and an adjective is exactly the part the writer
/// cannot check. One question at a time; there is no queue, because a second
/// question would be about a command the first one has not answered yet.
pub struct Query {
    /// The name in the panel's top-left corner.
    pub title: String,
    /// What is being asked, in numbers.
    pub body: String,
    /// The answers, in the order they are drawn.
    pub choices: Vec<Answer>,
    /// What the question is about, and so what each answer does.
    what: Asking,
    /// **哪一份緩衝在問**（不記會丟字）。
    ///
    /// 答案動的是 `current_buffer()`，所以一個站着的問題跟着屏幕走就會答錯檔：
    /// 鼠標點一下標籤，面板還問着 `b.md` 而 `y` 換掉的是 `a.md`。問題與它的緩衝綁在
    /// 一起，換了檔就把它收走（没答過的那一份不算「暫時不管」，翻回
    /// 去自己會再問）。`None` ＝ 跟緩衝無關的問題，例如 `:w` 那個大小核驗。
    pub(crate) about: Option<usize>,
    /// **The paths the choices name**, as they are written there. A front
    /// end that has to shorten a choice shortens these in the middle and
    /// keeps the last name; a path may hold spaces, so it cannot be told
    /// from the words around it by reading the line.
    pub paths: Vec<String>,
}

/// One answer to a [`Query`]: the key that takes it, and what it says.
pub struct Answer {
    /// The key, lowercase. `Esc` is always the last choice as well.
    pub key: char,
    /// What it does, as the panel draws it.
    pub label: String,
}

/// **剪貼板拿回來之後拿它做什麼**。
///
/// 只有前端讀得了系統剪貼板，所以核心把要求留在這裏等它取。不是一個 `bool`（貼在
/// 後面還是前面）：`:paste-table` 要的是第三件事——帶一個格式回來。一格說一件事，
/// 別開第二條一樣的路。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pasting {
    /// `p`/`P`——原樣貼。`after` 是貼在後面。
    AsIs { after: bool },
    /// `:paste-table <格式>`——當成表格數據，轉成那一種再貼。
    ///
    /// `from` 是「剪貼板裏那張表是哪一種」，`None` 讓它自己嗅——和
    /// `:convert-table` 同一條規矩。
    AsTable {
        to: crate::table::Shape,
        from: Option<crate::table::Shape>,
    },
    /// `"+R`: the selection replaced by what the clipboard holds.
    Replace,
    /// The Windows keys' `C-v`: at the caret, as a terminal's own paste.
    Typed,
}

/// One keymap's own lines, by mode (`[keys.helix.*]`, `[keys.vim.*]`).
#[derive(Debug, Clone, Default)]
pub(crate) struct KeymapLines {
    pub(crate) normal: HashMap<String, Vec<String>>,
    pub(crate) select: HashMap<String, Vec<String>>,
    pub(crate) insert: HashMap<String, Vec<String>>,
    /// Its groups' names (`label`), by the internal spelling of their keys.
    pub(crate) labels: HashMap<String, String>,
    /// How its tables were written.
    pub(crate) shapes: yumete_cjk::KeyShapes,
}

/// Where a save that met a character its encoding cannot hold was going.
#[derive(Clone)]
enum Saving {
    /// The buffer's own file.
    Here,
    /// `:w <path>`: a copy, and the buffer is left as it is.
    Copy(String),
    /// `:write-as` and `:wq <path>`: the buffer takes this name.
    As(String),
}

/// What the command that asked about an encoding goes on to do.
#[derive(Clone, Copy)]
enum Then {
    /// `:wq`, and `:wq!` (true) leaving as `:q!` does.
    Quit(bool),
    WriteAll(bool),
    WriteQuitAll(bool),
}

/// What a [`Query`] is about.
///
/// It is an enum and not a `bool` because the interface is the point: the next
/// thing that needs to stop and ask adds an arm and a match branch, and
/// inherits the panel, the key routing and the 「Esc is no」 rule without
/// touching any of them. The recovery pair below is what that promise bought.
enum Asking {
    /// **A character the file's encoding cannot hold**: save as
    /// UTF-8, write anyway as `&#NNNN;`, or not at all. `force` is the `!`
    /// the save was given, and `then` what the command goes on to do once
    /// the answer has saved (`:wq` leaves, `:wa` saves the rest).
    Unencodable {
        how: Saving,
        force: bool,
        then: Option<Then>,
    },
    /// `:write` about to make the file on disk very much bigger.
    OversizeWrite {
        /// The path `:write` was given, if it was given one.
        path: Option<String>,
    },
    /// **崩潰前的草稿比文件新**，開檔時立刻問。
    ///
    /// 恢復要在重新打開這個檔的時候立刻決定，不是打了 800 個字之後。開檔只在狀態欄
    /// 寫一句、而 `:recover` 永遠按得下去的話——打了一上午再按一下，那一上午就從屏幕
    /// 上没了（`u` 退得回來，但那是「知道的人纔救得回來」）。
    ///
    /// 「暫時不管」之後 `:recover` 再問同樣這三個。
    RecoverDraft,
    /// 選了「恢復」之後再問一次：直接恢復/打開對比/取消。
    RecoverConfirm,
    /// **`R` 一下動得太多**：超過 10 個文件且超過 100 處。
    ///
    /// 兩個條件都過了纔走中央這扇窗；不到的是狀態欄上那一行 `y`/`n`。和 `:w` 那一條
    /// 同一個精神——平日改個錯字一次都不彈。
    ReplaceEverywhere,
    /// **撤回一次跨檔替換，也要先問**：改動不止一個緩衝或檔，就要確認。
    ///
    /// 動好幾個檔是一件看不見全貌的事，撤回它同樣是——所以替換問一次，撤回也問
    /// 一次，兩頭對稱。這也是唯二兩個做得出「一個手勢跨檔撤回」的編輯器各自的做法
    /// （IntelliJ 的 `Undo Replace?`、VS Code 的 `Undo in N Files`/`Undo this File`）。
    ///
    /// Warning: **一個檔不問**：那時「全部撤銷」和「只撤銷這一個」是同一
    /// 顆按鈕，問句就只有一個真答案。而那正是最常走的一趟——在寫着的這一章裏替換。
    UndoTheReplace,
    /// **跨檔替換做到一半按了 `Esc`**。
    ///
    /// 三條路，因為中止之後「已經換掉的那些」有三種處置，而哪一種對只有按鍵的人
    /// 知道：`y` 終止並保留、`u` 全部撤回、`n` 繼續替換。
    ///
    /// Warning: **手上那一個檔是做完了的。** 一批是整檔整檔做的（見
    /// [`Editor::run_a_batch_of_replacing`]），所以停在兩批之間就是停在檔與檔之
    /// 間，没有一個檔換到一半。
    AbortTheReplace,
    /// **有幾個檔没撤回**，撤完報一句。
    ///
    /// 一個按鈕的窗，不是問句：名單可以有三十行，而「這幾個檔**没有**復原」是最
    /// 不該從狀態欄滑過去的一句話。IntelliJ 同樣用一扇窗交代它。
    ReplaceUndoneInPart,
    /// **A save failed halfway and the old text could not be put back**:
    /// where the one whole copy of it is, said in the central window, whose
    /// body takes the path whole on as many rows as it needs; the status
    /// line would cut it. One button, as the window above.
    OldTextKept,
    /// **`d` on a picker's list**: move this file or folder to the trash.
    /// Only `y` does; every other key keeps it ([`Editor::answer_query`]).
    TrashFile { path: PathBuf },
    /// **A project folder carries its own copy of a language server**
    /// (`.venv/bin`, `.pixi/envs/…`), and nobody has said whether its programs
    /// may run. Any file in a cloned folder can be one of them, so it is
    /// asked once, before it starts; the answer goes to the front end, which
    /// keeps it ([`LspControl::Trust`]). The filters a repository's own
    /// settings have git run are asked about the same way
    /// ([`Editor::ask_about_a_repositorys_filters`]).
    WorkspaceTrust { folder: PathBuf },
}

/// An error from running an editor command.
#[derive(Debug)]
pub enum EditorError {
    /// The command line could not be parsed.
    Command(CommandError),
    /// An I/O error occurred (e.g. while opening or saving a file).
    Io(io::Error),
    /// `:q` on a buffer with unsaved changes (use `:q!` to discard them).
    UnsavedChanges,
    /// `:w` with no path on a buffer that has no file name yet.
    NoFileName,
}

impl fmt::Display for EditorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EditorError::Command(e) => write!(f, "{e}"),
            EditorError::Io(e) => write!(f, "{e}"),
            EditorError::UnsavedChanges => {
                write!(f, "{}", say!("buffer.unsaved-changes"))
            }
            // A dead end otherwise: this is the first thing a new file says
            // back, and 「没有檔名」 alone does not tell you how to give it one.
            EditorError::NoFileName => {
                write!(f, "{}", say!("buffer.no-name-yet"))
            }
        }
    }
}

impl std::error::Error for EditorError {}

impl From<CommandError> for EditorError {
    fn from(e: CommandError) -> Self {
        EditorError::Command(e)
    }
}

impl Editor {
    /// Create an editor with a single empty scratch buffer.
    pub fn new() -> Self {
        let mut editor = Editor {
            buffers: vec![Buffer::scratch()],
            current: 0,
            mode: Mode::Normal,
            sel: crate::selection::Selections::at(0),
            last_file: None,
            sift: None,
            edit_nth: None,
            command_line: String::new(),
            command_caret: 0,
            lookfor_focus: 0,
            command_history: Vec::new(),
            last_command_here: None,
            search_history: Vec::new(),
            history_at: None,
            history_shell: false,
            status: String::new(),
            pending: Pending::None,
            confirming: None,
            command_failed: false,
            operator_count: None,
            extend: false,
            vim_lines: false,
            register: String::new(),
            register_grid: None,
            registers: HashMap::new(),
            register_parts: Vec::new(),
            parts_round: 0,
            edit_round: 0,
            yanks: Vec::new(),
            pending_register: None,
            register_count: None,
            every_selection_whole_lines: None,
            paste_copies: 1,
            paste_fixes_indent: false,
            paste_goes_past: false,
            insert_register_how: None,
            insert_began: None,
            insert_restart: None,
            session_names: Vec::new(),
            storing_a_yank: false,
            use_reg_one: false,
            take_the_break: false,
            operator_search: None,
            search_count: None,
            lines_from: None,
            recording: None,
            recording_from: 0,
            recording_commits: Vec::new(),
            motion_extend: None,
            acting_as_vim: None,
            recording_into: '@',
            last_recorded: None,
            last_played: None,
            replaying: false,
            macro_queue: std::collections::VecDeque::new(),
            macro_depth: 0,
            macro_level: (0, false, 0),
            macro_failed: false,
            binding_depth: 0,
            binding_is_mine: false,
            normal_depth: 0,
            plain_keys: false,
            yank_lit: None,
            flavor: yumete_cjk::Flavor::default(),
            page_lines: 20,
            half_page: None,
            windows_restored: Vec::new(),
            page_top: 0,
            select_the_seam: false,
            page_columns: 10,
            last_search: String::new(),
            search_forward: true,
            search_stand: None,
            search_hit_lines: Vec::new(),
            key_aliases: HashMap::new(),
            user_aliases: HashMap::new(),
            user_select: HashMap::new(),
            keymap_user: Default::default(),
            user_insert: HashMap::new(),
            user_table: HashMap::new(),
            key_labels: HashMap::new(),
            insert_aliases: HashMap::new(),
            insert_held: String::new(),
            place_bindings: Default::default(),
            place_inherits: true,
            key_preset: yumete_cjk::KeyPreset::Helix,
            which_wrap: String::new(),
            alias_held: String::new(),
            normal_tree: Default::default(),
            select_tree: Default::default(),
            table_tree: Default::default(),
            table_select_tree: Default::default(),
            node_held: None,
            node_trail: Vec::new(),
            key_shapes: Default::default(),
            keys_on_hold: false,
            group_count: None,
            alias_count: None,
            expanding_alias: false,
            replaying_held: false,
            z_digits: None,
            segmenter: Box::new(CategorySegmenter),
            word_completion: 7,
            word_index: HashMap::new(),
            words_read_in_insert: false,
            opened_past_the_end: false,
            lent_past_the_end: None,
            redraw: false,
            line_words: HashMap::new(),
            run_texts: HashMap::new(),
            reader: Box::new(NoReader),
            project_words: std::rc::Rc::new(RefCell::new(yumete_cjk::WordList::default())),
            own_words: yumete_cjk::WordList::default(),
            hard_wrap: 0,
            line_numbers_baseline: LineNumbers::Absolute,
            line_numbers_chosen: None,
            links: None,
            links_building: None,
            links_look: crate::links::Look::List,
            links_shut: links::folded_at_first(),
            links_row_keys: Vec::new(),
            links_mentions: RefCell::default(),
            wiki: crate::wiki::Wiki::default(),
            wiki_mark: crate::wiki::Mark::Color,
            detected_words: yumete_cjk::WordList::default(),
            detect_request: None,
            fill_request: None,
            no_picker_room: None,
            word_memo: std::rc::Rc::new(RefCell::new(yumete_cjk::SegmentMemo::default())),
            show_segmentation: false,
            word_mark: yumete_cjk::WordMark::default(),
            hud: Hud::default(),
            word_level: yumete_cjk::WordLevel::default(),
            words_request: false,
            table_rules: crate::table::Rules::default(),
            table_row_lines: 0,
            table_numbers: true,
            outline_levels: None,
            typewriter: false,
            focus: false,
            wheel_step: 3,
            ime_available: false,
            chaifen_available: false,
            definition_preview: false,
            screenshot_request: None,
            dictionary_query: None,
            definition_query: None,
            references_query: None,
            asked_refs_from: None,
            highlights_query: None,
            asked_highlights_from: None,
            symbols_query: None,
            symbols_wanted: None,
            quit_from_binding: false,
            rename_query: None,
            lsp_control: None,
            grown_from: Vec::new(),
            format_query: None,
            asked_format_from: None,
            actions_query: None,
            offered_actions: Vec::new(),
            command_query: None,
            asked_where_from: None,
            definition_kind: crate::lsp::Goto::Definition,
            say_it_again: false,
            group_opened_by: None,
            config_file: None,
            config_reload: false,
            config_back: false,
            config_check: false,
            settings_request: false,
            settings_target: None,
            settings_open: false,
            genda_asks: Vec::new(),
            genda_article: None,
            genda_open: false,
            word_page_request: false,
            word_page_open: false,
            word_page_close: false,
            genda_switches: crate::genda::Switches::default(),
            hover_query: None,
            hovered: None,
            info_asked: None,
            info_hushed: None,
            // 啓動時的 cwd，記下來。Warning: **不是每次問的時候再去取**——那就
            // 成了「進程此刻的 cwd」，而這一格的意思是「你敲 yumete 的那個目
            // 錄」。眼下没有誰 `chdir`，所以兩者相同；記下來是為了它一直相同。
            working_dir: std::env::current_dir().ok(),
            working_dir_before: None,
            info_live: None,
            docs_asked_at: None,
            docs_moved: None,
            info_scroll: 0,
            server_line: None,
            server_busy_since: None,
            server_missing: false,
            completion_query: None,
            completion_at: None,
            completion_sent: None,
            completion_by_hand: false,
            offering: None,
            dictionary: None,
            windows: crate::window::Windows::one(),
            text_area: std::cell::Cell::new(None),
            status_rows: std::cell::Cell::new(1),
            panes: std::collections::HashMap::new(),
            live: 1,
            window_history: Vec::new(),
            rulers: Vec::new(),
            number_fill: false,
            line_breaks: false,
            centre: true,
            zen: false,
            scrollbar: true,
            scrollbar_marks: ScrollbarMarks::default(),
            heading_path: false,
            cell_past_the_row: std::cell::Cell::new(false),
            diff_gutter: false,
            vcs: HashMap::new(),
            vcs_base: HashMap::new(),
            vcs_asked: HashMap::new(),
            vcs_head: HashMap::new(),
            blame_on: false,
            blame: HashMap::new(),
            canonical: RefCell::new(HashMap::new()),
            canonical_missing: RefCell::new(HashMap::new()),
            problems: crate::problem::Problems::default(),
            object_missed: false,
            indent_hint: crate::zong::IndentHint::default(),
            auto_pairs: AutoPairs::default(),
            undo_steps: UndoSteps::default(),
            stepped_over: false,
            selections_restored: false,
            undo_lands_at: None,
            undo_lands_bytes: None,
            indent_symbol: "↵".to_string(),
            count: None,
            edit_keys: Vec::new(),
            edit_visual: None,
            recall_exact: false,
            line_from_visual: false,
            heading_folds: true,
            block_comment_lines: true,
            edit_revision: (0, 0),
            last_edit_keys: Vec::new(),
            last_edit_visual: false,
            edit_was_insert: false,
            last_insert_keys: Vec::new(),
            last_replacement: String::new(),
            last_vim_substitute: String::new(),
            last_substitution: None,
            search_offset: search::SearchOffset::None,
            forced_motion: None,
            marks: HashMap::new(),
            repeating_edit: false,
            insert_recording: String::new(),
            last_inserted: String::new(),
            inserted_again: String::new(),
            fresh_indent: None,
            insert_untouched: None,
            insert_again: 0,
            searching: None,
            filling: None,
            in_the_background: false,
            search_generation: 0,
            search_progress: std::sync::Arc::default(),
            one_normal_key: None,
            back_after_the_line: None,
            one_normal_eol: None,
            overwriting: false,
            overwritten: Vec::new(),
            insert_opened: None,
            last_find: None,
            indent_width_global: 4,
            tab_spaces_global: true,
            annotation_request: None,
            scheme_request: None,
            session_root: None,
            reopen_request: None,
            file_info_request: false,
            signature: None,
            signature_query: None,
            signature_asked_at: None,
            restore_caret: false,
            block: None,
            block_insert: None,
            block_op: None,
            block_replace: false,
            block_repeat: None,
            register_block: false,
            register_block_width: 0,
            block_registers: HashMap::new(),
            charwise_breaks: std::collections::HashSet::new(),
            lines_at_key: false,
            insert_keeps_tail: false,
            windows_selecting: false,
            keep_anchor_while_inserting: false,
            swap_asked: None,
            swapping_is_fine: false,
            signature_on: None,
            signature_doc_query: None,
            signature_due: None,
            signature_again: false,
            signature_triggers: HashMap::new(),
            quiet_view: false,
            theme_request: None,
            front_values: HashMap::new(),
            theme_replayed: false,
            trial: None,
            previewing: false,
            clipboard_request: None,
            clipboard_read: None,
            clipboard_peek: false,
            clipboard_seen: None,
            render: Render::Basic,
            sequence: None,
            sort_keys: Vec::new(),
            jumped: false,
            centring: None,
            sat_at: std::cell::Cell::new(None),
            scrolloff_seen: std::cell::Cell::new(0),
            scrolloff_asked: std::cell::Cell::new(None),
            scrolled_at: std::cell::Cell::new(None),
            side_seen: std::cell::Cell::new((0, 0)),
            float_room: std::cell::Cell::new(None),
            sidebar_room: std::cell::Cell::new(None),
            side_gutter: std::cell::Cell::new(0),
            side_aim: std::cell::Cell::new(None),
            aim: None,
            pane_aims: HashMap::new(),
            language_run: None,
            preview_request: None,
            open_request: None,
            preview_at: None,
            browser: None,
            books: RefCell::new(books::Books::default()),
            steered: None,
            #[cfg(test)]
            documents_asked: std::cell::Cell::new(0),
            formula_painter: None,
            preview_look: None,
            preview_pdf: None,
            typesetting: None,
            preview_fit: PreviewFit::default(),
            preview_theme: false,
            preview_vertical: true,
            preview_fonts: String::new(),
            page_steps: Vec::new(),
            page_count: None,
            sidebar_count: None,
            page_g: false,
            page_z: false,
            shell_request: None,
            suspend_request: false,
            last_bang: None,
            pipe_at: None,
            table: None,
            open_notice: None,
            table_level: TableLevel::default(),
            show_detail: None,
            table_bypass: std::cell::Cell::new(false),
            drafts_dir: None,
            reads_drafts: true,
            build: String::new(),
            opened_empty: false,
            start_note: String::new(),
            where_config: None,
            where_data: None,
            key_sources: key_sources::KeySources::default(),
            key_hint_shown: None,
            key_hint_before: None,
            remembers: true,
            keeps_history: true,
            history_clock: None,
            history_warned: false,
            history_mode: crate::versions::HistoryMode::Open,
            history_commits: Vec::new(),
            revision_commits: Vec::new(),
            revision_message: RefCell::new(None),
            history_of: None,
            history_read: RefCell::new(None),
            compared: None,
            revision_files: RefCell::new(None),
            surround_shown: None,
            surround_asking: None,
            surround_around: surround::Around::Text,
            data_dir: None,
            session_file: None,
            session_view: None,
            turned_for_table: None,
            diff_view: None,
            diff_marked: None,
            diff_fold: false,
            zong_gap: None,
            margin: yumete_cjk::Margin::default(),
            sentences: false,
            indent: 0,
            indent_folds: true,
            cell_folds: None,
            crossed_tables: false,
            pages_vertical: 1,
            pages_horizontal: 1,
            pages_on_screen: 1,
            hits: None,
            jumps: Vec::new(),
            jump_at: 0,
            seen_here: Vec::new(),
            just_switched: false,
            walking_jumps: false,
            key_index: RefCell::new(None),
            ruby_target: None,
            value_label: String::new(),
            value_plain: false,
            value_keeps_language: false,
            value_answer: None,
            completion: None,
            reference: None,
            completion_dismissed: None,
            tatechuyoko: 0,
            hanging: false,
            export: crate::export::Settings::default(),
            viewing: Cell::new(None),
            viewing_wrap: Cell::new(None),
            query: None,
            query_unseen: false,
            oversize_answered: false,
            encodings_to_ask: Vec::new(),
            end_of_line_diagnostics: None,
            modeline: true,
            editorconfig: true,
            #[cfg(test)]
            editorconfig_stop: std::fs::canonicalize(std::env::temp_dir()).ok(),
            #[cfg(not(test))]
            editorconfig_stop: None,
            segment_memo: memo::LineMemo::default(),
            meter: false,
            meter_memo: memo::LineMemo::default(),
            notes: false,
            note_memo: memo::LineMemo::default(),
            tab_memo: memo::LineMemo::default(),
            width_memo: memo::LineMemo::default(),
            fold_cache: RefCell::new(None),
            fold_view: RefCell::new(None),
            fold_generation: 0,
            fold_stays_closed: false,
            fold_return: None,
            fold_width: std::cell::Cell::new(80),
            drawn_columns: std::cell::RefCell::new(None),
            markup_memo: memo::LineMemo::default(),
            ruby_memo: memo::LineMemo::default(),
            block_cache: RefCell::new(None),
            typst_frames: RefCell::new(Vec::new()),
            typst_scan: RefCell::new(None),
            typst_cuts: RefCell::new(std::rc::Rc::new(Vec::new())),
            code_colours: true,
            long_line: Some(Self::LONG_LINE),
            code_cache: RefCell::default(),
            count_cache: RefCell::default(),
            line_counts: RefCell::default(),
            bib_cache: RefCell::default(),
            page_headings: RefCell::default(),
            served: Default::default(),
            pad_cache: RefCell::new(None),
            md_cache: RefCell::new(None),
            pipe_region: memo::Recent::new(render::REMEMBERED_TABLES),
            band_cache: memo::Recent::new(render::REMEMBERED_TABLES),
            shell_memo: RefCell::new(None),
            md_tables: RefCell::new(None),
            candidate: Vec::new(),
            ghost: None,
            ghost_fit: RefCell::new(None),
            ghost_text: false,
            ghost_wished: false,
            ruby: Dialects::only(crate::ruby::Dialect::Html),
            ruby_drawn: true,
            ruby_markdown: None,
            layout_wanted: Layout::default(),
            vertical_keys: yumete_cjk::VerticalKeys::default(),
            zong_length: DEFAULT_ZONG_LENGTH,
            zong_motion: false,
            soft_wrap: true,
            wrap_width: None,
            tab_stop_global: 8,
            measure: None,
            zong_measure: None,
            autosave: true,
            last_swap: None,
            swap_warned: false,
            exit_code: 0,
            swap_cursor: 0,
            swap_backlog: false,
            readonly_default: false,
            pager: false,
            inflow: None,
            // **出廠開着**。理由與三道安全閘見
            // `yumete_config::EditorConfig::reload_auto`。
            reload_auto: true,
            last_disk_check: None,
            reload_warned: false,
            compiled: RefCell::new(None),
            smart_case: true,
            picker: None,
            last_picker: None,
            picker_browse: false,
            picker_box: false,
            picker_box_was: (String::new(), None),
            picked_for_commands: None,
            file_asking: None,
            trash_folder: None,
            preview_seen: RefCell::new(None),
            paged: RefCell::new(None),
            preview_rows: Cell::new(None),
            preview_reads: preview_paging::Reads::default(),
            panels: [None, None],
            panel_built: [None, None],
            panel_owed: None,
            outline_cost: std::time::Duration::ZERO,
            outline_never_waits: false,
            panel_builds: 0,
            heading_paths: RefCell::default(),
            heading_path_owed: Cell::new(None),
            heading_path_builds: Cell::new(0),
            last_view: [None, None],
            width: [crate::sidebar::Width::default(); 2],
            window: (u16::MAX, u16::MAX),
            panel_focus: None,
            // 檔案/緩衝區/大綱 on the left — 「what is there, and where am
            // I in it」; 字典/詳情 on the right — 「what is this thing I am
            // standing on」. Two questions, two columns.
            search: crate::search_panel::Search::new(),
            search_preview: None,
            replaced_in: Vec::new(),
            replace_this_file: None,
            insert_final_newline: true,
            yank_whole_lines: false,
            owed_search: false,
            owed_replace: None,
            replace_paused: false,
            replace_queue: Vec::new(),
            replace_tally: 0,
            replace_skipped: 0,
            replace_home: 0,
            labels: Vec::new(),
            jump_typed: String::new(),
            seeking: None,
            owed_seek: None,
            owed_jump: false,
            page_span: (0, 0),
            page_top_row: None,
            status_fades: None,
            dictionary_anchor: None,
            wiki_pinned: None,
            panel_scroll: 0,
            wiki_scroll: std::cell::Cell::new((0, usize::MAX)),
            default_syntax: None,
            syntax_by_name: HashMap::new(),
            listing_root: None,
            listing_jumps: None,
            last_listing: None,
            listing_marks: std::cell::RefCell::new(None),
            visited: Vec::new(),
            usage_groups: Vec::new(),
            opened_with: HashMap::new(),
            time_offset: None,
        };
        // **The default segmenter goes on the same way every other one does**
        // (#491). Built straight into the field it was the one segmenter in the
        // program *not* wrapped in `WithWords`, so a front end that never got
        // as far as installing a dictionary had the book's own names and
        // everything 自動認詞 found silently doing nothing. Nobody would see
        // it: `detected_word_count()` counts them, and they are simply never
        // consulted.
        editor.set_segmenter(Box::new(CategorySegmenter));
        editor
    }

    // Grids — table mode, `|` tables and delimited text — are in
    // `editor/tables.rs` (#296).

    /// **`z` 那一層放在哪一行**。
    ///
    /// Warning: 屏幕上只有三個位置值得一個鍵：頂、中、底。helix 的 `z` 層還有 `zm`（橫向居
    /// 中），而這個倉橫向滾動只在 `:view-wrap` (off) 下才動得起來，那時整段是一行——
    /// 「橫向居中」在一行裏没有意義。
    pub fn aim_the_page(&mut self, aim: Aim) {
        self.aim = Some(aim);
        self.status = match aim {
            Aim::Top => say!("page.aimed-top"),
            Aim::Middle => say!("page.aimed-middle"),
            Aim::Bottom => say!("page.aimed-bottom"),
            // 滾一行不報話：連按十下 `zj` 的時候，狀態欄說十遍同一句話是噪音。
            Aim::Row(_) => return,
        };
    }

    pub fn jumped(&self) -> bool {
        self.jumped
    }

    /// **這一幀有人指定了光標坐在第幾行嗎**——`zt`/`zz`/`zb`/`zj`/`zk`，以及
    /// 翻頁那一族（`Editor::move_page`）。
    ///
    /// 繪製那一層問它，是為了讓自己那幾條「貼邊就推一把」的修正讓路：指定過的
    /// 位置是讀者剛剛親口說的，推一把就把它推没了。
    pub fn aimed(&self) -> bool {
        self.aim_here().is_some()
    }

    /// **The aim, for the window being drawn**: the live window's, and
    /// while another window is drawn through [`Self::view_pane`], that
    /// window's own ([`Self::pane_aims`]). An aim is what a key or a scroll
    /// asked of *one* page; a window drawn beside it that took the aim as
    /// its own would move its own caret's row to match, and scroll with a
    /// window it is not.
    fn aim_here(&self) -> Option<Aim> {
        match self.viewing.get() {
            None => self.aim,
            Some(viewing) => self.pane_aims.get(&viewing.window).copied(),
        }
    }

    /// **Replace the whole document**, as one undoable edit.
    ///
    /// What a formatter does: the buffer went out, this came back, and `u`
    /// takes it back like any other change. Returns whether anything moved —
    /// an edit that changes nothing must not earn an undo point.
    ///
    /// The cursor keeps its place by character index, clamped: a formatter
    /// moves text about and there is no honest way to follow it, but landing
    /// near where you were beats landing at the top.
    pub fn replace_everything(&mut self, text: &str) -> bool {
        if self.current_buffer().text() == text {
            return false;
        }
        // The check every other whole-document rewrite makes (#350): lifting
        // the cell guard is exactly the moment a row can silently gain or lose
        // a cell, and a formatter that reflows a 拆分表 is the likeliest way.
        if let Some(why) = self.substitution_breaks_the_grid(text) {
            self.status = why;
            return false;
        }
        let at = self.sel.head();
        self.snapshot();
        let len = self.current_buffer().char_count();
        let done = self.without_cell_guard(|e| e.current_buffer_mut().rewrite(0..len, text));
        if !self.applied(done) {
            return false;
        }
        self.set_cursor(at.min(self.current_buffer().char_count()));
        self.clamp_cursor();
        self.forget_the_document();
        true
    }

    /// Take the language command the reader asked for, if any.
    pub fn take_language_run(&mut self) -> Option<LanguageRun> {
        self.language_run.take()
    }

    /// Say where the running typesetter's page is — or that there is none.
    ///
    /// The front end owns the process, so it is the front end that knows.
    pub fn set_preview_at(&mut self, url: Option<String>) {
        self.preview_at = url;
    }

    /// Say what draws a TeX formula when a page is exported to HTML.
    ///
    /// The front end owns the renderer, so it is the front end that hands it
    /// over; this crate does not carry KaTeX's fonts.
    pub fn set_formula_painter(&mut self, painter: crate::export::Painter) {
        self.formula_painter = Some(painter);
    }

    /// **Say how the Markdown preview draws a text**: its
    /// fonts and the theme's colours in the mood shown, which
    /// `:export-as-preview` writes into the page. The front end hands it
    /// over again whenever the theme or the mood changes.
    pub fn set_preview_look(&mut self, looker: crate::as_preview::Looker) {
        self.preview_look = Some(looker);
    }

    /// **Say how the Markdown preview is drawn as a PDF**,
    /// which `:export-as-preview pdf` writes. The front end hands it over
    /// again whenever the theme or the mood changes.
    pub fn set_preview_pdf(&mut self, maker: crate::as_preview::PdfMaker) {
        self.preview_pdf = Some(maker);
    }

    /// The running typesetter's address, for the status bar and for `:preview`.
    pub fn preview_at(&self) -> Option<&str> {
        self.preview_at.as_deref()
    }

    pub fn take_preview_request(&mut self) -> Option<Preview> {
        self.preview_request.take()
    }

    /// The web page `gL` was pressed on, once.
    pub fn take_open_request(&mut self) -> Option<String> {
        self.open_request.take()
    }

    /// **Where the cursor should sit on the page**, in rows from its top.
    ///
    /// One answer, asked by all three drawing surfaces — the horizontal page,
    /// the vertical one and the grid — because 「where does the cursor sit」 is
    /// one question and three copies of it is how two of them came to miss
    /// typewriter mode entirely.
    ///
    /// `distance` is how far the cursor is from the page's top, if it is on the
    /// page at all; `last` is the page's last row. `None` means 「leave the
    /// page where it is」.
    /// **光標上一幀坐在第幾行**（竪排是第幾縱），`None` ＝ 還没畫過。
    ///
    /// 由 [`Editor::page_inset`] 自己記下——它就是決定這件事的那一支，而三個
    /// 繪製面都問它，所以記在這裏三面通用。`C-d`／`C-u` 要的正是這個數：翻頁
    /// 是**視窗**走半頁，光標跟着走，於是它在屏幕上一動不動（見
    /// `Editor::move_page`）。
    pub fn sat_at(&self) -> Option<usize> {
        self.sat_at.get()
    }

    /// The front end says how the page is scrolled sideways: the columns
    /// off its left and the columns of text it shows.
    pub fn note_sideways(&self, left: usize, page: usize) {
        self.side_seen.set((left, page));
    }

    /// The front end says how many rows the float it drew can still scroll:
    /// `Some(0)` when it all shows, or when no float is drawn; `None` when it
    /// could not count them (vertical text), and the text's own lines count.
    pub fn note_float_room(&self, room: Option<usize>) {
        self.float_room.set(room);
    }

    /// The front end says how many rows the 信息 panel it drew in a sidebar
    /// can still scroll, counted as drawn: `Some(0)` when it all shows, or
    /// when no such panel is drawn; `None` when it could not count them, and
    /// the text's own lines count.
    pub fn note_sidebar_room(&self, room: Option<usize>) {
        self.sidebar_room.set(room);
    }

    /// The columns of text the page shows and the gutter's beside them,
    /// said before the keys; the offset stays as the last frame left it.
    pub fn note_side_width(&self, page: usize, gutter: usize) {
        let (left, _) = self.side_seen.get();
        self.side_seen.set((left, page));
        self.side_gutter.set(gutter);
    }

    /// The sideways scroll a key asked for (`zl`, `zs`, helix's `zm`), once.
    pub fn take_side_aim(&self) -> Option<usize> {
        self.side_aim.take()
    }

    /// The scrolloff the config asks for, unclamped: a page of six rows with
    /// scrolloff 5 keeps two above the cursor and three below it, where the
    /// clamped value would say two and two.
    pub fn note_scrolloff(&self, asked: usize) {
        self.scrolloff_asked.set(Some(asked));
    }

    /// Whether the page stays where a vim scroll left it, the cursor not
    /// having moved since (see `page_inset`). The live window's page only:
    /// a window drawn beside it was not the one scrolled.
    pub fn holds_the_page(&self) -> bool {
        self.viewing.get().is_none()
            && self.keymap_rules().vim_scrolling
            && self.scrolled_at.get() == Some((self.sel.head(), self.current_buffer().revision()))
    }

    /// `before`: whether a cursor off the page is above it.
    pub fn page_inset(
        &self,
        distance: Option<usize>,
        before: bool,
        last: usize,
        scrolloff: usize,
    ) -> Option<usize> {
        let answer = self.page_inset_now(distance, before, last, scrolloff);
        // A window drawn beside the live one answers for its own page and
        // leaves the live window's notes alone: what the scrolls read back
        // is the live window's last frame, not the last window drawn.
        if self.viewing.get().is_some() {
            return answer;
        }
        self.scrolloff_seen.set(scrolloff);
        let here = (self.sel.head(), self.current_buffer().revision());
        match self.aim.is_some() {
            true => self.scrolled_at.set(Some(here)),
            false if self.scrolled_at.get() != Some(here) => self.scrolled_at.set(None),
            false => {}
        }
        // 記下光標**實際**坐在第幾行：回了一個位置就是那個，回「別動」就是它本來
        // 那個。畫一幀問一次，所以這一格永遠是上一幀的事實。
        self.sat_at.set(answer.or(distance));
        answer
    }

    fn page_inset_now(
        &self,
        distance: Option<usize>,
        before: bool,
        last: usize,
        scrolloff: usize,
    ) -> Option<usize> {
        // **`z` 那一層先說話**：讀者剛剛親口說了這一行要坐在哪。
        //
        // Warning: **`zt` 瞄的是第 `scrolloff` 行，不是第 0 行**，`zb` 同理往回留一截。
        // 這一條不是「順便也留點餘地」，是**它停不停得住的唯一條件**：這個覆蓋是一次性
        // 的（下一個鍵按下去就清掉），而視口是靠下一幀的 `page_inset` 回一句「別動」
        // 纔留在原地的。瞄第 0 行的話，下一幀底下那一句 `d < scrolloff` 立刻把它推開
        // ——按完 `zt` 隨便動一下，頁面自己往下跳三行。vim 的 `zt` 也是留 `scrolloff`
        // 的，同一個理由。
        if let Some(aim) = self.aim_here() {
            // With scrolloff at least half the window, vim's `zt` `zz` `zb`
            // land where its scrolling functions count them to, a line or
            // two off any rule near the file's ends (see `vim_view`).
            let asked = self.scrolloff_asked.get().filter(|&so| 2 * so > last);
            if let (true, Some(so), Aim::Top | Aim::Middle | Aim::Bottom) =
                (self.keymap_rules().vim_scrolling, asked, aim)
            {
                let lines = crate::motion::last_line(self.current_buffer().rope()) + 1;
                return Some(
                    vim_view::z_row(aim, self.cursor_line(), lines, last + 1, so).min(last),
                );
            }
            return Some(match aim {
                Aim::Top => scrolloff,
                Aim::Middle => last / 2,
                // vim never scrolls past the file's end for `zb`: the margin below is no more than the lines
                // there are.
                Aim::Bottom if self.keymap_rules().vim_scrolling => {
                    let rope = self.current_buffer().rope();
                    let after = crate::motion::last_line(rope).saturating_sub(self.cursor_line());
                    last.saturating_sub(scrolloff.min(after))
                }
                Aim::Bottom => last.saturating_sub(scrolloff),
                // Warning: **夾在 `scrolloff` 裏頭**，同上面那一段說的理由：坐到邊上去
                // 的話下一幀自己又被推開，滾一行變成跳三行。
                // `max` then `min`: with very few rows the bounds can cross,
                // and `clamp` panics on that.
                // Under vim the scrolls kept scrolloff themselves, and at
                // the ends of the file none is kept (nvim's
                // `cursor_correct`); the page stops at the file's end.
                Aim::Row(row) if self.keymap_rules().vim_scrolling => row.min(last),
                Aim::Row(row) => row.max(scrolloff).min(last.saturating_sub(scrolloff)),
            });
        }
        // **A page vim scrolled stays until the cursor moves** or the text
        // changes (nvim keeps its topline valid till then): `C-f` at the end
        // leaves the last line at the top, inside scrolloff, and a count
        // typed next must not pull the page back.
        let here = (self.sel.head(), self.current_buffer().revision());
        if self.keymap_rules().vim_scrolling
            && distance.is_some()
            && !self.typewriter
            && self.scrolled_at.get() == Some(here)
        {
            return None;
        }
        // Typewriter: the row being written stays in the middle and the paper
        // moves under it. Every move is a jump, which is what that means.
        if self.typewriter {
            return Some(last / 2);
        }
        let vim = self.keymap_rules().vim_scrolling;
        let centres = match self.centring {
            Some(Centring::OffPage) => true,
            // Until the cursor moves on (a click or the wheel can move it
            // with no key).
            Some(Centring::At(at)) => at == self.sel.head(),
            None => false,
        };
        // helix's definitions and pickers centre even a place on screen.
        if !vim && centres && matches!(self.centring, Some(Centring::At(_))) {
            return Some(last / 2);
        }
        // **helix halves a large scrolloff unevenly** (`view.rs`): above the
        // cursor no more than (h−1)/2 rows, below it no more than h/2, so on a
        // ten-row page scrolloff 5 keeps four above and five below.
        let below = match vim {
            true => scrolloff,
            false => self.scrolloff_asked.get().map_or(scrolloff, |asked| {
                asked.min(last.div_ceil(2)).max(scrolloff)
            }),
        };
        match distance {
            // On the page with room to spare: leave it alone. A jump to a
            // line on screen (`H` `M` `L`, helix's `gt` `gc` `gb`, `n` to a
            // hit in view) leaves it too, as in vim and helix.
            Some(d) if d >= scrolloff && d + below <= last => None,
            Some(d) if d < scrolloff => Some(scrolloff),
            Some(_) => Some(last.saturating_sub(below)),
            // Off the page, vim's horizontal page has its own rule; its
            // other surfaces centre. So do helix's searches and jump list;
            // helix's other moves scroll as little as scrolloff allows
            // (`ge` on 200 lines, 22 rows, scrolloff 5, leaves
            // line 184 at the top, not 190).
            None if vim || centres => Some(last / 2),
            None if before => Some(scrolloff),
            None => Some(last.saturating_sub(below)),
        }
    }

    /// Whether everything but the 段 being written stands back (焦點模式).
    pub fn focus(&self) -> bool {
        self.focus
    }

    /// Whether `:view-meter` is on — the setting, which the status line reports.
    ///
    /// **Not the question the page asks.** A page wants
    /// [`Self::meter_drawn`]: with the 平仄 asked for and no 拆分表 to read
    /// them out of, the setting is on and every mark is empty.
    pub fn meter(&self) -> bool {
        self.meter
    }

    /// Whether the 平仄 will actually be drawn (Feature #247).
    ///
    /// The margin they go in is a **cell off every 縱 on the page**, bought
    /// before a line is asked for its marks. Bought on the setting alone, a
    /// `:view-meter` (on) with no 拆分表 installed reflowed the whole page to make
    /// room for a column that can never hold anything — while the status line
    /// was busy saying there is no reading table. The command says so
    /// *instead* of drawing an empty margin, which is what it always claimed.
    pub fn meter_drawn(&self) -> bool {
        // 平仄 live in the margin lane, down the page and across it, so no lane
        // means nowhere to draw them — suppressed, not turned off.
        self.meter && self.reader.available() && self.margin.shown()
    }

    /// Whether the cursor's row is kept in the middle of the page.
    pub fn typewriter(&self) -> bool {
        self.typewriter
    }

    /// How far one notch of the mouse wheel moves (Feature #222).
    pub fn wheel_step(&self) -> usize {
        self.wheel_step
    }

    /// Set how far one notch of the wheel moves. Zero is the terminal's own
    /// step — one unit a notch — not 「do not scroll」.
    pub fn set_wheel_step(&mut self, step: usize) {
        self.wheel_step = step.max(1);
    }

    /// Whether the row of column numbers is drawn.
    pub fn table_numbers(&self) -> bool {
        self.table_numbers
    }

    /// What the status line says about where the cursor is in a grid.
    ///
    /// Which column, and what a step moves by — the second matters because
    /// `Tab` changes what every arrow key does, and a mode you cannot see is a
    /// mode you will be surprised by.
    pub fn table_status(&self) -> Option<String> {
        // There has to *be* a view; nothing else about it is wanted here any
        // more (see the note on the tail below).
        self.table()?;
        if !self.table_here() {
            return None;
        }
        let (_, cell) = self.cell_position()?;
        // **This** table's headings, not the schema's: standing in the second
        // table of a document, the status line named the first table's columns.
        let headings = self.table_headings();
        let name = headings
            .get(cell)
            .cloned()
            .unwrap_or_else(|| format!("+{}", cell + 1 - headings.len()));
        // Warning: **No 「· 字」 tail** (#496). Spelling the grain out here and
        // again in the hint row's title would say what the `T` key is already
        // standing there saying, which is obvious. The status line is a scarce row; what is on it has to be
        // something not said anywhere else.
        Some(name)
    }
}

impl Default for Editor {
    fn default() -> Self {
        Self::new()
    }
}

/// A place a mark names.
///
/// By **path and line**, not by buffer index and character offset: a mark is
/// meant to survive the afternoon, and in that time the buffer list will have
/// been reordered and the file edited. A buffer with no file keeps its index,
/// because there is nothing else to call it by.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Spot {
    /// A file, the line and the column in it.
    InFile(PathBuf, usize, usize),
    InBuffer(u64, usize),
}

/// **跟着光標的那一問，等光標停穩多久**。
///
/// 同服務器那一頭等打字停下來的那個數（`server.rs` 的 `SETTLE`）。按住 `j` 連走
/// 的時候一格都不問，手一停纔問一次。
const DOCS_SETTLE: std::time::Duration = std::time::Duration::from_millis(300);

/// How many files a session remembers.
///
/// Enough for an afternoon's chapters, and few enough that a project-wide
/// `:replace` — which opens every file it changes — cannot turn tomorrow
/// morning into a hundred-and-twenty-file startup.
const SESSION_FILES: usize = 24;

/// How many files may be remembered as 「open this one as source」 (#380).
///
/// A cap rather than a growing list: the note is a convenience about files a
/// reader still opens, and the oldest ones fall off the front.
const SOURCE_MODE_FILES: usize = 200;

/// How many lines of one prompt's history are kept.
const HISTORY: usize = 1000;

/// Add a line to a prompt's history, newest last.
///
/// An empty line is not history, and neither is the same line twice: pressing
/// `Up` should walk through *different* things you have typed.
fn remember_line(history: &mut Vec<String>, line: &str) -> bool {
    if line.trim().is_empty()
        || line.contains('\n')
        || history.last().map(String::as_str) == Some(line)
    {
        return false;
    }
    history.push(line.to_string());
    if history.len() > HISTORY {
        history.remove(0);
    }
    true
}

/// Everything one `:s` was asked to do.
struct Substitution<'a> {
    pattern: &'a str,
    replacement: &'a str,
    global: bool,
    ignore_case: bool,
    /// The `f` flag: 照字面 — the pattern is characters, not a regex.
    literal: bool,
    /// The `c` flag: stop at each match and ask.
    confirm: bool,
    count_only: bool,
    /// The `t` flag: the writer means to change how many cells a row has.
    reshape: bool,
    /// The `y` flag: readings count too — `shuzhai` replaces 書齋.
    pinyin: bool,
    /// The `j` flag: 簡繁異體 are one character — `书` replaces 書.
    glyphs: bool,
    rows: crate::command::Rows,
}

/// **What one key typed in Replace mode took**, for Backspace to give back.
enum Overwrote {
    /// The character it wrote over, or `None` past the line's end.
    Char(Option<char>),
    /// Nothing: it was Enter, which splits the line. These are the blanks
    /// after the caret that the new line's indent took the place of.
    Break(String),
}

/// The lines a `:s` will touch, already resolved to 0-based line numbers.
enum Chosen {
    /// Everything from the first to the last, inclusive.
    Span(usize, usize),
    /// Exactly these, in whatever order they were written.
    These(Vec<usize>),
}

impl Chosen {
    /// Is this line one of them?
    fn has(&self, line: usize) -> bool {
        match self {
            Self::Span(first, last) => line >= *first && line <= *last,
            Self::These(lines) => lines.contains(&line),
        }
    }
}

/// One match a `:s …c` asks about.
struct Hit {
    /// Char indices into the text the walk began on.
    start: usize,
    end: usize,
    /// What is there — the question shows it, so the writer is looking at
    /// the same thing the editor is.
    found: String,
    /// The replacement with its `$1` already resolved **for this match**.
    text: String,
}

/// A `:s …c` in the middle of asking (#415).
///
/// Not everything replaced at once — the whole point of the flag is that the writer
/// sees each match before it changes, so the walk outlives the command that
/// started it and lives here between keystrokes.
struct Confirming {
    /// `t`: the writer means to let a row's cell count change.
    reshape: bool,
    /// **Every match the walk asks about**, found once when it began: the
    /// matches the same `:s` without `c` replaces, so answering `y` to each
    /// gives what it gives, and the walk ends after the last. vim matches
    /// against the line as it was, not as the answers leave it, and so
    /// does this.
    hits: Vec<Hit>,
    /// The next one to ask about.
    next: usize,
    /// How far the answers so far have moved the text after them, in chars:
    /// a hit stands at its place plus this. Nothing else can move it, since
    /// this pending eats every key.
    shift: isize,
    changed: usize,
    skipped: usize,
    /// The writer said `a`: go through the rest without asking.
    all: bool,
    /// Whether the undo point has been taken. **One `u` undoes the whole
    /// walk**, however many matches it changed — a writer who says 「算了」
    /// after twenty `y`s means all twenty.
    snapped: bool,
    /// The rest of the `|` line the walk was typed on, run when it ends.
    rest: Option<String>,
    /// **Where vim's cursor stands when the walk ends**: at the start of
    /// the line of the last match written by `y` or `l`, on the first
    /// non-blank of it after `a`, and on the match asked about when that
    /// was answered `n`, `q` or Esc.
    land: Option<usize>,
}

/// Whether a file is something a tool produced rather than something a writer
/// wrote.
///
/// The manuscript's own words are *in* the export, so searching the export
/// finds every hit twice — the second time in a file that cannot be edited and
/// will be overwritten. The same goes for a typesetter's output.
/// **Whether `path` is the file this process's own stdout is going to.**
///
/// `None` from [`our_output`] means stdout is a terminal or a pipe — nothing on
/// disk can be it — so the walk pays one atomic read and moves on.
fn is_our_own_output(path: &Path) -> bool {
    let Some(ours) = our_output() else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(path).is_ok_and(|m| (m.dev(), m.ino()) == ours)
    }
    #[cfg(not(unix))]
    {
        let _ = (path, ours);
        false
    }
}

/// The device and inode of our stdout, **if it is a regular file**.
///
/// Asked once: a redirection cannot change under a running process, and the
/// walk asks this per file.
///
/// Warning: **`fstat(1)`, not `stat("/dev/fd/1")`.** On macOS that path is a devfs
/// entry: it reports the right inode and the **wrong device**, so the pair
/// never matches and the guard silently never fires (measured: `/dev/fd/1`
/// gave `dev 733833090`, the file itself `dev 16777230`).
#[cfg(unix)]
fn our_output() -> Option<(u64, u64)> {
    static OURS: std::sync::OnceLock<Option<(u64, u64)>> = std::sync::OnceLock::new();
    *OURS.get_or_init(|| unsafe {
        let mut st: libc::stat = std::mem::zeroed();
        if libc::fstat(1, &mut st) != 0 {
            return None;
        }
        if st.st_mode & libc::S_IFMT != libc::S_IFREG {
            return None;
        }
        Some((st.st_dev as u64, st.st_ino as u64))
    })
}

#[cfg(not(unix))]
fn our_output() -> Option<(u64, u64)> {
    None
}

fn is_build_output(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".html", ".htm", ".pdf", ".epub", ".docx"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

/// Join names for a reader, in the reader's own punctuation.
///
/// 、 in Chinese and `, ` in English. A list built with one and shown in the
/// other is the commonest way a translated program gives itself away.
fn listed(items: &[String]) -> String {
    items.join(&say!("label.comma"))
}

/// Read a block of cells out of pasted text, if that is what it is.
///
/// **Tabs first.** Every spreadsheet — Excel, Numbers, LibreOffice, a browser
/// table — puts tab-separated rows on the clipboard, and a tab is the one
/// character that never appears in a cell by accident. Commas are read only
/// when every line has the same number of them, because a paragraph with two
/// commas in it is a paragraph.
///
/// One cell is not a block: text with no tab and no line break is what `p`
/// pastes as text.
/// A delimiter as a person can read it on the status line.
///
/// A tab printed raw is a status line that says 「用「   」分欄」 — the one
/// delimiter a reader cannot see is the one this editor's own `:export tsv`
/// writes.
/// **畫不出來的分隔符要報名字。**
///
/// Warning: **空格和製表符印進句子裏是一樣的空**：`' '` 原樣掉下去的話，「照「 」
/// 分的」讀着像壞了，和製表符那一種一模一樣。報的名字就是命令
/// 自己收的那個詞（`:convert-table space pipe` 裏的 `space`），所以不是新造的說
/// 法——`Tab` 本來就是這麼來的。
fn named_delimiter(delimiter: char) -> String {
    match delimiter {
        '\t' => "Tab".to_string(),
        ' ' => "Space".to_string(),
        d => d.to_string(),
    }
}

fn sniff_grid(text: &str) -> Option<Vec<Vec<String>>> {
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return None;
    }
    let delimiter = if lines.iter().any(|l| l.contains('\t')) {
        '\t'
    } else if lines.len() > 1 {
        let commas = lines[0].matches(',').count();
        if commas == 0 || !lines.iter().all(|l| l.matches(',').count() == commas) {
            return None;
        }
        ','
    } else {
        return None;
    };
    let grid: Vec<Vec<String>> = lines
        .iter()
        .map(|l| l.split(delimiter).map(str::to_string).collect())
        .collect();
    // One cell in one row is not a block.
    (grid.len() > 1 || grid[0].len() > 1).then_some(grid)
}

/// Whether `c` is an Ideographic Description Character — U+2FF0…U+2FFF.
///
/// The operators of the 表意文字描述序列 grammar: ⿰ left-to-right, ⿱ above and
/// below, ⿲ three across, and so on. They describe an arrangement; they are not
/// characters anybody writes and no 拆分表 has a row for one.
fn is_ids_operator(c: char) -> bool {
    ('\u{2FF0}'..='\u{2FFF}').contains(&c)
}

/// Replace occurrences of `pattern` in a single line (which may include a
/// trailing newline). Returns the new line text and the number of replacements.
/// With `global`, every match is replaced; otherwise only the first.
/// Warning: **這一支收的是 `Look`，不是光禿禿的正則**。`:s` 的
/// `j`／`y` 兩個旗標要的就是這個：折過字形的式子還是一條正則，而讀音那一路**根本
/// 不是**——它是另一組跨度。兩樣都從 `Look::spans` 出來，於是這裏只認跨度，不認
/// 匹配器是哪一種。通配兩個都不開的時候 `Look::plain` 走的仍是正則那一路，`$1`
/// 照樣展得開（`Look::expand` 的 `How::Pattern` 那一臂）。
///
/// **The line is written out once, front to back**, from the text between
/// the matches and what goes in for each, so a long line with many matches
/// costs its length, not its length once a match.
fn replace_in_line(
    line: &str,
    look: &find::Look,
    replacement: &str,
    global: bool,
    vim: bool,
) -> (String, usize) {
    let picks = picks_in_line(line, look, global, vim);
    if picks.is_empty() {
        return (line.to_string(), 0);
    }
    let mut out = String::with_capacity(line.len());
    let mut copied = 0;
    for (&(b0, b1), with) in picks
        .iter()
        .zip(look.expand_each(line, &picks, replacement))
    {
        out.push_str(&line[copied..b0]);
        out.push_str(&with);
        copied = b1;
    }
    out.push_str(&line[copied..]);
    (out, picks.len())
}

/// The matches [`replace_in_line`] replaces in `line`, as byte spans.
///
/// `vim`: **vim's `:s` stops looking once it steps onto the line's end**
/// (`do_sub`'s `lastone`). After an empty match it steps one character on
/// before looking again, and after any other it does the same when the
/// pattern matches empty right where that one ended; so `:s/z*/X/g` gives
/// `XaXbXc`, not `XaXbXcX`, while `:s/$/!/` and `:s/a\|$/@/g` still write
/// at the end.
fn picks_in_line(line: &str, look: &find::Look, global: bool, vim: bool) -> Vec<(usize, usize)> {
    let spans = look.spans(line);
    if spans.is_empty() {
        return Vec::new();
    }
    let cuts: Vec<usize> = line
        .char_indices()
        .map(|(b, _)| b)
        .chain(std::iter::once(line.len()))
        .collect();
    let chosen = match global {
        true => &spans[..],
        false => &spans[..1],
    };
    // Of two matches that overlap (one by the pattern, one by the reading),
    // the first is the one replaced.
    let mut picks: Vec<(usize, usize)> = Vec::with_capacity(chosen.len());
    for &(a, b) in chosen {
        let (Some(&b0), Some(&b1)) = (cuts.get(a), cuts.get(b)) else {
            continue;
        };
        if vim && b0 == line.len() && b1 == b0 {
            if let Some(&(was0, was1)) = picks.last() {
                let steps_on = was0 == was1
                    || look
                        .find_from(line, was1)
                        .is_some_and(|(_, a, b)| a == was1 && b == was1);
                let next = line[was1..]
                    .chars()
                    .next()
                    .map_or(was1, |c| was1 + c.len_utf8());
                if steps_on && next >= line.len() {
                    continue;
                }
            }
        }
        if picks.last().is_none_or(|&(_, end)| b0 >= end) {
            picks.push((b0, b1));
        }
    }
    picks
}

/// **The matches a `:s …c` asks about**, line by line, with what each would
/// become: the same matches [`replace_in_line`] replaces, in char indices
/// of the text. `ending` is the break a last line with none gets when its
/// replacement ends in one, as `:s` without `c` gives it.
fn hits_in_lines(
    text: &str,
    look: &find::Look,
    replacement: &str,
    global: bool,
    chosen: &Chosen,
    ending: &str,
    vim: bool,
) -> Vec<Hit> {
    let mut hits = Vec::new();
    // Char index of the start of the line being looked at.
    let mut at = 0usize;
    for (idx, line) in text.split_inclusive('\n').enumerate() {
        if chosen.has(idx) {
            // 換行符不進正則，見 [`line_body`]。
            let (body, eol) = line_body(line);
            let picks = picks_in_line(body, look, global, vim);
            let mut chars = find::CharCount::new(body);
            for (&(b0, b1), mut with) in
                picks
                    .iter()
                    .zip(look.expand_each(body, &picks, replacement))
            {
                if eol.is_empty() && b1 == body.len() && with.ends_with('\n') {
                    with.push_str(ending);
                }
                hits.push(Hit {
                    start: at + chars.at(b0),
                    end: at + chars.at(b1),
                    found: body[b0..b1].to_string(),
                    text: with,
                });
            }
        }
        at += line.chars().count();
    }
    hits
}

/// A replacement string with its backslash escapes resolved.
///
/// The escapes are vim's (`:h sub-replace-special`): `\r` breaks the line —
/// 「每個。後面斷行」 is `:%s/。/。\r/g` — `\n` puts a NUL, and `\t` a tab.
/// The regex crate leaves them alone, because to it a replacement is a
/// template of `$1` references, not a pattern. `$1` still means the first
/// capture; `$$` is a literal dollar.
///
/// The line break is `ending`, the file's own, so a CRLF file keeps one kind
/// of line.
fn unescape_replacement(replacement: &str, ending: &str) -> String {
    let mut out = String::with_capacity(replacement.len());
    let mut chars = replacement.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('r') => out.push_str(ending),
            Some('n') => out.push('\0'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            // An unknown escape keeps both characters, so a stray backslash in
            // the text being written survives rather than vanishing.
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// **vim's `~` in a replacement** (`:h s~`): the previous replacement in
/// its place, before anything else is read; `\~` stays for
/// [`vim_replacement`] to make a plain `~`.
fn with_previous_replacement(replacement: &str, previous: &str) -> String {
    let mut out = String::with_capacity(replacement.len());
    let mut chars = replacement.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                out.push(c);
                out.extend(chars.next());
            }
            '~' => out.push_str(previous),
            c => out.push(c),
        }
    }
    out
}

/// **vim's specials in a replacement** (`:h sub-replace-special`) written
/// as the regex crate's template: `&` and `\0` are the whole match, `\1`
/// to `\9` the groups, and `\&` and `\~` the characters themselves. The
/// other escapes are left for [`unescape_replacement`].
fn vim_replacement(replacement: &str) -> String {
    let mut out = String::with_capacity(replacement.len() + 8);
    let mut chars = replacement.chars();
    while let Some(c) = chars.next() {
        match c {
            '&' => out.push_str("${0}"),
            '\\' => match chars.next() {
                Some(d @ '0'..='9') => {
                    out.push_str("${");
                    out.push(d);
                    out.push('}');
                }
                Some(d @ ('&' | '~')) => out.push(d),
                Some(d) => {
                    out.push('\\');
                    out.push(d);
                }
                None => out.push('\\'),
            },
            c => out.push(c),
        }
    }
    out
}

/// **Whether a `:s` pattern matches a line break**: it says `\n`, which is
/// vim's way to match one (`:h /\n`), and the substitution then reads the
/// lines as one text instead of one line at a time.
///
/// Warning: the classes keep the regex crate's meaning, so once a pattern
/// spans lines `\s` and `[^x]` may match a line break too, where vim's do
/// not (`:h /\_s`).
fn breaks_lines(pattern: &str) -> bool {
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        if c == '\\' && chars.next() == Some('n') {
            return true;
        }
    }
    false
}

/// **A pattern [`breaks_lines`] made ready for the whole text**: `^` and `$`
/// at every line's ends and a CRLF break taken whole (`(?mR)`), and each
/// `\n` outside a class written `(?:\r?\n)`, so it matches the break of a
/// CRLF line too.
fn across_lines(pattern: &str) -> String {
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::with_capacity(pattern.len() + 16);
    out.push_str("(?mR)");
    // How deep in `[…]` the scan is; a `]` first in a class is a literal.
    let (mut class, mut opened_at) = (0usize, None);
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '\\' if i + 1 < chars.len() => {
                match (class, chars[i + 1]) {
                    (0, 'n') => out.push_str("(?:\\r?\\n)"),
                    (_, next) => {
                        out.push('\\');
                        out.push(next);
                    }
                }
                i += 2;
                continue;
            }
            '[' => {
                class += 1;
                out.push('[');
                if chars.get(i + 1) == Some(&'^') {
                    out.push('^');
                    i += 1;
                }
                opened_at = Some(out.len());
            }
            ']' if class > 0 && opened_at != Some(out.len()) => {
                class -= 1;
                out.push(']');
            }
            c => out.push(c),
        }
        i += 1;
    }
    out
}

/// **The text a multi-line `:s` searches**, and the way back to the buffer.
///
/// It ends in a line break even when the file does not, because vim's `\n`
/// matches at the end of the last line all the same. **A CRLF break is one
/// unit**: the pattern reads each `\r\n` as `\n`, as vim reads a `dos` file,
/// so no match starts or ends between the two and `[\r\n]` takes the break
/// once; what is copied back keeps each break as it was.
struct Hay<'a> {
    /// The buffer's text, with the break added at the end when it has none.
    text: std::borrow::Cow<'a, str>,
    /// The same with every CRLF break written `\n`: what the pattern reads.
    read: std::borrow::Cow<'a, str>,
    /// Where in `read` each `\n` stands that is `\r\n` in `text`, ascending.
    crlf: Vec<usize>,
    /// Where each line begins in `read`.
    starts: Vec<usize>,
    /// Whether the last break was added.
    added: bool,
}

impl<'a> Hay<'a> {
    fn of(text: &'a str) -> Hay<'a> {
        let added = !text.ends_with('\n');
        let text: std::borrow::Cow<'a, str> = match added {
            true => std::borrow::Cow::Owned(format!("{text}\n")),
            false => std::borrow::Cow::Borrowed(text),
        };
        let (read, crlf) = match text.contains("\r\n") {
            false => (text.clone(), Vec::new()),
            true => {
                let (mut read, mut crlf) = (String::with_capacity(text.len()), Vec::new());
                for line in text.split_inclusive('\n') {
                    match line.strip_suffix("\r\n") {
                        Some(body) => {
                            read.push_str(body);
                            crlf.push(read.len());
                            read.push('\n');
                        }
                        None => read.push_str(line),
                    }
                }
                (std::borrow::Cow::Owned(read), crlf)
            }
        };
        let starts = std::iter::once(0)
            .chain(read.match_indices('\n').map(|(at, _)| at + 1))
            .filter(|&at| at < read.len())
            .collect();
        Hay {
            text,
            read,
            crlf,
            starts,
            added,
        }
    }

    /// The byte of `text` that byte `at` of `read` stands for.
    fn to_text(&self, at: usize) -> usize {
        at + self.crlf.partition_point(|&n| n < at)
    }

    /// The line byte `at` of `read` is on.
    fn line_of(&self, at: usize) -> usize {
        self.starts
            .partition_point(|&start| start <= at)
            .saturating_sub(1)
    }

    /// Where the last line's text ends in `read`, before its break: a match
    /// running past it replaces up to there and the break stays, as vim's
    /// last line keeps its end of line.
    fn body_end(&self) -> usize {
        self.read.len().saturating_sub(1)
    }
}

/// One match a multi-line `:s` replaces.
struct Pick {
    /// Byte offsets into [`Hay::read`], the end held at the last line's
    /// break ([`Hay::body_end`]).
    read: (usize, usize),
    /// Byte offsets into [`Hay::text`].
    bytes: (usize, usize),
    /// Char indices into [`Hay::text`], which are the buffer's.
    chars: (usize, usize),
    /// The lines its start and its end are on.
    lines: (usize, usize),
}

/// A match as [`find::Look::find_from`] answers: where it was tried, and
/// where it starts and ends.
type TriedMatch = (usize, usize, usize);

/// **The matches a multi-line `:s` replaces**, in order, found the way vim
/// finds them: line by line, each chosen line searched again from its own
/// start, so a match that is not taken (on a line outside the range, or a
/// second one without `global`) hides nothing on the next line. A match is
/// tried on the line searched, though `\zs` can start it on a later one,
/// and none starts past the last line's text; with `global` the line goes
/// on after it,
/// and a match that runs into a later line goes on from where it ended, on
/// that line, when the range has it. An empty match where the last one
/// ended is passed over by a character, as vim's are.
fn picks_across_lines(hay: &Hay, look: &find::Look, global: bool, chosen: &Chosen) -> Vec<Pick> {
    let read: &str = &hay.read;
    let (body_end, lines) = (hay.body_end(), hay.starts.len());
    let mut picks = Vec::new();
    // The last search and where it was asked from: a search from anywhere
    // between there and the match it found finds that match again, so a
    // pattern that matches far down is not looked for again from each line.
    let mut found: Option<(usize, Option<TriedMatch>)> = None;
    let mut find = |at: usize| -> Option<TriedMatch> {
        match found {
            Some((from, hit)) if from <= at && hit.is_none_or(|(tried, _, _)| at <= tried) => {}
            _ => found = Some((at, look.find_from(read, at))),
        }
        found.and_then(|(_, hit)| hit)
    };
    let mut chars = find::CharCount::new(&hay.text);
    let (mut line, mut at, mut last_end) = (0usize, 0usize, None);
    'lines: while line < lines {
        if !chosen.has(line) {
            line += 1;
            continue;
        }
        let next = hay.starts.get(line + 1).copied().unwrap_or(read.len());
        at = at.max(hay.starts[line]);
        loop {
            let Some((tried, start, end)) = find(at) else {
                break 'lines;
            };
            if tried >= next {
                break;
            }
            if start == end && last_end == Some(start) {
                match read[start..].chars().next() {
                    Some(c) => at = start + c.len_utf8(),
                    None => break 'lines,
                }
                continue;
            }
            if start > body_end {
                break 'lines;
            }
            let held = end.min(body_end);
            let ends_on = hay.line_of(held);
            let bytes = (hay.to_text(start), hay.to_text(held));
            picks.push(Pick {
                read: (start, held),
                bytes,
                chars: (chars.at(bytes.0), chars.at(bytes.1)),
                lines: (hay.line_of(start), ends_on),
            });
            (at, last_end) = (end, Some(end));
            if end > body_end {
                break 'lines;
            }
            if ends_on > line {
                line = ends_on;
                continue 'lines;
            }
            if !global {
                break;
            }
        }
        line += 1;
    }
    picks
}

/// What a multi-line `:s` makes of the text.
struct Across {
    text: String,
    count: usize,
    /// The line each line of the old text now begins on, for the marks; a
    /// line a match joined to the one above goes with that line.
    rows: Vec<usize>,
    /// The old lines a match joined to the line above: vim deletes them,
    /// and the marks that go with their line with them.
    joined: Vec<usize>,
    /// The line the last replacement ends on.
    last_row: Option<usize>,
    /// The char just past the last replacement that joined a line to the
    /// next, which is where vim's `:s/\n//` leaves the cursor.
    last_join: Option<usize>,
}

/// **`:s` over the whole text**, for a pattern that [`breaks_lines`]: the
/// matches [`picks_across_lines`] takes, the text written out once.
fn replace_across_lines(
    text: &str,
    look: &find::Look,
    replacement: &str,
    global: bool,
    chosen: &Chosen,
) -> Across {
    let hay = Hay::of(text);
    let lines = hay.starts.len();
    let picks = picks_across_lines(&hay, look, global, chosen);
    let spans: Vec<(usize, usize)> = picks.iter().map(|p| p.read).collect();
    let mut out = String::with_capacity(hay.text.len());
    let (mut rows, mut joined) = (Vec::with_capacity(lines), Vec::new());
    let (mut copied, mut delta, mut last_row, mut last_join) = (0usize, 0isize, None, None);
    let row = |line: usize, delta: isize| line.checked_add_signed(delta).unwrap_or(0);
    for (pick, with) in picks
        .iter()
        .zip(look.expand_each(&hay.read, &spans, replacement))
    {
        let ((b0, b1), (la, lb)) = (pick.bytes, pick.lines);
        out.push_str(&hay.text[copied..b0]);
        out.push_str(&with);
        copied = b1;
        let start_row = row(la, delta);
        let end_row = start_row + with.matches('\n').count();
        while rows.len() <= la {
            rows.push(row(rows.len(), delta));
        }
        while rows.len() <= lb {
            joined.push(rows.len());
            rows.push(end_row);
        }
        delta += end_row as isize - start_row as isize - (lb - la) as isize;
        last_row = Some(end_row);
        if lb > la {
            last_join = Some(out.len());
        }
    }
    out.push_str(&hay.text[copied..]);
    while rows.len() < lines {
        rows.push(row(rows.len(), delta));
    }
    // The break added at the end goes again, unless a replacement put one
    // before it: the last line it made is a line of its own, as vim's is.
    if hay.added {
        out.pop();
        if out.ends_with("\r\n") {
            out.push_str("\r\n");
        } else if out.ends_with('\n') {
            out.push('\n');
        }
    }
    let last_join = last_join.map(|at: usize| out[..at.min(out.len())].chars().count());
    Across {
        text: out,
        count: picks.len(),
        rows,
        joined,
        last_row,
        last_join,
    }
}

/// **The matches a multi-line `:s …c` asks about**, with what each would
/// become: the same matches [`replace_across_lines`] replaces, in char
/// indices of the text.
fn hits_across_lines(
    text: &str,
    look: &find::Look,
    replacement: &str,
    global: bool,
    chosen: &Chosen,
) -> Vec<Hit> {
    let hay = Hay::of(text);
    let picks = picks_across_lines(&hay, look, global, chosen);
    let spans: Vec<(usize, usize)> = picks.iter().map(|p| p.read).collect();
    let text_end = text.chars().count();
    picks
        .iter()
        .zip(look.expand_each(&hay.read, &spans, replacement))
        .map(|(pick, mut with)| {
            // The same last line of its own as in `replace_across_lines`.
            if hay.added && pick.chars.1 == text_end && with.ends_with('\n') {
                with.push_str(if with.ends_with("\r\n") { "\r\n" } else { "\n" });
            }
            Hit {
                start: pick.chars.0,
                end: pick.chars.1,
                found: hay.text[pick.bytes.0..pick.bytes.1].to_string(),
                text: with,
            }
        })
        .collect()
}

/// The first occurrence of `pattern` at or after char index `from`, wrapping
/// past the end of the buffer back to its start.
///
/// Line by line, and **sequentially**: a pattern cannot contain a newline (Enter
/// submits the prompt), so a match never straddles a line break, and walking the
/// rope's own line iterator costs one step per line instead of a fresh descent
/// of the tree. Materialising the whole document instead would copy 800 KB
/// for every press of `n`.
///
/// `end_is_last`: **a match at a line's end counts as on its last
/// character** (vim's `searchit`), so from that character `/$` goes on to
/// the next line's end instead of finding the one it stands before.
fn search_forward(
    rope: &Rope,
    look: &find::Look,
    from: usize,
    within: std::ops::Range<usize>,
    end_is_last: bool,
) -> Option<(usize, usize)> {
    // A pane can be handed no lines at all, and「the line the cursor is on」
    // is then not a line of it.
    if within.start >= within.end {
        return None;
    }
    let start_line = rope
        .char_to_line(from.min(rope.len_chars()))
        .clamp(within.start, within.end.saturating_sub(1));
    // From the cursor to the end, then from the top back to the cursor's line,
    // so the wrap covers the part of that line before the cursor too — where
    // 「the end」 and 「the top」 are the ends of `within`, which is the whole
    // buffer unless a table holds the pane (#354).
    scan(rope, look, start_line, within.end, from, end_is_last).or_else(|| {
        scan(
            rope,
            look,
            within.start,
            start_line + 1,
            rope.line_to_char(within.start),
            end_is_last,
        )
    })
}

/// **Which match starts at `at`, and how many there are** within `lines`:
/// `(nth, total)`, `nth` counted from one, and the lines a match is on,
/// ascending, each once — what the scrollbar marks. One pass over the
/// lines, the same per-line spans `/` and `n` walk.
fn count_matches(
    rope: &Rope,
    look: &find::Look,
    within: std::ops::Range<usize>,
    at: usize,
) -> (usize, usize, Vec<u32>) {
    let mut before = 0usize;
    let mut total = 0usize;
    let mut lines = Vec::new();
    if within.start >= within.end {
        return (1, 1, lines);
    }
    let mut start = rope.line_to_char(within.start);
    for (n, slice) in rope
        .lines_at(within.start)
        .take(within.end - within.start)
        .enumerate()
    {
        let owned;
        let text: &str = match slice.as_str() {
            Some(text) => text,
            None => {
                owned = slice.to_string();
                &owned
            }
        };
        let (text, _) = line_body(text);
        let spans = look.spans(text);
        if !spans.is_empty() {
            lines.push((within.start + n) as u32);
        }
        for (a, _) in spans {
            total += 1;
            if start + a < at {
                before += 1;
            }
        }
        start += slice.len_chars();
    }
    ((before + 1).min(total.max(1)), total.max(1), lines)
}

/// The first match at or after `from` within `lines`, searching forward, as a
/// half-open range of char indices.
fn scan(
    rope: &Rope,
    look: &find::Look,
    from_line: usize,
    to_line: usize,
    from: usize,
    end_is_last: bool,
) -> Option<(usize, usize)> {
    let mut at = rope.line_to_char(from_line);
    for slice in rope
        .lines_at(from_line)
        .take(to_line.saturating_sub(from_line))
    {
        let owned;
        let text: &str = match slice.as_str() {
            Some(text) => text,
            None => {
                owned = slice.to_string();
                &owned
            }
        };
        // 換行符不進正則，見 [`line_body`]。
        let (text, _) = line_body(text);
        // **一行問一次，拿回所有命中**。不是 `pattern.find(rest)`——那只問得出正則
        // 那一路；`Look::spans` 把字形折過的式子、模糊、拼音三路合在一起答，於是 `/`
        // 和面板用的是同一套判準而不是兩套。跨度是**這一行裏的字序號**。
        let want = from.saturating_sub(at);
        let end = match end_is_last && want > 0 {
            true => text.chars().count(),
            false => usize::MAX,
        };
        let stands_at = |a: usize| match a == end && a > 0 {
            true => a - 1,
            false => a,
        };
        if let Some(&(a, b)) = look
            .spans(text)
            .iter()
            .find(|&&(a, _)| stands_at(a) >= want)
        {
            return Some((at + a, at + b));
        }
        at += slice.len_chars();
    }
    None
}

/// **一行的字，和它末尾那個換行符** —— 餵給正則的只許是前一半。
///
/// Warning: **整行連換行符交給正則（`split_inclusive('\n')`）會毀檔。**「式子裏不可能
/// 有換行符，所以一處匹配不會跨行」是錯的：`\s`、`\S`、`\W`、`\D` 和每一個取反的
/// 字類都夠得着那個 `\n`。三件事：
///
/// - `:%s/\s+$//g` 把 `alpha  \nbeta  \ngamma\n` 變成 `alphabetagamma`，三行併成
///   一行、末尾那個換行符也没了。**那是最常見的一條清理式子**，没有閘攔它。
/// - `$` 永遠配不中行末（正則的 `$` 是「整段的末尾」，而那一段以 `\n` 收尾），於是
///   `:%s/said$/SAID/g` 報「換了 0 處」，`/said$` 報找不到。
/// - 零寬的匹配落在換行符**後面**：`:%s/$/</g` 把每一個 `<` 寫到了下一行的行首，
///   最後那一個寫在檔尾的換行符之後，於是檔案多出一行、而且不再以換行符收尾。
///
/// 兩段都交出來，是因為呼叫方多半要把那個換行符原樣寫回去（CRLF 也原樣）。
pub(crate) fn line_body(line: &str) -> (&str, &str) {
    let body = match line.strip_suffix('\n') {
        Some(rest) => rest.strip_suffix('\r').unwrap_or(rest),
        None => line,
    };
    (body, &line[body.len()..])
}

/// The last occurrence of `pattern` before char index `from`, wrapping past the
/// start of the buffer back to its end.
///
/// **Backwards, line by line, stopping at the first line that has one** — the
/// mirror of [`search_forward`], and for the same reason. One forward pass
/// over the whole range keeping the best answer so far is correct and costs
/// the whole file on every press: on a 1.8 MB manuscript `n` is 17 µs and
/// that `N` **1.01 ms**, sixty times more for the same distance travelled,
/// and holding `N` down on a ten-megabyte draft stutters (#319).
///
/// Ropey's line iterator walks either way in constant time with respect to the
/// rope's length, so a step up costs a step, and the char offset of each line
/// is carried along rather than asked for.
fn search_backward(
    rope: &Rope,
    look: &find::Look,
    from: usize,
    within: std::ops::Range<usize>,
) -> Option<(usize, usize)> {
    // A pane can be handed no lines at all, and「the line the cursor is on」
    // is then not a line of it.
    if within.start >= within.end {
        return None;
    }
    let start_line = rope
        .char_to_line(from.min(rope.len_chars()))
        .clamp(within.start, within.end.saturating_sub(1));
    // From the cursor up to the top, then from the bottom back down to the
    // cursor's line, so the wrap covers the part of that line after the cursor
    // too — the same two halves [`search_forward`] takes, walked the other way.
    scan_back(rope, look, within.start, start_line + 1, from)
        .or_else(|| scan_back(rope, look, start_line, within.end, usize::MAX))
}

/// The last match starting before `from` within `lines`, searching backward, as
/// a half-open range of char indices.
fn scan_back(
    rope: &Rope,
    look: &find::Look,
    from_line: usize,
    to_line: usize,
    from: usize,
) -> Option<(usize, usize)> {
    let to_line = to_line.min(rope.len_lines());
    // Warning: **An empty document is one empty line, and ropey will not walk back
    // over it**: forwards its iterator yields that line, backwards it yields
    // nothing. `yumete` opens on exactly that document, and `x*` matches in
    // it.
    if rope.len_chars() == 0 {
        return (from_line == 0 && to_line > 0 && from > 0 && !look.spans("").is_empty())
            .then_some((0, 0));
    }
    let mut at = rope.line_to_char(to_line);
    let mut lines = rope.lines_at(to_line);
    for _ in from_line..to_line {
        let slice = lines.prev()?;
        at -= slice.len_chars();
        let owned;
        let text: &str = match slice.as_str() {
            Some(text) => text,
            None => {
                owned = slice.to_string();
                &owned
            }
        };
        // 換行符不進正則，見 [`line_body`]。
        let (text, _) = line_body(text);
        // A line is read forwards whichever way the file is being read: the
        // matches on it have to be found in order to know which is the last.
        // `spans` 本來就是按起點排好的，所以「最後一處」就是倒着數第一個。
        let best = look
            .spans(text)
            .iter()
            .rev()
            .find(|&&(a, _)| at + a < from)
            .map(|&(a, b)| (at + a, at + b));
        if best.is_some() {
            return best;
        }
    }
    None
}

/// The bracket and quote pairs match mode understands, CJK included — a novel's
/// dialogue lives in 「」 and 『』, and its titles in 《》.
const PAIRS: &[(char, char)] = &[
    ('(', ')'),
    ('[', ']'),
    ('{', '}'),
    ('<', '>'),
    ('（', '）'),
    ('［', '］'),
    ('｛', '｝'),
    ('〈', '〉'),
    ('《', '》'),
    ('「', '」'),
    ('『', '』'),
    ('【', '】'),
    ('〔', '〕'),
    ('〖', '〗'),
    ('“', '”'),
    ('‘', '’'),
    ('"', '"'),
    ('\'', '\''),
    ('`', '`'),
    // 真正的全角形式（U+FF02/FF07/FF40）。中文輸入法出的是 “” ‘’，這三個少見，
    // 收進來是為了「不分全半角」這條規矩没有例外。
    ('＂', '＂'),
    ('＇', '＇'),
    ('｀', '｀'),
    ('«', '»'),
    ('｢', '｣'),
    ('〝', '〞'),
    // The vertical presentation forms. yumete draws 「 as ﹁ and keeps 「 in
    // the file, but texts set for vertical printing hold the forms themselves.
    ('︵', '︶'),
    ('﹇', '﹈'),
    ('﹁', '﹂'),
    ('︻', '︼'),
    ('︹', '︺'),
    ('︷', '︸'),
    ('﹃', '﹄'),
    ('︗', '︘'),
    ('︿', '﹀'),
    ('︽', '︾'),
];

/// **一個 ASCII 括號鍵管得到的那一族**。
///
/// `di(`、`di[` 不分全半角，見到成對的括號都做。配對表本身十九對全收；查表要是精確
/// 匹配，按 `(` 只找 ASCII 的 `()`，而中文稿子裏的括號是全角的。
///
/// Warning: **這不只是全半角摺疊，是我們自己定的一張對應表**，連中文括號一起掛上去。`（）` 確實是 `()` 的全角形式，Unicode 明說；可是 `【】`『』
/// `《》` 在 Unicode 裏是獨立的中文標點，不是哪個 ASCII 鍵的全角形式。把它們挂到 ASCII
/// 鍵上是為了順手：寫中文的時候隨手按一個 `[`，拿到的是眼前那一對中文括號。
///
/// Warning: **方引號 `「」`『』掛在 `[` 上，不掛在 `"` 上**。它們長得是括號，不是
/// 引號的樣子，手會去按方括號那個鍵。
///
/// Warning: **兩頭都認**：從 `【` 查也回同一族，所以 `di【` 一樣找得到 `[]`。
///
/// Warning: 想「不管哪一對，刪最裏面那一對」用 `md`，那一支掃整張 `PAIRS`，和這裏無關。
const FAMILIES: &[&[(char, char)]] = &[
    // Each family also takes the vertical forms of its members, and look-alikes
    // (« on `<`, ｢ on `[`, 〝 on `"`) by shape, as 「 is on `[`.
    &[('(', ')'), ('（', '）'), ('︵', '︶')],
    // **單層的歸 `[`，套在裏面那一層的歸 `{`**。『』是套在「」裏面的
    // 第二層，〖〗是【】的白身；兩個都是「裏面那一層」，而 `{` 在 ASCII 裏也正是套在
    // `[` 裏面用的那一對。這樣兩族也不至於一邊七對一邊兩對。
    &[
        ('[', ']'),
        ('［', '］'),
        ('﹇', '﹈'),
        ('「', '」'),
        ('｢', '｣'),
        ('﹁', '﹂'),
        ('【', '】'),
        ('︻', '︼'),
        ('〔', '〕'),
        ('︹', '︺'),
    ],
    &[
        ('{', '}'),
        ('｛', '｝'),
        ('︷', '︸'),
        ('『', '』'),
        ('﹃', '﹄'),
        ('〖', '〗'),
        ('︗', '︘'),
    ],
    &[
        ('<', '>'),
        ('«', '»'),
        ('〈', '〉'),
        ('︿', '﹀'),
        ('《', '》'),
        ('︽', '︾'),
    ],
    &[('"', '"'), ('＂', '＂'), ('“', '”'), ('〝', '〞')],
    &[('\'', '\''), ('＇', '＇'), ('‘', '’')],
    &[('`', '`'), ('｀', '｀')],
];

/// `c` 這個括號所在的那一族，落單的話就它自己那一對。
///
/// **Any other character is a pair of itself** (helix's `get_pair`): `md*` takes off the two asterisks around the caret, `mr$(`
/// turns `$x$` into `(x)`. Two of the same character on a line are read the
/// way quotes are, counted from the start of the line.
pub(crate) fn pair_family(c: char) -> Vec<(char, char)> {
    match FAMILIES
        .iter()
        .find(|family| family.iter().any(|&(open, close)| open == c || close == c))
    {
        Some(family) => family.to_vec(),
        None => vec![pair_of(c).unwrap_or((c, c))],
    }
}

/// **`f)` stops on `）` too**: a mark found by `f`/`t` matches its other widths.
///
/// With the input method in Chinese mode, `)` arrives as `）` and `"` as `“`, so
/// an exact match would leave `dt)` stuck on `call(x, y)`. Brackets and quotes
/// go by [`FAMILIES`], one side at a time (`(` finds `（`, never `）`); a straight
/// `"` has no side, so it and `“`/`”` find each other. The other marks fold their
/// full-width forms (`，` is `,`), and `。` is the IME's `.`.
pub(crate) fn marks_match(target: char, c: char) -> bool {
    if target == c {
        return true;
    }
    let side = |x: char| {
        FAMILIES.iter().enumerate().find_map(|(i, family)| {
            family.iter().find_map(|&(open, close)| match x {
                _ if x == open && x == close => Some((i, None)),
                _ if x == open => Some((i, Some(true))),
                _ if x == close => Some((i, Some(false))),
                _ => None,
            })
        })
    };
    if let (Some((a, sa)), Some((b, sb))) = (side(target), side(c)) {
        return a == b && (sa.is_none() || sb.is_none() || sa == sb);
    }
    let fold = |x: char| match x {
        '。' => '.',
        '\u{FF01}'..='\u{FF5E}' => {
            let ascii = char::from_u32(x as u32 - 0xFEE0).unwrap_or(x);
            if ascii.is_ascii_punctuation() {
                ascii
            } else {
                x
            }
        }
        x => x,
    };
    let (t, c) = (fold(target), fold(c));
    t == c && t.is_ascii_punctuation()
}

/// The pair a delimiter names — either half selects the whole pair, so `mi「`
/// and `mi」` mean the same thing.
/// The pair a character names, for the vim grammar's objects.
pub(crate) fn pair_for(c: char) -> Option<(char, char)> {
    pair_of(c)
}

fn pair_of(c: char) -> Option<(char, char)> {
    PAIRS
        .iter()
        .find(|&&(open, close)| open == c || close == c)
        .copied()
}

/// The closing half of `c`, if `c` opens a pair (and is not its own closer).
fn closing_of(c: char) -> Option<char> {
    PAIRS
        .iter()
        .find(|&&(open, close)| open == c && open != close)
        .map(|&(_, close)| close)
}

/// The opening half of `c`, if `c` closes a pair.
fn opening_of(c: char) -> Option<char> {
    PAIRS
        .iter()
        .find(|&&(open, close)| close == c && open != close)
        .map(|&(open, _)| open)
}

/// **全形 → 半形**，照 Unicode 自己那張表（`` `h ``）。
///
/// `FF01`–`FF5E` 對 `21`–`7E`（`！` 到 `～` 對 `!` 到 `~`），加上全形空格
/// `3000` 對 `20`。這張表是**逐字一對一、兩邊都轉得回來**的，所以一段轉過去再
/// 轉回來和原來一個字不差。
///
/// Warning: **中文標點不在這張表上，一個都不碰。** `「」『』、。` 没有半形形式
///——把「」寫成 `""` 是翻譯不是寬度轉換，而且轉回來的時候不知道該給哪一個。
/// 只轉那張表上的。
fn to_halfwidth(c: char) -> String {
    match c as u32 {
        0xFF01..=0xFF5E => char::from_u32(c as u32 - 0xFF01 + 0x21)
            .map(String::from)
            .unwrap_or_else(|| c.to_string()),
        0x3000 => " ".to_string(),
        _ => c.to_string(),
    }
}

/// **半形 → 全形**，同一張表反着讀（`` `f ``）。
fn to_fullwidth(c: char) -> String {
    match c as u32 {
        0x21..=0x7E => char::from_u32(c as u32 - 0x21 + 0xFF01)
            .map(String::from)
            .unwrap_or_else(|| c.to_string()),
        0x20 => "\u{3000}".to_string(),
        _ => c.to_string(),
    }
}

/// Swap the case of `c`, leaving anything caseless (every 漢字) alone.
fn switch_case(c: char) -> String {
    // **Whole expansions, not their first character** (#325): `ß` turns into
    // `SS` and `ﬁ` into `FI`, and a signature that could only hand back one
    // character threw the rest away without saying anything.
    if c.is_lowercase() {
        c.to_uppercase().collect()
    } else if c.is_uppercase() {
        c.to_lowercase().collect()
    } else {
        c.to_string()
    }
}

/// `空格 a`'s question: the file, and the span from and to, each (line,
/// UTF-16 column).
pub type ActionsQuery = (PathBuf, (usize, usize), (usize, usize));
/// A bibliography as read: when it was read, and its keys with their titles.
type ReadBibliography = (std::time::SystemTime, Vec<(String, String)>);
/// What a file's headings were read from: its time on disk, or the buffer
/// and revision holding it.
type PageStamp = (Option<std::time::SystemTime>, Option<(u64, u64)>);

/// A page's headings, each with its level, as `[[page#` offers them.
type PageHeadings = Vec<(usize, String)>;
/// The whole buffer's count: buffer, revision, count.
type WholeCount = (u64, u64, usize);
/// The selection's: buffer, revision, start, end, count.
type PickedCount = (u64, u64, usize, usize, usize);

/// Whether `c` is a full-width character, so joining lines across it needs no
/// space.
fn is_wide(c: char) -> bool {
    yumete_cjk::char_width(c) == 2
}

/// The matching `close` for the `open` at `from`, counting nesting.
///
/// Warning: **走迭代器，不是逐格 `rope.char(i)`**（量過）。`char(i)` 每一格都從樹根
/// 重新索一遍，而這兩支走的是一整條連續的字符——四十萬字掃到底，
/// `char(i)` 是 **22.8 ms**，`chars_at` 是 **1.3–2.3 ms**（release，同一臺機器，
/// `editor::matching::tests::how_long_does_the_worst_case_take` 重跑得了）。
/// 按鍵那一路（`mm`/`md`/`mr`）上 22 ms 看不出來；`matching_bracket` 是**一幀問
/// 一次**，於是這一條是畫面的事。
fn find_forward(rope: &Rope, from: usize, open: char, close: char) -> Option<usize> {
    let mut depth = 0usize;
    for (at, c) in (from..).zip(rope.chars_at(from.min(rope.len_chars()))) {
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return Some(at);
            }
        }
    }
    None
}

/// The matching `open` for the `close` at `from`, counting nesting.
///
/// 同上一支：往回也走迭代器（`Chars::prev`），不逐格索引。
fn find_backward(rope: &Rope, from: usize, open: char, close: char) -> Option<usize> {
    let mut depth = 0usize;
    let mut at = (from + 1).min(rope.len_chars());
    let mut chars = rope.chars_at(at);
    while let Some(c) = chars.prev() {
        at -= 1;
        if c == close {
            depth += 1;
        } else if c == open {
            depth -= 1;
            if depth == 0 {
                return Some(at);
            }
        }
    }
    None
}

/// 這一行的頭和尾（不含換行），`pos` 落在哪一行就是哪一行。
fn line_bounds(rope: &Rope, pos: usize) -> (usize, usize) {
    let len = rope.len_chars();
    let line = rope.char_to_line(pos.min(len));
    let from = rope.line_to_char(line);
    let mut to = from;
    while to < len && rope.char(to) != '\n' {
        to += 1;
    }
    (from, to)
}

/// **helix's counted quote**: the `n`th `quote` before `pos` and the `n`th
/// after it, across lines (measured against helix 25.07.1: on
/// the `b` of `x "a "b" c" y`, `2mi"` selects `a "b" c`, and `3mi"` nothing).
/// `None` with the caret on a quote mark, which [`quoted`] answers.
fn nth_quotes_out(rope: &Rope, pos: usize, quote: char, n: usize) -> Option<(usize, usize)> {
    let len = rope.len_chars();
    if pos >= len || rope.char(pos) == quote || n == 0 {
        return None;
    }
    let before = (0..pos)
        .rev()
        .filter(|&i| rope.char(i) == quote)
        .nth(n - 1)?;
    let after = (pos + 1..len)
        .filter(|&i| rope.char(i) == quote)
        .nth(n - 1)?;
    Some((before, after))
}

/// **光標那一行上，包着它的那一對引號**——vim 的 `current_quote`，照抄
/// （`textobject.c:1747`）。
///
/// 兩條路，而分岔的判準是「光標是不是正停在一個引號上」：
///
/// * **停在引號上**：從**行首**起一對一對地數，數到包住光標的那一對為止。單看
///   「往回最近的那一個」是不行的——`a "b" "c" d` 裏光標停在 `"b"` 的收引號上，
///   往回最近的就是它自己，於是把它當成開引號、和下一對的開引號配成一對，`di"`
///   刪掉的是兩段之間那個空格。vim 刪的是 `b`。
/// * **不在引號上**：往回找一個引號當開引號（嚴格在光標之前），没有就往前找；
///   收引號是它後面那一個。Warning: **這一支不驗光標是不是真在兩者之間**，vim 也
///   不驗——`a "b" "c" d` 裏光標停在兩段之間的空格上，取到的是 `" "`，於是
///   `da"` 刪掉 `" "` 那三格。看着古怪，而那是它的規矩。
fn quoted(rope: &Rope, pos: usize, quote: char) -> Option<(usize, usize)> {
    let len = rope.len_chars();
    if len == 0 {
        return None;
    }
    let pos = pos.min(len.saturating_sub(1));
    let (from, to) = line_bounds(rope, pos);
    let next = |at: usize| (at..to).find(|&i| rope.char(i) == quote);
    if rope.char(pos) == quote {
        let mut start = from;
        loop {
            let open = next(start)?;
            if open > pos {
                return None;
            }
            let close = next(open + 1)?;
            if open <= pos && pos <= close {
                return Some((open, close));
            }
            start = close + 1;
        }
    }
    let open = (from..pos)
        .rev()
        .find(|&i| rope.char(i) == quote)
        .or_else(|| next(pos))?;
    let close = next(open + 1)?;
    Some((open, close))
}

/// **往前數第 `nth` 個 `open`，連它配對的那個 `close`。**
///
/// vim 的 `current_block` 在「一對都没包着光標」那條路上把 `count` 用在這裏：
/// 每一趟從上一個開括號再往前找一個（`findmatchlimit(FM_FORWARD)` 連叫 count
/// 次）。`a (b (c) d) e` 的行首按 `d2a(` 刪的是 `(c)`，不是外面那一層。
fn nth_ahead(
    rope: &Rope,
    pos: usize,
    open: char,
    close: char,
    nth: usize,
) -> Option<(usize, usize)> {
    let mut at = pos;
    for step in 0..nth.max(1) {
        let from = match step {
            0 => at,
            _ => at + 1,
        };
        at = (from..rope.len_chars()).find(|&i| rope.char(i) == open)?;
    }
    find_forward(rope, at, open, close).map(|end| (at, end))
}

/// **The pair one level out from the one opening at `start`**, the
/// innermost of `kinds` (pairs whose halves differ) that holds it.
///
/// Warning: **Never a sibling.** Asking [`surrounding`] about `start - 1`
/// would answer with the sibling when that character closes one (`[[a][b]]`
/// with the caret on `b`): `2md[` would give `[a[b]]`. Scanning back from the opener, skipping whole pairs on the
/// way, reaches the one that holds it. Several kinds at once so a count can
/// step from `(` out to `（`, as the first step already does.
fn next_pair_out(rope: &Rope, start: usize, kinds: &[(char, char)]) -> Option<(usize, usize)> {
    kinds
        .iter()
        .filter(|&&(open, close)| open != close)
        .filter_map(|&(open, close)| {
            let mut depth = 0usize;
            let mut at = start.min(rope.len_chars());
            let mut back = rope.chars_at(at).reversed();
            let opener = loop {
                let c = back.next()?;
                at -= 1;
                if c == close {
                    depth += 1;
                } else if c == open {
                    match depth {
                        0 => break at,
                        _ => depth -= 1,
                    }
                }
            };
            find_forward(rope, opener, open, close).map(|end| (opener, end))
        })
        .max_by_key(|&(opener, _)| opener)
}

/// The innermost `open`…`close` enclosing `pos`, as (opener index, closer index).
///
/// A pair whose halves are identical (`"`, `'`) cannot be nested, so those are
/// matched by scanning outward for the nearest delimiter on each side.
fn surrounding(rope: &Rope, pos: usize, open: char, close: char) -> Option<(usize, usize)> {
    let len = rope.len_chars();
    let pos = pos.min(len.saturating_sub(1));
    if len == 0 {
        return None;
    }
    if open == close {
        // Warning: **同一個字符的一對不許跨行**（vim 的 `current_quote` 整支都在一個
        // `line` 上跑）。掃整棵繩子的話，`a "one` ⏎ `two" b` 上的 `di"` 把換行一起
        // 吞了，而 vim 一個字都不動——那兩個引號不是一對。
        let (from, to) = line_bounds(rope, pos);
        let start = (from..=pos).rev().find(|&i| rope.char(i) == open)?;
        let end = (pos.max(start) + 1..to).find(|&i| rope.char(i) == close)?;
        return Some((start, end));
    }
    // Sitting on a delimiter counts as being inside its own pair.
    if rope.char(pos) == open {
        return find_forward(rope, pos, open, close).map(|end| (pos, end));
    }
    if rope.char(pos) == close {
        return find_backward(rope, pos, open, close).map(|start| (start, pos));
    }
    let mut depth = 0usize;
    let start = (0..pos).rev().find(|&i| {
        let c = rope.char(i);
        if c == close {
            depth += 1;
            false
        } else if c == open {
            if depth == 0 {
                true
            } else {
                depth -= 1;
                false
            }
        } else {
            false
        }
    })?;
    find_forward(rope, start, open, close).map(|end| (start, end))
}

mod block;
mod checks;
mod commands;
pub mod complete;
pub mod completion;
mod conflicts;
mod copies;
pub use copies::{CopyCase, CopyRule};
mod convert;
mod detail;
mod diff_view;
pub use diff_view::{DiffColumns, DiffHow, DiffInk, DiffKey, DiffRun};
mod docs;
mod edits;
mod fences;
mod files;
pub mod ghost;
pub use ghost::{GhostAsk, GhostKey};
mod folds;
mod prose_tree;
mod tree_select;
mod trim;
pub use files::FileFacts;
mod group_commands;
mod groups;
mod help;
mod insert;
mod menu_values;
pub use docs::{DocKey, DocKeyMenu, DocKeymap};
/// `=`'s question for the server (see `Editor::take_format_query`).
pub type FormatQuery = (PathBuf, (usize, usize), (usize, usize), usize, bool);
pub use groups::DocCommand;
pub(crate) mod find;
mod hint;
mod info;
mod jumps;
mod key_sources;
pub use key_sources::{KeySources, OptionSetting};
mod keymap;
mod keys;
mod labels;
mod links;
mod matching;
mod maths;
mod seek;
pub use maths::MathsInPlace;
mod memo;
mod modes;
mod multi;
mod normal;
pub(crate) use normal::default_key_written;
mod page;
pub use page::{DrawnWindow, Pointed};
pub use render::PathHeading;
mod books;
mod page_preview;
pub use page_preview::{in_the_book, PageStep, PageTarget, PageWindow, PreviewFit, PreviewState};
mod file_ops;
mod pairing;
mod picker_browse;
mod places;
pub mod preview_paging;
pub use pairing::AutoPairs;
pub use wrap::ZEN_MEASURE;
mod prompt;
pub(crate) use prompt::{word_cut, word_step};
mod render;
mod results;
mod ruby;
mod search;
mod sections;
mod session;
mod shell;
mod suggest;
mod surround;
mod symbols;
pub use symbols::SymbolAsk;
mod sidebar;
mod tables;
mod templates;
mod undo;
pub use undo::UndoSteps;
mod refactor;
mod rename;
mod revisions;
mod verbs;
mod versions;
mod vim_view;
mod wiki;
mod windows_keys;
pub use wiki::{WikiLine, WikiPart, WikiView};
mod words;
mod wrap;

#[cfg(test)]
mod tests;
