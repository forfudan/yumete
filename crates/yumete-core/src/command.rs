//! Parsing of Ex-style command-line commands (the `:` commands).
//!
//! For Feature #1 only the commands needed to open a file or start a new buffer
//! are recognised. The parser is intentionally small and data-light so that
//! later features (`:w`, `:q`, `:s///`, …) can extend the [`Command`] enum and
//! the `match` in [`parse`] without disturbing existing call sites.

use std::fmt;

use crate::convert::Side;
use crate::ruby::Dialect;
use crate::say;
use crate::zong::Layout;

/// Which of the three states the input method is in (#290).
///
/// **`Ascii` and `Off` look identical at the keyboard** — the keys type what
/// they say, either way — and they are still two states, because only one of
/// them is yume holding the keyboard. The front end may hold the terminal flag
/// that reports a bare Shift only while yume does; that same flag stops the
/// *system's* input method from composing, so ASCII-because-yume-is-passing-
/// it-through and ASCII-because-yume-is-gone have to be told apart.
///
/// The lone-Shift tap crosses between [`Self::Chinese`] and [`Self::Ascii`];
/// [`Self::Off`] is reached and left by `:yume` — no key
/// of its own, settled (#290). The way out of [`Self::Off`] has
/// to be pressable while a *system* input method holds the keyboard, and the
/// two chords tried (`C-Space`, `Shift+Space`) are both spent there already.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engagement {
    /// 中文: yume has the keyboard and composes with it.
    Chinese,
    /// ABC: yume has the keyboard and passes what the keys say straight
    /// through — a lone Shift tap is a keystroke away from 中文.
    Ascii,
    /// 關: yume has handed the keyboard back. Whatever the system does with a
    /// keystroke — its own input method, most of all — it does again.
    Off,
}

/// 作品百科 (#287) 的每一件事 —— **一件一個命令**。
///
/// Warning: **它們不是 `:wiki` 的參數**：它們是動作不是取值，所以用連字號連成命令名
/// （`wiki-reload`、`wiki-edit`）。參數那個位子留給真正的參數：**詞條名**。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WikiCommand {
    /// `:wiki` — which files were read, how many entries each, what could not
    /// be marked. **The feature's error channel.**
    Report,
    /// `:wiki <詞條名>` — **look an entry up by name**.
    ///
    /// Warning: **The name is an argument, and the settings are their own commands.**
    /// Were `:wiki edit` to mean 「open the file」 and anything else 「reload」,
    /// `:wiki 朱宇浩` would quietly re-read the wiki instead of answering.
    Find(String),
    /// `:wiki-edit` — open this book's `.yumete/wiki.md`, existing or not.
    Edit,
    /// `:wiki-global` — open the global one, what a whole series shares.
    Global,
    /// `:wiki-mark line|color|off` — how a wiki name is marked in the prose.
    /// `None` says which it is now.
    Mark(Option<crate::wiki::Mark>),
    /// `:wiki-reload` — read the wiki and every file it includes again.
    Reload,
}

/// What `:word` was asked about — 分詞邊界, from every side.
///
/// **One subject, one command.** Where a word ends is decided by a dictionary,
/// shown by a colour, tuned by a level, mined out of the book itself, and read
/// back as 口頭禪 — the same question each time, so one command.
// Warning: **Not `Copy` since #452.** The scope a 認詞 reads is [`Where`], which
// carries a `PathBuf` in one of its arms — the same type `:search` uses, and
// sharing it is the point: 「這一篇/這個文件夾/這個倉」 is one idea.
/// `:links` and its family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinksCommand {
    /// `:links [list|graph]` — the panel, in that look (or the one it had).
    Show(Option<crate::links::Look>),
    /// `:links off`.
    Off,
    /// `:links-export` — the whole graph as `.yumete/graph.html`, opened.
    Export,
    /// `:links-reindex` — read the project's links again.
    Reindex,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WordCommand {
    /// `:word` — which dictionary is in force, and how many words this book adds.
    Report,
    /// `:word-mark` bare — how the boundaries are marked, or that they are not.
    MarkReport,
    /// `:word-mark off` — no mark at all.
    Unmark,
    /// `:word-mark color|ink|tint|line` — which way the boundaries are drawn,
    /// which also turns the mark on (Feature #278).
    Mark(yumete_cjk::WordMark),
    /// `:word-list` — the same report, from the list's side.
    List,
    /// `:word-list-reload` — read this book's list and the global one again.
    Reload,
    /// `:word-list-local` — open this book's `.yumete/words.txt`, existing or not.
    Edit,
    /// `:word-list-global` — open the global `segmentation.txt`, existing or not.
    Global,
    /// `:word-discover` and its three wider spellings — **how far to read**
    /// (Feature #239). Mines the words no dictionary has and writes the list
    /// to `.yumete/discovered_words.txt`, overwriting it.
    ///
    /// The same four scopes `:search` has, and for the same reason: 「這一篇/
    /// 這個文件夾/這個倉/打開的那個目錄」 is one idea, and a reader who has
    /// learnt it once should not have to learn it twice.
    Discover(crate::search_panel::Where),
    /// `:word-habit` — the words this manuscript leans on, by surprisal
    /// against a 詞頻表 rather than by count (Feature #242). English writing
    /// calls these *crutch words*; the manual calls them 口頭禪.
    Habit,
    /// `:word-level off|strict|balanced|full` — how readily characters join into
    /// words. `None` says which it is.
    Level(Option<yumete_cjk::WordLevel>),
}

/// A parsed command-line command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// `:cd [<path>|-]` — 換[工作路徑][`crate::editor::Editor::working_dir`]。
    ///
    /// 照 helix 與 vim：不帶參數回家目錄，`-` 回上一個。
    ChangeDir(Option<String>),
    /// `:pwd` — 工作路徑在哪。
    ShowDir,
    /// `:open <path>` (aliases `:o`, `:edit`, `:e`) — open a file into a buffer.
    Open(String),
    /// `:open` with no path — the file picker, which is where a Chinese file
    /// name is typed.
    ///
    /// The command line takes no 中文 anywhere on it, so a path with 漢字 in it
    /// has to be named somewhere that does. The picker is that somewhere, and
    /// the better way to open a file anyway: it completes, it cannot be
    /// mistyped, and it shows what is actually there.
    OpenPicker,
    /// `:new` (alias `:enew`) — create a new, empty scratch buffer.
    NewBuffer,
    /// `:write [path]` (alias `:w`) — save the current buffer, optionally to a
    /// new path (save-as). `None` saves to the buffer's bound file.
    Write(Option<String>),
    /// `:quit` (alias `:q`) or `:quit!` / `:q!` — close **this region**,
    /// and leave the editor when it was the last window (a sidebar does not
    /// count), as helix and vim do (measured). The tabs stay
    /// open: `:bc` closes a file. `force` leaves with unsaved tabs.
    Quit {
        force: bool,
    },
    /// `:quit-window` (vim's `:close`, `:clo`) — close this region, but
    /// never the last window.
    QuitWindow,
    /// `:quit-others` (vim's `:only`, `:on`) — keep this window; the other
    /// windows and the sidebars close.
    QuitOthers,
    /// `:window-width [N|+N|-N]` and `:window-height [N|+N|-N]` (vim's
    /// `:resize`) — this window's width or height in cells, set or changed;
    /// bare, said.
    WindowSize {
        along: crate::window::Split,
        size: Option<crate::window::Size>,
    },
    /// `:window-equal` — every row and column of windows shared equally.
    WindowEqual,
    /// `:window-zoom [on|off]` — this window over the whole text area, the
    /// others not drawn; bare, the other way.
    WindowZoom(Switch),
    /// `:quitall` (alias `:qa`) or `:quitall!` / `:qa!` — leave, however many
    /// files are open.
    QuitAll {
        force: bool,
    },
    /// `:quit-error [status]` (helix's and vim's `:cquit`, `:cq`) — leave as
    /// `:quit-all` does, with exit status `code` (1 when left off). The way
    /// to say 「no」 to the program that opened the editor: git aborts the
    /// commit, a script stops. **It discards unsaved changes**, as vim's
    /// does: saying 「no」 is what it is for, and a buffer git opened is
    /// nearly always changed. `:cq!` is the same command.
    QuitError {
        code: u8,
        force: bool,
    },
    /// `:reload-all` (helix's `:rla`) — `:reload` for every file that is
    /// open. A file with unsaved changes is left as it is and counted, unless
    /// `force`, as `:reload` refuses it.
    ReloadAll {
        force: bool,
    },
    /// `:wq [path]` — save (optionally to a new path), then leave. `:wq!`
    /// (helix's `write-quit!`) writes over a file changed outside and
    /// leaves whatever else is unsaved, as `:q!` does.
    WriteQuit {
        path: Option<String>,
        force: bool,
    },
    /// `:write-quit-all` (aliases `:wqa`, `:xa`) — save every file that
    /// changed, then leave. vim's `:wqa` / `:xa` and helix's
    /// `:write-quit-all`: a file that could not be saved keeps the editor open.
    /// `force` (`:wqa!`) saves the way `:w!` does — over a file changed
    /// outside — and then leaves the way `:qa!` does, whatever is left.
    WriteQuitAll {
        force: bool,
    },
    /// `:exit` (aliases `:x`, `:xit`) — **save only if the file changed**, then
    /// leave. vi's `:x` and helix's `:exit`, with the one thing that tells it
    /// apart from `:wq`. `force` (`:x!`, helix's `exit!`) writes the way
    /// `:wq!` does: over a file changed outside, leaving whatever else is
    /// unsaved.
    Exit {
        path: Option<String>,
        force: bool,
    },
    /// `:write-if-changed` (`:update`, `:up`) — **save only if the file changed**, and stay.
    /// `:write` with the same gate: the timestamp of a file nobody touched is
    /// what `make`, rsync and a sync folder all read as 「this changed」.
    Update,
    /// `:count` (alias `:wc`) — how much has been written.
    Count,
    /// `:count-progress` — 寫作進度: what was written today, and every day before
    /// (Feature #244).
    Progress,
    /// `:count-target <字>` — how many 字 a day; `None` is `:count-target off`.
    Target(Option<usize>),
    /// `:check-config` — both config files, every line with something wrong.
    ///
    /// The checks live in `yumete-config` and the front end is the only half
    /// that can see both crates, so this is a request rather than a job: the
    /// core says it was asked, the front end answers with a page.
    CheckConfig,
    /// `:check-usage` — which of two spellings the manuscript settled on, and
    /// where it slipped (Feature #233).
    CheckUsage,
    /// `:check-names [file|book]` — a name from the wiki or `words.txt`
    /// written another way: one homophone, or 繁简/异体/兼容字 in any number.
    /// `book` reads every file of the project index rather than this one.
    CheckNames {
        book: bool,
    },
    /// `:check-spelling [file|book]` — English words the built-in en_US
    /// dictionary does not know, one row per word; `book` as for
    /// `:check-names`.
    CheckSpelling {
        book: bool,
    },
    /// `:check-typo [file|book]` — a run the word list does not know that
    /// one homophone turns into a common word (#1070); `book` as for
    /// `:check-names`.
    CheckTypo {
        book: bool,
    },
    /// `:diagnostics-all` — everything the language servers have complained about
    /// (#53/#54), as a `path:line:` listing `gf` can walk.
    CheckCode,
    /// `:check-punct` — half-width marks in Chinese text, `...` for ……, and
    /// the 「 nothing closes (Feature #238).
    CheckPunct,
    /// `:check-charset` — the characters no current standard carries, before
    /// the typesetter's font finds out (Feature #240).
    CheckCharset,
    /// `:convert …` — 簡繁, run through opencc (Feature #241).
    Convert(ConvertAsk),
    /// `:<n>` or `:goto <n>` — put the cursor on line `n`.
    GotoLine(usize),
    /// `:s/a/b/ | …`: a substitution, then the command after the `|`, run
    /// as one line (one undo step).
    Then(String, String),
    /// vim's `:$`, `:+3`, `:.-2` — put the cursor on the line the address
    /// names: a line, the cursor's or the last, moved by the offset.
    GotoAddress(LineAddress),
    /// vim's `:3|…` and `:2,5|…`: a bare range before a `|` puts the cursor
    /// on its last line, then the command after the `|` runs; either end
    /// past the last line is an error and nothing more runs. `:2,5` alone
    /// (`then` is `None`) goes to its last line, held within the file.
    /// `first` is the range's other end, when it has two; `typed` is the
    /// whole line, for the keymap that does not read it.
    RangeThen {
        first: Option<LineAddress>,
        line: LineAddress,
        then: Option<String>,
        typed: String,
    },
    /// `:earlier [n|span]` / `:later [n|span]` — helix's: so many undo steps,
    /// or to the change nearest a time span back or ahead.
    Earlier(UndoSpan),
    Later(UndoSpan),
    /// `:reflow [width]` — helix's: each selection refilled to `width`
    /// columns, 80 when it is left off.
    /// mini.splitjoin's `gS`: the brackets round the cursor onto lines, or back.
    SplitJoin,
    Reflow(Option<usize>),
    /// mini.align: the selected lines lined up on a sign, `=` when none is given.
    Align(String),
    /// `:trim`: the trailing blanks taken off every line, now.
    Trim,
    /// `:template [name]`: the template `name` names put in at the caret;
    /// bare, a picker of the templates.
    Template(String),
    /// `:sort` — helix's with several selections: their texts sorted among
    /// themselves, each put back into one of the selections in order. With one
    /// selection, vim's: the lines it covers sorted, or every line of the
    /// buffer when nothing is selected. By code point; `reverse` from `!`
    /// (vim) or `-r` (helix), `insensitive` from `i` (vim) or `-i` (helix).
    /// `rows` is a range written in front (`:%sort`, `:2,3sort`), which
    /// takes the place of the selection.
    Sort {
        how: SortHow,
        rows: Option<Rows>,
    },
    /// `:sort-sections` — sibling sections ordered by their headings, each
    /// with its body and its own sections (Markdown and Typst). `rows` is a
    /// range written in front, as `:sort`'s.
    SortSections {
        order: SectionOrder,
        rows: Option<Rows>,
    },
    /// `:heading-numbering` (`on`) and `:heading-numbering-off`: a Markdown
    /// file's headings numbered by the patterns its front matter or a
    /// comment names, or the numbers taken off.
    HeadingNumbering {
        on: bool,
    },
    /// `:heading-level-up`, `:heading-level-down` and `:heading-level N`: a
    /// Markdown or Typst heading's level changed, its subheadings by the same
    /// amount, or every heading of a selection one level.
    HeadingLevel(LevelChange),
    /// `:[range]normal[!] {keys}` (vim's `:normal`): the keys run as though
    /// typed in Normal mode, once where the cursor is, or from the start of
    /// each line of `rows` (of the selected lines when the line is given
    /// from Visual mode). A command the keys leave unfinished is given up
    /// as `Esc` would give it up. `plain` (`!`) leaves the reader's own key
    /// bindings out, the keymap's own still in force.
    Normal {
        keys: String,
        plain: bool,
        rows: Option<Rows>,
    },
    /// `:vsplit [file]` / `:hsplit [file]`: a new window beside or below the
    /// live one, showing `file` when one is named.
    SplitWindow {
        how: crate::window::Split,
        file: Option<String>,
    },
    /// `:vsplit-new` / `:hsplit-new` — a new window beside or below, on a new
    /// empty buffer (helix's names; vim's `:vnew` / `:hnew` are spellings).
    NewWindow(crate::window::Split),
    /// `:hard-wrap [<columns>]`: the selection or the unit under the cursor
    /// re-filled under the syntax's own rules; `None` asks the setting
    /// (see [`crate::hardwrap`]).
    HardWrap(Option<usize>),
    /// `:recover` — **問要不要用那一份草稿**（Feature #79）。
    ///
    /// Warning: **没有 `:recover!`**（「不問，直接把草稿刪掉」）：刪草稿這件事面板裏
    /// 本來就有一格（`d`）。有它就是在「刪掉草稿之前一定看得見那三個選項」這條規矩上
    /// 開一個後門。
    Recover,
    /// `:history`, `:history-diff`, `:history-changes` — **this file's
    /// earlier versions** in one picker: the states not yet saved, the
    /// version each save kept, the commits that changed the file. The three
    /// commands are three readings of it: the version itself, the version
    /// against the buffer, the version against the one before it. In each
    /// the preview shows what `Enter` opens, `A-p` changes the reading and
    /// `A-r` puts the version back. With a path it is that file's history:
    /// the file is opened, and the list is of it.
    History(crate::versions::HistoryMode, Option<String>),
    /// `:history-label <name>` — name this file's newest version, which
    /// keeps it through every thinning.
    HistoryLabel(String),
    /// `:[range]s/pattern/replacement/[flags]` — substitute text.
    ///
    /// The delimiter is whatever character follows the `s`, so a pattern with
    /// a `/` in it — a date, a path, a URL — is written `:s#a/b#c#`.
    Substitute {
        pattern: String,
        replacement: String,
        /// `g`: every match on a line, not only the first.
        global: bool,
        /// `y`：讀音也算數——`shuzhai` 換得動「書齋」。
        pinyin: bool,
        /// `j`：簡繁異體算同一個字——`书` 換得動「書」。
        glyphs: bool,
        /// `i`: ignore case.
        ignore_case: bool,
        /// `f`: **照字面** — the pattern is the characters typed, not a regex,
        /// and `$` in the replacement is a `$` rather than a capture.
        literal: bool,
        /// `c`: **逐處確認** — stop at each match and ask before writing.
        confirm: bool,
        /// `n`: say how many there are and change nothing, as vi's `n` means.
        count_only: bool,
        /// `t`: yes, this changes how many cells a row has — 表格的欄數也改.
        /// Without it a substitution that would reshape a grid is refused, and
        /// that refusal has to name a way through or it is a wall.
        reshape: bool,
        /// Which lines it touches.
        rows: Rows,
    },
    /// `:write-all` — save every buffer that has changed. `force` (`:wa!`,
    /// helix's `write-all!`) writes over files changed outside, as `:w!` does.
    WriteAll {
        force: bool,
    },
    /// `:undo` (alias `:u`) — undo the last change.
    Undo,
    /// `:redo` (alias `:red`) — redo the last undone change.
    Redo,
    /// `:word …` — everything about **where one word ends and the next
    /// begins**, which is one subject and so one command.
    Word(WordCommand),
    /// 作品百科 (#287) — the report, one entry, or one of the settings.
    Wiki(WikiCommand),
    /// 雙鏈 — the links panel, the graph page, the index.
    Links(LinksCommand),
    /// **`:info`：這份檔案是什麼**。
    ///
    /// 和 [`Command::YumeWhere`] 同一條路：答案是**一頁**，而且有一行只有前端答
    /// 得出來（哪幾個語言服務器在看着它）。
    FileInfo,
    /// `:character-info` (alias `:char`, helix's) — what `空格 n` floats:
    /// the character under the cursor, its code point, name, bytes and, for a
    /// 漢字, its 拆法.
    CharacterInfo,
    /// `:keymap-yumete-flavor [off|basic|full]` — the yumete flavour's level
    /// (three levels, not a switch). Bare, it reports
    /// the level and each item.
    KeymapYumeteFlavor(Option<yumete_cjk::FlavorLevel>),
    /// `:vertical` / `:horizontal` — 把這一頁轉過去（Feature #61）。
    ///
    /// **一件事一種說法**：兩個方向各自一條命令，不是 `:layout` 的兩個參數，也没有
    /// 不帶參數的互換。
    /// The page's direction; `None` turns it round.
    SetLayout(Option<Layout>),
    /// `:vertical-keys [logical|visual]` — 竪排時 `hjkl` 走行文還是走版面。
    /// `None` 是互換。
    SetVerticalKeys(Option<yumete_cjk::VerticalKeys>),
    /// `:yume-annotation [off|next|<mode>]` — the annotation beside the
    /// candidates. `None` asks which mode is in force; the
    /// front end knows the modes' names, so it settles the word.
    YumeAnnotation(Option<String>),
    /// `:scheme <tag>` — switch the input scheme (Feature #86).
    SetScheme(String),
    /// `:view-hanging` — 句讀 in the margin rather than a square each
    /// (Feature #70). The command flips it; `setting` names a state.
    SetHanging(Switch),
    /// `:view-wrap` — whether a paragraph too wide for the terminal
    /// continues on the next screen row (Feature #77). The command flips it.
    SetSoftWrap(Switch),
    /// `:line-numbers [absolute|relative|none]`: how the gutter counts;
    /// bare says which is on.
    LineNumbers(Option<crate::editor::LineNumbers>),
    /// `:which-wrap`——哪些鍵走得出一行的兩頭。`None` ＝ 裸寫，報現狀。
    WhichWrap(Option<String>),
    /// `:view-wrap-width <n>` — write to a measure of `n` columns rather than
    /// to the window; `0` gives the window back (Feature #113). `None` is the
    /// bare command, which reports; `Some(None)` is `0`.
    SetMeasure(Option<Option<usize>>),
    /// `:view-wrap-height <n>` — characters per vertical column. `None`
    /// reports; `Some(None)` is `0`, which follows the window.
    SetZongMeasure(Option<Option<usize>>),
    /// `:version` —— 這一版是哪一版，以及東西都放在哪。
    Version,
    /// `:manual` — hand yumete's manual site to the system's browser.
    Manual,
    /// `:yuhao` — hand the 宇浩 input-method site to the system's browser.
    Yuhao,
    /// `:pipe-before` / `:pipe-after` / `:pipe-to` — the other three of
    /// helix's four (`!`, `A-!`, `A-|`); `:pipe` itself is [`Command::Pipe`].
    PipeInto(String, crate::editor::Put),
    /// `:run-in-terminal`: the command gets the terminal until it ends.
    RunInTerminal(String),
    /// `:git-lazygit`; `force` opens it with changes still unsaved.
    Lazygit {
        force: bool,
    },
    /// `:files-yazi`.
    Yazi,
    /// `:decimo`, `:decimo-replace` and `:decimo-append`: what was written
    /// after the name (an expression and decimo's options for the first,
    /// options alone for the two that evaluate the selection), and where the
    /// value goes: at the cursor, in the selection's place, or after it.
    Decimo {
        args: String,
        put: crate::editor::Put,
    },
    /// `:keep-pipe <command>` — helix's `$` (`shell_keep_pipe`): the
    /// selections the command exits 0 on, given each as its input, are kept.
    KeepPipe(String),
    /// `:view-fold` — vim's `:fold`: the selection's lines made a fold,
    /// closed. In the `view-` family, as the command menu holds no more
    /// families.
    Fold,
    /// `:read <file>` — a file's contents into this buffer, as vim's `:r` and
    /// helix's `:read`; `:read !cmd` the command's output, as vim's. The
    /// lines go below the cursor's line, or below the last line of `after`
    /// when a range stands in front (`:0read` above the first line, `:$read`
    /// after the last).
    Read {
        what: String,
        shell: bool,
        after: Option<Rows>,
    },
    /// vim's `:put [x]`: register `x`, the unnamed one when none is named,
    /// on lines of its own below the cursor's line, or below the last line
    /// of `at` (`:0put` above the first); `above` is `:put!`, above that
    /// line. Whatever the register holds goes in as whole lines.
    Put {
        register: Option<char>,
        above: bool,
        at: Option<Rows>,
    },
    /// vim's `:&` and `:&&`: the last `:s` again, its pattern and
    /// replacement, over `rows` or the selection's lines; `keep_flags` is
    /// `&&`, and `flags` are added. `bare` is `:s` alone, which under vim
    /// is `:&` and under helix opens the search panel.
    SubstituteAgain {
        keep_flags: bool,
        flags: String,
        rows: Option<Rows>,
        bare: bool,
    },
    /// vim's `:delete [x] [count]`: the lines of `rows`, the cursor's when
    /// none is written, into register `x`; with `count`, that many lines
    /// from the range's last.
    Delete {
        register: Option<char>,
        count: Option<usize>,
        rows: Option<Rows>,
    },
    /// `:wheel <n>` — how far one notch of the mouse wheel moves, in whichever
    /// unit the page is set in; `None` only reports (Feature #222).
    SetWheelStep(Option<usize>),
    /// `:table-render off|basic|full` — how much of a table is drawn (#283).
    SetTableLevel(crate::editor::TableLevel),
    /// `:table-render window` — the grid takes the whole window (`空格 t t`).
    ///
    /// **Not a fifth level**, and that is why it is its own command: the level
    /// it was asked for from is untouched, which is what lets `空格 t q` give
    /// the window back without anything being written down.
    TableWindow,
    /// `:table-render` on its own — which of the four it is showing.
    ReportTableLevel,
    /// `:table-rules …` — how the columns are told apart (Feature #157).
    /// `None` only reports.
    SetTableRules(Option<crate::table::Rules>),
    /// `:format`, `:run <名字>` — a command this language declares in the
    /// config, run by the front end.
    Language(String),
    /// `:language [zh|zhs|en]` — the language the **editor** says things in
    /// (#494). `None` only reports. Not to be confused with [`Self::Language`]
    /// above, which runs a *programming* language's formatter.
    SayIn(Option<crate::messages::Language>),
    /// `:markdown …` — write a piece of Markdown at the cursor.
    Markdown(MarkdownBit),
    /// `:view-typewriter` — the cursor's row stays in the middle.
    SetTypewriter(Switch),
    /// `:view-focus` — everything but the 段 being written stands back.
    SetFocus(Switch),
    /// `:view-meter` — 平仄 and 韻腳 in the margin.
    SetMeter(Switch),
    /// `:view-punct` — the mark that is wrong, named on the page beside it.
    SetNote(Switch),
    /// `:view-code` — fenced code in its own grammar's colours (#420).
    SetCode(Switch),
    /// `:view-line-breaks` — a quiet mark after every line that ends in a
    /// line break.
    SetLineBreaks(Switch),
    /// `:view-centre` — a page written to a measure stands in the middle of
    /// its window, margins left and right.
    SetCentre(Switch),
    /// `:view-zen` — the page alone: no status line, tab bar, sidebars or
    /// line numbers, centred at the writing width.
    SetZen(Switch),
    /// `:view-scrollbar` — every text window keeps its rightmost column for
    /// a bar saying where the page is in the file.
    SetScrollbar(Switch),
    /// `:view-heading-path` — each Markdown or Typst window keeps its top
    /// row for the path of the heading the caret is under.
    SetHeadingPath(Switch),
    /// `:view-scrollbar-marks [search|listing|selections|changes|problems]
    /// [on|off]` —
    /// one kind of mark on the scrollbar on or off; bare, which are on.
    SetScrollbarMarks(Option<(String, Switch)>),
    /// `:view-long-line`：一行長過多少列就不上色。`None` ＝裸的，報告現在多少。
    SetLongLine(Option<Option<usize>>),
    /// `:table-numbers` — the row of column numbers above the header.
    SetTableNumbers(Switch),
    /// `:search` — open the search panel (#419).
    ///
    /// Warning: **It takes no pattern, only a place.** What to look for is typed in
    /// the panel's own box, so that `:search 卵` can mean 「the folder called
    /// 卵」 without anybody having to guess. `-cd` is this file's folder,
    /// `-wd` the one yumete was opened in, `-gd` the nearest git project —
    /// that last one being the useful one, since nobody has to count how many
    /// levels up it was.
    OpenSearch(crate::search_panel::Where),
    /// `:replace [folder]` and its `-cd`/`-wd`/`-gd` — the same panel with the
    /// replace row already showing (#419).
    OpenReplace {
        scope: crate::search_panel::Where,
        /// `:replace!` — the panel may change how many cells a row has.
        ///
        /// Without it a replacement that reshapes a grid is refused, the same
        /// way `:s` refuses one without its `t` flag. The bang is what the refusal
        /// names, since an escape like `:%s/…/…/gt` cannot be typed into a
        /// panel.
        reshape: bool,
    },
    /// `:sidebar-explorer [on|off]`, `:sidebar-info`, … — one panel's switch.
    ///
    /// **One command a panel, each a toggle**, not one `:sidebar <panel>`: a
    /// command that takes an argument reports when it is typed bare, so the
    /// sidebar would have no switch of its own. Where a panel lives is yumete's
    /// to decide: the five lists
    /// on the left, the info panel on the right. The five take the keys when
    /// they open; `:sidebar-info` leaves them in the text, as `空格 w i` does.
    Sidebar(crate::sidebar::Panel, Switch),
    /// `:table-header` — whether the grid's first row names the columns or
    /// is a row like any other (Feature #217).
    SetTableHeader(Switch),
    /// `:table-schema` — how this table is read, on the status line; with
    /// `write`, this file's description into the `datapackage.json` beside
    /// the data.
    TableSchema {
        write: bool,
    },
    /// `:table-delimiter tab` — read this file as a grid cut by that
    /// character, and remember the choice for this file; or only the block
    /// under the cursor, in a document. `None` is `:table-delimiter auto`,
    /// which forgets the choice.
    TableDelimiter(Option<char>),
    /// `:table-hide 7` / `:table-show 7` — a column drawn at no width, or
    /// drawn again; remembered for this file, never written beside it.
    HideTableColumn {
        column: usize,
        hide: bool,
    },
    /// `:table-new 3 4` — an empty `|` table of this shape, blank lines around
    /// it, the cursor typing in its first heading (Feature #276). `rows`
    /// counts the heading; the rule row is not a row.
    NewTable {
        rows: usize,
        columns: usize,
    },
    /// `:table-detail` — the panel.
    ShowDetail(Switch),
    /// `:table-sort 1 a 2 d` — put the rows in order by these columns, in this
    /// order. Empty sorts by the column the cursor is in.
    SortTable(Vec<(usize, bool)>),
    /// `:convert-table <格式> [<格式>]` — **把光標這裏的表寫成另一種樣子**
    /// （#227）。
    ///
    /// 一個詞是**目標**，源自己嗅（`|` 表格、製表符、逗號、空格對齊）；兩個詞
    /// 是「從哪種轉成哪種」，最後那個永遠是目標。嗅源這一條照 org-mode 和
    /// markdown-mode——兩家都是看有没有 TAB、有没有逗號，要強制纔多給一個參數。
    ///
    /// Warning: **不是兩條名詞接名詞的命令**（`:table-pipe`、`:table-csv` 那種**一個字
    /// 都没說方向**：`table-csv` 讀起來像「從 CSV 做表」，正好反了）。查過一圈，有反向命令的編輯器本來就少（org、markdown-mode、
    /// vim-table-mode、Obsidian 都只轉得進去），而把兩端都寫出來的那幾個
    /// （Word 的 Convert Text to Table、VS Code 那個擴展的 Convert Markdown
    /// table to CSV）正是因為有反向纔寫的。
    /// `:paste-table <格式>` — **剪貼板裏那張表，轉成這一種再貼**。
    ///
    /// 名字和 [`Command::ConvertTable`] 對稱，參數表也是同一張。查過一圈，貼那
    /// 一族通行的說法就是 `Paste as X`（VS Code 的 `Paste As...`、Google Docs 的
    /// `Paste from Markdown`），而這裏跟 `convert-table` 對齊更要緊。
    PasteTable {
        /// 貼成哪一種。
        to: crate::table::Shape,
        /// 剪貼板裏那張表是哪一種——`None` 是「自己嗅」。
        from: Option<crate::table::Shape>,
    },
    ConvertTable {
        /// 轉成哪一種。
        to: crate::table::Shape,
        /// 從哪一種轉——`None` 是「自己嗅」。
        from: Option<crate::table::Shape>,
    },
    /// `:view-numbers-fill` — whether the line-number band has a ground of its
    /// own.
    SetNumberFill(Switch),
    /// `:view-diff` — whether the cell beside the line numbers shows git's
    /// changes (#55).
    SetDiffGutter(Switch),
    /// `:view-blame` — whether the cursor's line says, after its end, who
    /// last committed it.
    SetBlame(Switch),
    /// `:view-diagnostics off|basic|full` — end-of-line diagnostics. `None`
    /// asks, the way bare `:render` and `:view-hud` report their level.
    SetEolDiagnostics(Option<String>),
    /// `:shot` — a picture of the page, drawn by the editor itself (#189).
    Screenshot {
        shot: Shot,
        force: bool,
    },
    /// `:theme` — which theme, and whether it is dark, light or the
    /// terminal's own answer (Feature #152).
    ///
    /// Both halves are optional and either may be written alone: `:theme`
    /// says where things stand, `:theme dark` keeps the theme and changes the
    /// mood, `:theme moxiang` names the theme and leaves the mood as it is.
    Theme {
        name: Option<String>,
        mood: Option<Mood>,
    },
    /// `:indent 2` — how many squares open a paragraph; `:indent off` is none.
    SetIndent(usize),
    /// `:indent off|basic|full` — whether paragraphs are indented, and whether
    /// the blank line the indent stands in for comes off the page (#283).
    SetIndentLevel(crate::editor::Render),
    /// `:indent` on its own — which of the three levels it is on.
    ReportIndent,
    /// `:ruby-render off|basic|full` — whether a reading is known, and whether
    /// it is drawn beside its base (#283).
    SetRubyLevel(crate::editor::Render),
    /// `:ruby-render` on its own — which of the three levels it is on.
    ReportRubyLevel,
    /// `:indent-hint color` — what, if anything, is drawn in the opening
    /// squares.
    SetIndentHint(Option<crate::zong::IndentHint>),
    /// `:auto-pairs off|minimal|basic|full` — which brackets and quotes close
    /// themselves as they are typed; bare reports.
    SetAutoPairs(Option<crate::editor::AutoPairs>),
    /// `:indent-tab [spaces|tab]` — what Tab types in Insert mode; bare reports.
    SetTabInserts(Option<bool>),
    /// `:indent-width [n]` — how many columns Tab and `>` move; bare reports.
    SetIndentWidth(Option<usize>),
    /// `:view-pages-horizontal 2` — how many pages the horizontal page is cut
    /// into, side by side, the text running on from one to the next.
    SetPagesHorizontal(Option<usize>),
    /// `:view-pages-vertical 2` — how many pages the 縱書 page is cut into,
    /// one above the other (段組). `None` asks.
    SetPagesVertical(Option<usize>),

    /// `:table-find row|column <pattern>` — the two directions a search can run.
    Search {
        pattern: String,
        by: Axis,
    },
    /// `:table-check` — look the whole table over and list what is wrong.
    CheckTable,
    /// `:view-margin never|dense|loose|always` — whether a 縱 (or a row, across)
    /// keeps the lane beside it for readings, hung 句讀, 着重號, 平仄 and ticks.
    /// Bare, it says which is in force. Replaced `:view-dense`; see
    /// [`yumete_cjk::Margin`].
    SetMargin(Option<yumete_cjk::Margin>),
    /// One 句 to a 縱 — a view of the page, not a change to the file.
    SetSentences(Switch),
    /// `:render off|on|full` — how much of the result the page shows
    /// (Features #96 / #104).
    SetRender(crate::editor::Render),
    /// `:render` with no argument — say which level all four dimensions are on.
    ReportRender,
    /// `:view-hud off|basic|full` — how loudly the editor says, beside the caret,
    /// what you have typed (Feature #284).
    SetHud(crate::editor::Hud),
    /// `:view-hud` with no argument — say which of the three it is on.
    ReportHud,
    /// `:preview [on|off]` — hand the file to the real typesetter and
    /// show what it makes (Feature #128): on, the window, or the browser when
    /// a window cannot be drawn; off, whichever is up.
    Preview(Switch),
    /// `:preview-window [on|off]` — the page beside the text, never the
    /// browser.
    PreviewWindow(Switch),
    /// `:preview-browser [on|off]` — the page in the browser.
    PreviewBrowser(Switch),
    /// `:preview-lock [on|off]` — this document's preview locked to it, or
    /// following the focus.
    PreviewLock(Switch),
    /// `:preview-fit width|page` — how big the page window draws the
    /// page; bare, which it is.
    PreviewFit(Option<crate::editor::PreviewFit>),
    /// `:preview-theme [on|off]` — the page in the theme's colours, or
    /// as printed.
    PreviewTheme(Switch),
    /// `:preview-vertical [on|off]` — the Markdown preview set
    /// vertically while the text window is.
    PreviewVertical(Switch),
    /// `:redraw` — clear the terminal and draw everything on it again: every
    /// window, and every preview's picture at its window's present size.
    Redraw,
    /// `:w!` — write over a file that changed on disk since it was read.
    WriteForce(Option<String>),
    /// `:reload` / `:reload!` — read the file again. The `!` throws away
    /// unsaved changes; without it a dirty buffer is refused (Feature #214).
    Reload {
        force: bool,
    },
    /// `:encoding [name]` — the encoding the file is saved in (helix's
    /// command, vim's `:set fenc`). `None` asks.
    Encoding(Option<String>),
    /// `:reload-auto` — re-read a **clean** buffer by itself when the file
    /// changes on disk (Feature #214).
    ReloadAuto(Switch),
    /// **把配置檔重讀一遍，推進來** —— 改完 `config.toml` 不必重啓。
    ReloadConfig,
    /// `:config-open` and `:config-open-workspace`: open the global
    /// `config.toml`, or this project's `.yumete/config.toml` (helix's two
    /// commands).
    ConfigOpen {
        workspace: bool,
    },
    /// `:readonly` — lock this buffer against editing, or unlock it
    /// (Feature #213).
    SetReadonly(Switch),
    /// `:yume-builtin` — use the 碼表 in the binary, whatever is installed.
    BuiltinScheme,
    /// `:yume-table <path>` — type with a code table of your own.
    UserTable(String),
    /// `:yume` on its own — say what the input method is doing.
    YumeStatus,
    /// `:yume-where` — the six places 碼表 and 字料 are looked for, and what
    /// each of them holds. Opens as a buffer; see `yumete_tui::where_report`.
    YumeWhere,
    /// `:yume-words` — the page of what yumete learned (用户詞庫, 調頻, 固頂),
    /// with the Yume app's beside it, read only. The page is the front end's.
    YumeWords,
    /// `:yume-commit delayed|unique|fluency` — 上屏方式: when a finished code
    /// goes to the page. `None` asks which one is in force (Feature #209).
    YumeCommit(Option<String>),
    /// `:yume-charset all|common|tonggui|harmonic` — 字集過濾. `None` asks.
    YumeCharset(Option<String>),
    /// `:yume-charset-sort original|common|tonggui|harmonic` — 字集排序.
    YumeCharsetSort(Option<String>),
    /// `:yume-single-char both|primary|strict` — 單字派, the copy for the
    /// 上屏方式 in force. `None` steps to the next, as Yume's ⌃⇧D does.
    YumeSingleChar(Option<String>),
    /// `:yume-lanes tonggui|tongfan|tai|common|harmonic|guji|gang|default` —
    /// 整句字集軌: one lane first (added when it is not one yet), or Yume's
    /// order. `None` asks.
    YumeLanes(Option<String>),
    /// `:yume-panel box|bottom|inline` — 候選擺在哪：光標邊上那個框、窗口最下
    /// 面那一行，還是光標的下一行。`None` asks which one is in force.
    ///
    /// Independent of [`Command::YumeCommit`]: **when** a word lands on the
    /// page and **where** you read the candidate are two questions, and the
    /// nine combinations are all sensible (Feature #211).
    YumePanel(Option<String>),
    /// `:yume-inline-preedit off|composition|preview` — 正在打的那一段寫在候選
    /// 欄的頭上，還是寫進正文；寫進正文的時候寫編碼還是寫首選。`None` 是問現在
    /// 是哪一檔。
    ///
    /// **和 [`Command::YumePanel`] 各管各的**：版面和正文裏的首選是兩件事。焊在一個
    /// `bare` 裏的話，「有面板 ＋ 正文裏站着首選」這個組合按不出來。
    YumeInlinePreedit(Option<String>),
    /// `:theme-fill` — whether a 品色 run also gets a ground.
    ///
    /// Off: the backtick and the `>` are drawn already, so the run's extent is
    /// on the page and a ground behind it says it a second time.
    ThemeFill(Switch),
    /// **`:rulers 80 100 120`：這一趟在那幾欄上鋪一道底紋**（#424），蓋過
    /// `[editor] rulers`。
    ///
    /// 空的 `Vec` ＝ `off`，一道都不鋪。不帶參數的 `:rulers` 送的是 `[80, 100]`。
    Rulers(Vec<usize>),
    /// **`:info <名>`：即時顯示哪一種信息**（#426）。
    ///
    /// `None` ＝ 光打了 `:info`，回到按稿子算（散文百科、代碼診斷、表格數據）。
    Info(Option<crate::sidebar::Info>),
    /// `:yume-menu-size 1-9` — how many candidates a page of the panel holds.
    /// `None` asks how many it holds now.
    ///
    /// 宇浩's own front ends ship **6**, and a reader who knows where 「第七個
    /// 候選」 is on one of them should find it in the same place here.
    YumeMenuSize(Option<usize>),
    /// `:yume-autocompletion` — 輸入預測: whether a code that is not
    /// finished is answered with the candidates that would finish it.
    YumeAutocompletion(Switch),
    /// `:yume` — yume takes the keyboard, or hands it back (#290). Which of
    /// the two is the front end's to say: only it knows whether yume holds
    /// the keys now, so the core asks it to turn round (`lang:toggle`, the
    /// request `Space z z` sends).
    ///
    /// **Two of the three [`Engagement`] states are yume holding the
    /// keyboard** and one is not, and the difference is not cosmetic: the
    /// terminal flag that makes a bare Shift visible is the same flag that
    /// stops the *system's* input method from composing, so it can be held
    /// exactly while yume has the keys.
    Yume(Switch),
    /// `:yume-installed` — the 碼表 the *system* has, which is `builtin`'s
    /// other half: one binary, two tables, and a way back from either.
    InstalledScheme,
    /// `:run-shell-in-buffer <cmd>` (`:sh`) — run it and bring the output back into a buffer, or
    /// `:!<cmd>` — step out of the way and let it use the terminal
    /// (Feature #129).
    Shell {
        line: String,
        interactive: bool,
    },
    /// `:pipe <cmd>` (or `!`) — send the selection to a command and put what
    /// it says back in its place.
    Pipe(String),
    /// `:clipboard-yank` / `:clipboard-paste` — the system clipboard, which
    /// Helix spells the same way (Feature #109).
    Clipboard {
        yank: bool,
    },
    /// `:syntax [markdown|typst]` — which markup this file is in
    /// (Feature #106). No argument says what it was guessed to be.
    SetSyntax(Option<String>),
    /// vim's `:set` words, as far as a modeline goes: `ft`, `ts`, `sw`, `et`,
    /// `tw` — given to `:settings` (`:set`) or `:settings-buffer` (`:setlocal`).
    VimSet(String),
    /// `:keymap [helix|vim]` — lay a shipped keymap under the reader's own
    /// aliases; bare reports which (#428).
    SetKeymap(Option<yumete_cjk::KeyPreset>),
    /// `:keymap-actions` — every name a key may be bound to, in a listing
    /// (#429).
    ListActions,
    /// `:write-as <path>` (and `:write-as!`) — write this buffer to another file
    /// **and go on editing that one**. `:w <path>` is the other half: a copy,
    /// leaving the buffer where it is.
    SaveAs {
        path: String,
        force: bool,
    },
    /// `:file-rename <path>` (helix's `:mv`) — **rename this buffer's file on
    /// disk and go on editing it** under the new name. A relative name is
    /// read from the file's own folder; a folder that is not there is made;
    /// an existing file is replaced only with `!`.
    FileRename {
        path: String,
        force: bool,
    },
    /// `:file-trash [path]` — **move a file or folder to the system's
    /// trash**, this buffer's file when no path is given. Never a permanent
    /// delete: where there is no trash it refuses. A file open with unsaved
    /// changes is refused; one open with none is closed.
    FileTrash(Option<String>),
    /// `:file-new <path>` — **make an empty file**, or a folder when the
    /// path ends in `/`, with the folders above it; an existing path is
    /// refused.
    FileNew(String),
    /// `:buffer-next` / `:buffer-previous` (aliases `:bn` / `:bp`) — show
    /// another of the open buffers.
    NextBuffer,
    PreviousBuffer,
    /// `:buffer-close` (alias `:bd`), `:bd!` — close the active buffer.
    CloseBuffer {
        force: bool,
    },
    /// `:buffer-close-others` (helix's `:bco`) — close every buffer but this
    /// one. A buffer with unsaved changes stays unless `force`.
    CloseOtherBuffers {
        force: bool,
    },
    /// `:buffer-close-all` (helix's `:bca`) — close every buffer, this one
    /// too. A buffer with unsaved changes stays unless `force`.
    CloseAllBuffers {
        force: bool,
    },
    /// `:write-buffer-close [path]` (helix's `:wbc`) — write this buffer, then
    /// close it when the write went through. `force` writes the way `:w!` does.
    WriteBufferClose {
        path: Option<String>,
        force: bool,
    },
    /// `:buffers` (alias `:ls`) — name every open buffer.
    ListBuffers,
    /// `:help [節]` — the keys and the commands, in a buffer.
    Help(Option<String>),
    /// `:settings` —— 整頁那一扇設置面板。
    ///
    /// > 這樣的話用戶（特別是寫小説的），不需要面對 toml 和一堆 key 發呆不知道
    /// > 他們都是幹啥的。
    ///
    /// **A setting's name opens the panel on it**: `:settings
    /// editor.scrolloff`, completed from the panel's own list. Groups are
    /// still walked, not typed: a command remembers its own name, not eight
    /// group names.
    Settings(Option<String>),
    /// **`:genda` and its family** — the typing trainer's page; each member
    /// is one thing the page does ([`crate::genda::Ask`]).
    Genda(crate::genda::Ask),
    /// `:tutor` — a lesson, written into a file of the reader's own.
    Tutor,
    /// **`:resume` — take up this directory's last session.**
    ///
    /// The same thing `--resume` does at startup, from inside and without
    /// restarting — for when yumete has to be quit and updated in the middle
    /// of work. It **adds** — nothing open is
    /// closed, so nothing can be lost by pressing it.
    Resume,
    /// `:recent-files` — the files opened under this project, newest first.
    RecentFiles,
    /// `:recent-files-global` — the same list, every project at once.
    RecentFilesGlobal,
    /// `:recent-projects` — the directories a session was ever kept for.
    RecentProjects,
    /// `:git-changed [commit]` — the files git reports and the unsaved
    /// buffers (`空格 g`); with a commit, every file changed since it.
    ChangedFiles(Option<String>),
    /// `:sidebar-outline-level [n]` — the outline down to level `n`; `0`
    /// closes it, and bare reports.
    Outline(Option<usize>),
    /// `:table-jump 木` — go to the row this table names by that character.
    GotoRow(String),
    /// `:check-merge` — the merge conflicts in this file, as a results buffer
    /// (Feature #249).
    Conflicts,
    /// `:diff [path]` — this draft beside the file on disk, or beside another
    /// file, in two columns (#518); bare, in an open view, closes it.
    Diff(Option<String>),
    /// `:git-diff [提交]` — the same, beside what git has.
    /// `None` is `HEAD`.
    GitDiff(Option<String>),
    /// `:diff-report [path]` — what changed, by 詞, against the file on disk
    /// or against another draft, as a listing (Feature #235).
    DiffReport(Option<String>),
    /// `:git-diff-report [提交]` — the same listing, against what git has.
    GitDiffReport(Option<String>),
    /// `:diff-mark` — this file is the one to compare with.
    DiffMark,
    /// `:diff-marked` — the marked file beside this one.
    DiffMarked,
    /// `:diff-get` — the other column's version of this change (vim's `do`).
    DiffGet,
    /// `:diff-put` — this column's version of this change, into the other
    /// (vim's `dp`).
    DiffPut,
    /// `:diff-fold [on|off]` — the long unchanged runs of a side-by-side view
    /// folded to one row each.
    DiffFold(Switch),
    /// `:diff-swap` — the old text into the other column.
    DiffSwap,
    /// `:diff-align` — pin the caret's line beside a line of the other
    /// column; `off` (true) clears every point.
    DiffAlign(bool),
    /// `:git-show [commit]` — the committed draft, read-only, in the other
    /// work area (#518).
    GitShow(Option<String>),
    /// `:lsp-rename <新名>` — the thing under the caret, renamed by the
    /// language server wherever it is used (#54).
    LspRename(String),
    /// `:lsp-restart`, `:lsp-stop` and `:lsp-info` (helix's first two
    /// names): what the front end, which runs the servers, is asked to do.
    Lsp(crate::editor::LspControl),
    /// `:log-open` (helix's name) — yumete's own log, read-only, at its
    /// newest entry.
    LogOpen,
    /// `:clipboard` — the 選擇器 over everything that could be pasted, which
    /// `空格 "` also opens.
    PasteMenu,
    /// `:export html|typst|epub|docx [path]`, and `:export!` over a file that is
    /// already there — write the manuscript out for a typesetter.
    Export {
        format: String,
        /// What follows the format, as typed: the export's words and the
        /// path, read by [`crate::export::Settings::read_line`].
        words: String,
        force: bool,
    },
    /// `:export-as-preview [html|pdf] [path]`, and `!` over a file that is
    /// already there — the file the way its preview draws it.
    ExportAsPreview {
        /// The format and the path, as typed, read by
        /// [`crate::as_preview::read_line`].
        words: String,
        force: bool,
    },
    /// `:ruby-auto` — write the readings in by word; `rare` keeps only the
    /// words holding a character outside 通用規範漢字表 (Feature #234).
    AutoRuby {
        rare: bool,
    },
    /// `:ruby` — open Ruby mode on the group or selection at the cursor
    /// (Feature #65).
    Ruby,
    /// `:ruby-html` / `:ruby-typst` — one spelling of a reading, added to or
    /// taken from the set being laid out.
    ///
    /// **An override, not a level.** The three level words say how much of the
    /// reading dimension is drawn; this says *which spelling*, and naming one
    /// is asking to see it. Not a bare `:ruby on` / `:ruby off` (#283): that
    /// two-state vocabulary is what the entry exists to replace.
    RenderRuby {
        dialect: Dialect,
        on: Switch,
    },
    /// `:format-ruby-<dialect>` — rewrite every reading in the buffer into one
    /// dialect, whatever it was written in.
    FormatRuby(Dialect),
}

/// How far `:earlier` and `:later` go: helix's `UndoKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UndoSpan {
    Steps(usize),
    Time(std::time::Duration),
}

impl UndoSpan {
    /// helix's reading of the argument: nothing is one step, a number is that
    /// many, and anything else is a span in systemd's units — `5m`, `1h 30m`,
    /// `2 days` — each unit at most once.
    pub fn parse(text: Option<&str>) -> Option<UndoSpan> {
        let text = text.map(str::trim).unwrap_or_default();
        if text.is_empty() {
            return Some(UndoSpan::Steps(1));
        }
        if let Ok(n) = text.parse() {
            return Some(UndoSpan::Steps(n));
        }
        const UNITS: &[(&[&str], u64)] = &[
            (&["seconds", "second", "sec", "s"], 1),
            (&["minutes", "minute", "min", "m"], 60),
            (&["hours", "hour", "hr", "h"], 3600),
            (&["days", "day", "d"], 86400),
        ];
        let mut seen = [false; 4];
        let mut seconds = 0u64;
        let mut rest = text;
        while !rest.is_empty() {
            let digits = rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len());
            let n: u64 = rest[..digits].parse().ok()?;
            rest = rest[digits..].trim_start();
            let letters = rest
                .find(|c: char| !c.is_ascii_lowercase())
                .unwrap_or(rest.len());
            let unit = &rest[..letters];
            rest = rest[letters..].trim_start();
            let at = UNITS.iter().position(|(forms, _)| forms.contains(&unit))?;
            if std::mem::replace(&mut seen[at], true) {
                return None;
            }
            seconds = seconds.checked_add(n.checked_mul(UNITS[at].1)?)?;
        }
        Some(UndoSpan::Time(std::time::Duration::from_secs(seconds)))
    }
}

/// What `:sort-sections` orders by (`-k`, `--key`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SectionSort {
    /// Toned pinyin, syllable by syllable.
    #[default]
    Pinyin,
    /// Code point.
    Unicode,
    /// The first number in the title, `12` or 第十二章.
    Number,
}

/// What `:heading-level-up`, `:heading-level-down` and `:heading-level N`
/// do to a heading's level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelChange {
    /// One level bigger: one `#` or `=` fewer.
    Up,
    /// One level smaller: one `#` or `=` more.
    Down,
    /// This level, 1 to 6.
    To(usize),
}

/// How `:sort-sections` orders: `-k`/`--key`, `-l`/`--levels`,
/// `-r`/`--reverse` and `--under`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SectionOrder {
    pub key: SectionSort,
    /// The levels whose sections are reordered, both ends included; every
    /// level when `None`.
    pub levels: Option<(usize, usize)>,
    pub reverse: bool,
    /// Only the sections under the one the cursor is in.
    pub under: bool,
}

/// How `:sort` orders the lines: vim's `!` `i` `n` `u`, helix's `-r` `-i`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SortHow {
    /// Last first (`!`, `-r`).
    pub reverse: bool,
    /// Case folded (`i`, `-i`).
    pub insensitive: bool,
    /// By the first decimal number in each line, a `-` before it taken in;
    /// lines with none come first, in their order (vim's `n`).
    pub numeric: bool,
    /// Only the first of a run of equal lines kept (vim's `u`): equal as
    /// text, case folded with `i`, whatever `n` read in them.
    pub unique: bool,
}

/// An error produced while parsing a command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandError {
    /// The command line was empty (nothing after the `:`).
    Empty,
    /// The command word was not recognised.
    Unknown(String),
    /// The command requires an argument that was not supplied.
    MissingArgument(&'static str),
    /// The command's argument is not one of the words its parameter lists;
    /// the refusal names them, read off the table (`takes`).
    InvalidArgument {
        command: &'static str,
        value: String,
    },
    /// The command's argument is not what it takes, and the refusal says
    /// what that is: a range, or a sentence, where no word list says it.
    Wants {
        command: &'static str,
        value: String,
        wants: Wants,
    },
    /// A subcommand written with a space where this tree uses a hyphen.
    ///
    /// Warning: Only where obeying the typo would be **destructive**. `:write` takes
    /// a path, so `:write all` is a perfectly legal request to copy the
    /// manuscript into a file called `all` — silently, in the working
    /// directory, while the writer believes every buffer has been saved.
    MeansTheHyphenatedOne { command: &'static str, word: String },
    /// All digits, but too many of them to be a line number.
    ///
    /// `:42` is a line, so `:9999999999999999999999` is a writer overshooting
    /// — not a command, which is what Helix 25.07.1 calls it (measured: `no such
    /// command: '18446744073709551616'`). The refusal is the same refusal, with
    /// a true reason.
    LineTooBig(String),
    /// A range a command follows that begins with a count back, `-N`
    /// (`:-3,2d`), which a range does not read: `3-6` is the third line to
    /// the sixth.
    MinusInRange(String),
    /// Something followed a word that takes nothing.
    ///
    /// Not the same complaint as [`CommandError::InvalidArgument`], which says
    /// 「不認得」 — a file name after `:shot screen` is a perfectly good file
    /// name, and telling the writer it is not recognised sends them looking
    /// for the typo in it.
    TakesNoArgument {
        command: &'static str,
        value: String,
    },
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CommandError::Empty => write!(f, "{}", crate::say!("cmd.no-command-typed")),
            CommandError::Unknown(word) => match moved_to(word) {
                Some(now) => write!(f, "{}", crate::say!("cmd.no-such-command-but", word, now)),
                None => write!(f, "{}", crate::say!("cmd.no-such-command", word)),
            },
            CommandError::LineTooBig(digits) => {
                write!(f, "{}", crate::say!("cmd.line-number-too-big", digits))
            }
            CommandError::MinusInRange(line) => {
                write!(f, "{}", crate::say!("cmd.range-takes-no-minus", line))
            }
            CommandError::MissingArgument(what) => match wanted_after(what) {
                Some(takes) => write!(f, "{}", crate::say!("cmd.wants-after-it", what, takes)),
                None => write!(f, "{}", crate::say!("cmd.needs-an-argument", what)),
            },
            CommandError::InvalidArgument { command, value } => {
                write!(f, "{}", refusal(command, value, None))
            }
            CommandError::Wants {
                command,
                value,
                wants,
            } => write!(f, "{}", refusal(command, value, Some(*wants))),
            CommandError::MeansTheHyphenatedOne { command, word } => {
                write!(
                    f,
                    "{}",
                    crate::say!("cmd.means-the-hyphenated-one", command, word)
                )
            }
            CommandError::TakesNoArgument { command, value } => {
                write!(
                    f,
                    "{}",
                    crate::say!("cmd.takes-nothing-after-it", command, value)
                )
            }
        }
    }
}

impl std::error::Error for CommandError {}

/// **What a command takes, where no word list says it**: a range, or a
/// sentence of its own.
///
/// A refusal that names only the value sends the reader to the manual for
/// the one thing the editor already knows, so every refusal names what is
/// taken instead: `:indent-width 40` is answered with the range, `:sort -x`
/// with its two flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wants {
    /// The words parameter `n` of the command lists.
    WordsOf(usize),
    /// A whole number from the first to the second, both included.
    Range(usize, usize),
    /// A whole number, this one or more.
    AtLeast(usize),
    /// What the message of this tag says.
    Said(&'static str),
}

/// The refusal of `value` by `command`, naming what it takes.
fn refusal(command: &str, value: &str, wants: Option<Wants>) -> String {
    match takes(command, wants) {
        Some(takes) => say!(
            "cmd.takes-instead",
            command,
            value,
            elsewhere(command, value, takes)
        ),
        None => say!("cmd.not-one-of-its-values", command, value),
    }
}

/// **What `command` takes**, in the reader's language: the words its
/// parameter lists, or what the refusal brings — after the words of a
/// `WordsOr` in the first slot, which are taken as well (`:indent full`
/// beside `:indent 4`). `None` when nothing is known to say.
///
/// Read off the table rather than written at each refusal, so the refusal
/// and the `:` menu cannot list different words.
fn takes(command: &str, wants: Option<Wants>) -> Option<String> {
    let entry = COMMANDS.iter().find(|e| e.name == command);
    let params = entry.map_or(&[][..], |e| e.params);
    let listed = |param: &Param| param.words().filter(|w| !w.is_empty()).map(one_of);
    let thing = match wants {
        None => return params.iter().find_map(listed),
        Some(Wants::WordsOf(n)) => return params.get(n).and_then(listed),
        Some(Wants::Range(lo, hi)) => say!("cmd.takes.range", lo, hi),
        Some(Wants::AtLeast(0)) => say!("cmd.takes.whole-number"),
        Some(Wants::AtLeast(lo)) => say!("cmd.takes.at-least", lo),
        Some(Wants::Said(tag)) => crate::messages::say(tag, &[]),
    };
    Some(match params.first() {
        Some(first @ Param::WordsOr { .. }) => match listed(first) {
            Some(words) => say!("cmd.takes.or", words, thing),
            None => thing,
        },
        _ => thing,
    })
}

/// **A word of helix's taken for one of a command's own**, kept off its
/// list so the menu and the refusal name yumete's words only:
/// `:view-diagnostics` reads helix's five `end-of-line-diagnostics` levels
/// as the config does ([`crate::problem::level_from_word`]).
fn word_from_helix(command: &str, word: &str) -> Option<&'static str> {
    match command {
        "view-diagnostics" => crate::problem::level_from_word(word).map(crate::problem::level_word),
        _ => None,
    }
}

/// A word list as a sentence says it: the one word, or 「one of」 them.
fn one_of(words: &[Word]) -> String {
    match words {
        [only] => only.name.to_string(),
        _ => say!(
            "cmd.takes.one-of",
            words
                .iter()
                .map(|w| w.name)
                .collect::<Vec<_>>()
                .join(&say!("cmd.takes.separator"))
        ),
    }
}

/// `takes`, with the command that does take `value` when it is another's:
/// a PDF is the preview's export, not the manuscript's.
fn elsewhere(command: &str, value: &str, takes: String) -> String {
    match (command, value.to_ascii_lowercase().as_str()) {
        ("export", "pdf") => say!("cmd.takes.pdf-is-the-preview", takes),
        _ => takes,
    }
}

/// **What is missing after `command`**, for 「`:pipe` wants a command after
/// it」: the last parameter that is a path or free text — what a command that
/// also takes words cannot do without (`:table-find` needs its text, not its
/// axis) — else its first word list. `None` for a command not in the table
/// that has nothing to say.
fn wanted_after(command: &str) -> Option<String> {
    let Some(entry) = COMMANDS.iter().find(|e| e.name == command) else {
        return match command {
            "!" => Some(placeholder("cmd.arg.command")),
            "substitute" => Some(say!("cmd.takes.substitute")),
            _ => None,
        };
    };
    let free = entry
        .params
        .iter()
        .rev()
        .find(|p| matches!(p, Param::Path | Param::Free(_)));
    match free {
        Some(Param::Path) => Some(placeholder("cmd.arg.path")),
        Some(Param::Free(tag)) => Some(placeholder(tag)),
        _ => {
            let param = entry
                .params
                .iter()
                .find(|p| p.words().is_some_and(|w| !w.is_empty()))?;
            let words = one_of(param.words()?);
            Some(match param {
                Param::WordsOr { or, .. } => say!("cmd.takes.or", words, placeholder(or)),
                _ => words,
            })
        }
    }
}

/// **A parameter's placeholder in the reader's language** — `<line number>`,
/// `<行号>`, `<行號>`. The table holds the tag of a `cmd.arg.*` message, never
/// the words, and everything that shows a placeholder asks here: the `:`
/// menu, `:help commands`, the refusals and the generated command tables. A
/// literal in the table would be one language shown to every reader.
pub fn placeholder(tag: &str) -> String {
    crate::messages::say(tag, &[])
}

/// Parse a single command line, with or without a leading `:`.
///
/// # Examples
///
/// ```
/// use yumete_core::command::{parse, Command};
/// assert_eq!(parse(":open notes.md"), Ok(Command::Open("notes.md".into())));
/// // …and with nothing to open, the picker, where 中文 can be typed.
/// assert_eq!(parse(":open"), Ok(Command::OpenPicker));
/// assert_eq!(parse("e 日記.txt"), Ok(Command::Open("日記.txt".into())));
/// assert_eq!(parse(":new"), Ok(Command::NewBuffer));
/// ```
pub fn parse(input: &str) -> Result<Command, CommandError> {
    let trimmed = input.trim().trim_start_matches(':').trim_start();
    if trimmed.is_empty() {
        return Err(CommandError::Empty);
    }

    // Substitution (`s/.../.../` or `%s/.../.../`) is recognised before the
    // whitespace split, since its argument contains no spaces to split on.
    if let Some(cmd) = parse_substitution(trimmed) {
        return cmd;
    }

    if let Some(again) = parse_substitute_again(trimmed) {
        return again;
    }
    if let Some(ranged) = parse_range_then(trimmed) {
        return Ok(ranged);
    }
    // `:$`, `:+3`, `:.-2`: vim's bare range, a line too.
    if let Some(address) = parse_line_address(trimmed) {
        return Ok(Command::GotoAddress(address));
    }
    // `:42` is a line number, as it is in vi and in Helix. Recognised before
    // the name split so no command can ever be named a number.
    if let Ok(n) = trimmed.parse::<usize>() {
        return Ok(Command::GotoLine(n));
    }
    // Still a line number when it does not fit: a word of nothing but digits
    // names no command here and never will, so 「no such command」 sent the
    // reader looking for a spelling mistake in a number.
    if trimmed.chars().all(|c| c.is_ascii_digit()) {
        return Err(CommandError::LineTooBig(trimmed.to_string()));
    }
    if counts_back_in_a_range(trimmed) {
        return Err(CommandError::MinusInRange(trimmed.to_string()));
    }

    // `:!make` is vi's, and it takes the whole rest of the line — including
    // spaces, and including a `!` of its own — so it is read before the name
    // split, like a substitution.
    if let Some(line) = trimmed.strip_prefix('!') {
        return if line.trim().is_empty() {
            Err(CommandError::MissingArgument("!"))
        } else {
            Ok(Command::Shell {
                line: line.to_string(),
                interactive: true,
            })
        };
    }

    if let Some(normal) = parse_normal(input.trim_start().trim_start_matches(':').trim_start()) {
        return normal;
    }
    if let Some(ranged) = parse_ranged(trimmed) {
        return ranged;
    }
    if let Some(read) = parse_read_shell(trimmed) {
        return read;
    }

    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let word = resolve(parts.next().unwrap());
    let rest = parts.next().unwrap_or("").trim();
    // The prefix rule goes on past the command name. The menu prints the
    // shortest unambiguous spelling of every word that may follow, and those
    // spellings have to be true: arms that match whole words would turn the
    // menu's `check (ch)` into 「不認得」 the moment `:table-check` grew a
    // sibling, and leave `:render f`, `:buffer n` and the like never working.
    // **The table first** (#368). A command that declares what it takes is
    // read by the one walk every other one is read by; what is left below is
    // the families that have not been moved over yet.
    if let Some(entry) = entry_named(word) {
        if let Some(answer) = read_params(entry, rest, word.ends_with('!')) {
            // **Said under the spelling typed**: `:ene other.txt` names `ene`,
            // the word the reader wrote, not `new`.
            return match answer {
                Err(CommandError::TakesNoArgument { command, value }) => {
                    Err(CommandError::TakesNoArgument {
                        command: entry
                            .aliases
                            .iter()
                            .copied()
                            .find(|a| *a == word)
                            .unwrap_or(command),
                        value,
                    })
                }
                answer => answer,
            };
        }
    }

    // **Nothing is left below** (#368). Every command is read by the one
    // walk, from its own declaration; what stands here is the answer for a
    // word that names none of them.
    Err(CommandError::Unknown(word.to_string()))
}

/// **A range in front of a command that takes one**: vim's `:%sort`,
/// `:2,3sort`, `:0read file`, written as this editor writes a range
/// ([`Rows`]: `,` or `-` between the ends). `None` when there is no range, or
/// the command after it takes none.
fn parse_ranged(line: &str) -> Option<Result<Command, CommandError>> {
    let (rows, rest) = parse_rows(line);
    if rest.len() == line.len() || rest.trim().is_empty() {
        return None;
    }
    match parse(rest) {
        Ok(Command::Sort { how, rows: None }) => Some(Ok(Command::Sort {
            how,
            rows: Some(rows),
        })),
        Ok(Command::SortSections { order, rows: None }) => Some(Ok(Command::SortSections {
            order,
            rows: Some(rows),
        })),
        // **The lines go after the range's last line**, as vim's `:r`.
        Ok(Command::Read {
            what,
            shell,
            after: None,
        }) if rows != Rows::Selection => Some(Ok(Command::Read {
            what,
            shell,
            after: Some(rows),
        })),
        Ok(Command::Put {
            register,
            above,
            at: None,
        }) if rows != Rows::Selection => Some(Ok(Command::Put {
            register,
            above,
            at: Some(rows),
        })),
        Ok(Command::Delete {
            register,
            count,
            rows: None,
        }) => Some(Ok(Command::Delete {
            register,
            count,
            rows: Some(rows),
        })),
        Err(e)
            if matches!(
                &e,
                CommandError::Wants {
                    command: "delete",
                    ..
                }
            ) =>
        {
            Some(Err(e))
        }
        Err(e)
            if matches!(
                &e,
                CommandError::Wants {
                    command: "sort",
                    ..
                }
            ) =>
        {
            Some(Err(e))
        }
        Err(e)
            if matches!(
                &e,
                CommandError::Wants {
                    command: "sort-sections",
                    ..
                }
            ) =>
        {
            Some(Err(e))
        }
        _ => None,
    }
}

/// **`:normal {keys}`**, a range and a `!` allowed: read before the walk and
/// before anything is trimmed, because the keys are taken as written to the
/// end of the line — `:%norm Ix ` writes the space too, as vim's does — and
/// quotes and backslashes in them are keys, not quoting.
fn parse_normal(line: &str) -> Option<Result<Command, CommandError>> {
    let (rows, rest) = parse_rows(line);
    let ranged = rest.len() != line.len();
    let name_end = rest
        .find(|c: char| c.is_whitespace() || c == '!')
        .unwrap_or(rest.len());
    let (name, after) = rest.split_at(name_end);
    if name.is_empty() || entry_named(name).is_none_or(|e| e.name != "normal") {
        return None;
    }
    let (plain, after) = match after.strip_prefix('!') {
        Some(after) => (true, after),
        None => (false, after),
    };
    let keys = after.trim_start();
    if keys.is_empty() {
        return Some(Err(CommandError::MissingArgument("normal")));
    }
    let rows = ranged.then_some(rows);
    Some(Ok(Command::Normal {
        keys: keys.to_string(),
        plain,
        rows,
    }))
}

/// **`:read !cmd`** (and `:read! cmd`, `:read!cmd`): the command's output
/// read in, as vim's. Read before the walk, which would take the quotes and
/// backslashes off a path, and a shell line needs them.
fn parse_read_shell(line: &str) -> Option<Result<Command, CommandError>> {
    let name_end = line
        .find(|c: char| c.is_whitespace() || c == '!')
        .unwrap_or(line.len());
    let (name, after) = line.split_at(name_end);
    if name.is_empty() || entry_named(name).is_none_or(|e| e.name != "read") {
        return None;
    }
    let after = after.trim_start();
    let cmd = after.strip_prefix('!')?.trim();
    Some(match cmd.is_empty() {
        true => Err(CommandError::MissingArgument("read")),
        false => Ok(Command::Read {
            what: cmd.to_string(),
            shell: true,
            after: None,
        }),
    })
}

/// What was asked of `:convert`.
///
/// Two shapes because they are two questions: what can this do, and do it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConvertAsk {
    /// `:convert` on its own — every pair it can do.
    ///
    /// **There is deliberately no default direction.** Half the manuscripts in
    /// the world want `s t` and half want `t s`; a bare `:convert` that picked
    /// one would rewrite a book the wrong way for the other half, and undo is
    /// not a good enough answer for that.
    Explain,
    /// `:convert <從> <到> [force]`.
    Run {
        from: Side,
        to: Side,
        /// Convert **words** too — OpenCC's `p` configs, which turn 内存 into
        /// 記憶體. Behind a word because it is a different promise: the text
        /// comes back a different length, and running the reverse config does
        /// not bring it back.
        force: bool,
    },
}

/// 把打進來的那一行變成它的意思。
type Build = fn(&Parsed<'_>) -> Result<Command, CommandError>;

pub struct Entry {
    /// The command word, as typed after the `:`.
    pub name: &'static str,
    /// Every other spelling that names it — the short form first, since that
    /// is the one shown. A list rather than one slot because the parser really
    /// does accept several (`:open` is also `:o`, `:edit`, `:e`), and a table
    /// that could only declare one of them would drift from the parser without
    /// anybody noticing.
    pub aliases: &'static [&'static str],
    /// One line saying what it does — short enough to sit beside the name.
    pub help: &'static str,
    /// What may follow it, in the order it is typed (#368).
    pub params: &'static [Param],
    /// **What it means** — the one place a command's meaning is written down.
    ///
    /// `None` while a family still goes through the hand-written arms of
    /// [`parse`]; when the last one is gone, so is the `Option` and so are
    /// they.
    pub build: Option<Build>,
    /// What has to be true before it does anything.
    pub needs: &'static [Need],
}

/// What `:shot` makes a picture of — Feature #189.
///
/// Two pictures, because there are two things a person means by 「截圖」. The
/// platform's screenshot program photographs a *window*: the title bar, the
/// tab strip, the terminal's own padding and whatever is in front of it. The
/// editor's own drawing is the **page** and nothing else, by construction —
/// no window, no scale, no chrome — because the renderer already produces the
/// frame cell by cell for `--shot`, so it works over ssh, on a headless
/// machine, and in a test.
///
/// The drawn page is not the bare `:shot`: what a person wants nine times out
/// of ten is a picture they can paste, and the specialist is the one that
/// should have to be named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shot {
    /// **The default.** Hand the screen to the platform's own screenshot
    /// program, which on macOS crops to the window and fills the clipboard.
    Screen,
    /// A picture kept as a file. [`ShotFormat`] says which kind, and `path`
    /// says where; without one the picture is named after the document and
    /// dated, in the downloads folder rather than beside the document.
    ///
    /// The format is not read off the extension of a name that has to be
    /// given: that makes 「plain text」 something you can only ask for by
    /// spelling out a path, and leaves the argument a free string with nothing
    /// to complete.
    File {
        how: ShotFormat,
        path: Option<String>,
    },
}

/// The three things `:shot` can leave on disk.
///
/// `Png` is not drawn by the editor at all — it is the same screenshot program
/// [`Shot::Screen`] uses, told to write a file instead of filling the
/// clipboard. So it photographs the window, while `Html` and `Text` draw the
/// page from the frame the reader is looking at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShotFormat {
    /// The page, with its colours.
    Html,
    /// The page, without them.
    Text,
    /// The window, by the platform's own program.
    Png,
}

impl ShotFormat {
    /// What the file is called after the dot.
    pub fn extension(self) -> &'static str {
        match self {
            ShotFormat::Html => "html",
            ShotFormat::Text => "txt",
            ShotFormat::Png => "png",
        }
    }
}

/// One parameter a command takes, in the order it is typed (#368).
///
/// **A command's name is one word and its parameters follow it**, the way a
/// function's name is one word and its arguments follow it — `:view-wrap-width
/// 40` is `view_wrap_width(40)`. Were `:view-wrap` and `:write-all` the same
/// shape as `:write 第三章.md`, a word list that swallows a path would have to
/// be spelled specially, and 中文 file names would be nearly lost to it (#225).
#[derive(Clone, Copy)]
pub enum Param {
    /// One of these words.
    ///
    /// `default` is what the command means with the parameter left off, and
    /// **a value list should nearly always have one**: a setting that cannot
    /// answer 「which am I now」 is a setting with a hole in it. `None` makes
    /// the parameter required, which is right for `:open`'s path and wrong for
    /// `:render`'s level.
    Words {
        of: &'static [Word],
        default: Option<&'static str>,
    },
    /// One of these words, **or anything else** — `or` is the tag of the
    /// placeholder to show for the anything ([`placeholder`]).
    ///
    /// Not a mixture for its own sake: `:view-wrap-width` takes `0` and it
    /// also takes a measure, and a reader who cannot see the word has to be
    /// told it. Said once for every command that needs it rather than once for
    /// `:write`.
    WordsOr {
        of: &'static [Word],
        default: Option<&'static str>,
        or: &'static str,
    },
    /// A path, completed from the file system by the caller.
    Path,
    /// **Words in any number and order, then a path**: what
    /// `:export` takes after its format, `vertical jlreq page=A5 out.epub`.
    /// It takes the whole of what is left, as a path does, and hands it on as
    /// typed, quotes and all: the command reads it, words and path alike
    /// ([`crate::export::Settings::read_line`]). Each slot after it offers the
    /// words again.
    Options(&'static [Word]),
    /// One of the input schemes — **whichever ones are installed** (#169).
    Schemes,
    /// A setting of the settings panel, by its TOML path:
    /// the front end hands the list over ([`set_setting_names`]). Anything
    /// else is taken too, for the panel to answer.
    Settings,
    /// Anything at all; the string is the tag of the placeholder to show
    /// while typing ([`placeholder`]). Takes the whole of what is left, so it
    /// may hold spaces.
    Free(&'static str),
}

impl Param {
    /// The words this parameter may be, as they stand now — `None` when it is
    /// not a word list at all.
    ///
    /// **Every reader of a word list goes through here**, and that is the point
    /// rather than a convenience: `Param::Schemes` is answered from a registry
    /// that a `match` arm on `Param::Words` would silently skip, and skipping
    /// it means a scheme that is installed does not appear.
    pub fn words(&self) -> Option<&'static [Word]> {
        match self {
            Param::Words { of, .. } | Param::WordsOr { of, .. } | Param::Options(of) => Some(of),
            Param::Schemes => Some(schemes()),
            Param::Settings => Some(setting_names()),
            _ => None,
        }
    }

    /// What this parameter defaults to when it is left off, if anything.
    pub fn default(&self) -> Option<&'static str> {
        match self {
            Param::Words { default, .. } | Param::WordsOr { default, .. } => *default,
            _ => None,
        }
    }

    /// Whether it takes the whole of what is left rather than one word.
    fn takes_the_rest(&self) -> bool {
        // A setting's name as the panel shows it may hold spaces
        // (`first-line indent`).
        matches!(
            self,
            Param::Path | Param::Free(_) | Param::Options(_) | Param::Settings
        )
    }

    /// Whether a word this parameter does not list is still taken — the
    /// text of a `WordsOr`, the path after an `Options`.
    fn takes_others(&self) -> bool {
        matches!(
            self,
            Param::WordsOr { .. } | Param::Options(_) | Param::Settings
        )
    }

    /// What may follow, for a listing: `<path>`, `on｜off`, or a placeholder,
    /// in the reader's language.
    pub fn hint(&self) -> String {
        // A hundred names do not make a hint.
        if let Param::Settings = self {
            return placeholder("cmd.arg.setting");
        }
        if let Param::Options(of) = self {
            let mut out: String = of.iter().map(|w| w.name).collect::<Vec<_>>().join("｜");
            out.push('｜');
            out.push_str(&placeholder("cmd.arg.path"));
            return out;
        }
        if let Param::WordsOr { of, or, .. } = self {
            let mut out: String = of.iter().map(|w| w.name).collect::<Vec<_>>().join("｜");
            out.push('｜');
            out.push_str(&placeholder(or));
            return out;
        }
        match self.words() {
            Some(words) => words.iter().map(|w| w.name).collect::<Vec<_>>().join("｜"),
            None => match self {
                Param::Path => placeholder("cmd.arg.path"),
                Param::Free(tag) => placeholder(tag),
                _ => String::new(),
            },
        }
    }
}

/// A command line after the walk has read it: which command, and what stood in
/// each of its declared parameters.
///
/// Handed to [`Entry::build`], which is the **only** place a command's meaning
/// is written down. What a parameter may be is declared once, checked once,
/// and refused once — so `:view-wrap-width sideways` is answered in the same words
/// as `:render sideways`, which forty-four hand-written arms never managed.
pub struct Parsed<'a> {
    /// The command's own name, as the table spells it.
    pub name: &'static str,
    /// Whether a `!` was typed after the name.
    pub force: bool,
    /// One entry per declared parameter, written out in full — a word list's
    /// own spelling, or the text as it was typed.
    ///
    /// Owned rather than borrowed because a path is **unquoted** on the way in
    /// ([`unquote`]), and `"a b.txt"` without its quotes is not a slice of the
    /// line that was typed.
    args: Vec<String>,
    /// Whatever was left when the declared parameters ran out. Empty for
    /// every regular command; the irregular few read it themselves.
    pub rest: &'a str,
}

impl<'a> Parsed<'a> {
    /// What stood in parameter `i`, or `None` if it was left off.
    pub fn arg(&self, i: usize) -> Option<&str> {
        self.args
            .get(i)
            .map(String::as_str)
            .filter(|a| !a.is_empty())
    }

    /// What stood in parameter `i`, refusing to guess if it was left off.
    pub fn need(&self, i: usize) -> Result<&str, CommandError> {
        self.arg(i).ok_or(CommandError::MissingArgument(self.name))
    }

    /// Parameter `i` as a number, in the command's own name if it is not one.
    pub fn number(&self, i: usize) -> Result<usize, CommandError> {
        self.number_from(i, 0)
    }

    /// Parameter `i` as a number of at least `lo`, refused with that said.
    pub fn number_from(&self, i: usize, lo: usize) -> Result<usize, CommandError> {
        self.counted(i, lo, usize::MAX, Wants::AtLeast(lo))
    }

    /// Parameter `i` as a number from `lo` to `hi`, refused with the range
    /// said: the one place the range is written, for the check and the
    /// refusal alike.
    pub fn number_in(&self, i: usize, lo: usize, hi: usize) -> Result<usize, CommandError> {
        self.counted(i, lo, hi, Wants::Range(lo, hi))
    }

    fn counted(&self, i: usize, lo: usize, hi: usize, wants: Wants) -> Result<usize, CommandError> {
        let text = self.need(i)?;
        match text.parse::<usize>() {
            Ok(n) if (lo..=hi).contains(&n) => Ok(n),
            _ => Err(CommandError::Wants {
                command: self.name,
                value: text.to_string(),
                wants,
            }),
        }
    }
}

/// The schemes the frontend found installed, or nothing while none has looked.
static FOUND_SCHEMES: std::sync::OnceLock<&'static [Word]> = std::sync::OnceLock::new();

/// Tell the command table what schemes are installed (#169).
///
/// Each pair is a tag and a display name. The name is shown beside the tag in
/// the `:` menu the way a `help` tag's translation is — an unknown tag renders
/// as itself, so a found scheme's 方案名 can stand in that slot directly and
/// reads correctly in every language, which is right, because 「冰雪四拼」 is
/// its name in all three.
///
/// Called once, at startup, before anything is drawn. A second call is ignored:
/// the completion table and the which-key panel are `&'static`, and a list that
/// changed under them mid-session would leak a slice per change for no gain.
pub fn set_schemes(found: &[(&str, &str)]) {
    // Before any leaking: a second call would otherwise leak a `Word` and two
    // strings per scheme and then throw the slice away at the `set`.
    if found.is_empty() || FOUND_SCHEMES.get().is_some() {
        return;
    }
    let words: Vec<Word> = found
        .iter()
        .map(|(tag, name)| Word {
            name: Box::leak(tag.to_string().into_boxed_str()),
            help: Box::leak(name.to_string().into_boxed_str()),
            needs: &[],
        })
        .collect();
    let _ = FOUND_SCHEMES.set(Box::leak(words.into_boxed_slice()));
}

/// The schemes `:yume-scheme` offers: what was found, else the built-in five.
pub fn schemes() -> &'static [Word] {
    FOUND_SCHEMES.get().copied().unwrap_or(SCHEMES)
}

/// The settings panel's settings, by TOML path, or nothing until the front
/// end has said.
static SETTING_NAMES: std::sync::OnceLock<&'static [Word]> = std::sync::OnceLock::new();

/// Tell the command table what settings `:settings` completes: each a TOML
/// path and the message tag of its name, which the `:` menu shows beside it.
/// Called once, at start-up; a second call is ignored, as [`set_schemes`].
pub fn set_setting_names(names: &[(&str, &'static str)]) {
    if names.is_empty() || SETTING_NAMES.get().is_some() {
        return;
    }
    let words: Vec<Word> = names
        .iter()
        .map(|(path, label)| Word {
            name: Box::leak(path.to_string().into_boxed_str()),
            help: label,
            needs: &[],
        })
        .collect();
    let _ = SETTING_NAMES.set(Box::leak(words.into_boxed_slice()));
}

/// **The settings whose name on the panel holds `typed`**, in any language
/// the name is written in, each offered by its name in the language in force,
/// its TOML path beside it: the panel goes to a setting by either
/// (`Panel::go_to`), so the name completes as surely as the path. Those whose
/// name begins with what is typed come first.
fn settings_by_name(typed: &str) -> Vec<Choice> {
    let folded = typed.to_lowercase();
    let mut found: Vec<(bool, Choice)> = setting_names()
        .iter()
        .filter_map(|w| {
            let entry = crate::messages::table().get(w.help)?;
            let begins = [entry.zht, entry.zhs, entry.en]
                .iter()
                .map(|name| name.to_lowercase())
                .filter(|name| !name.is_empty() && name.contains(&folded))
                .map(|name| name.starts_with(&folded))
                .max()?;
            let choice = Choice {
                name: crate::messages::as_written(w.help)?,
                family: None,
                needs: w.needs,
                alias: None,
                short: None,
                help: w.help,
                leading: "",
                under: String::new(),
                note: Some(w.name),
            };
            Some((begins, choice))
        })
        .collect();
    found.sort_by_key(|(begins, _)| !begins);
    found.into_iter().map(|(_, choice)| choice).collect()
}

/// The settings `:settings` offers.
/// **Spellings that work and are not printed** beside the name in a menu: a
/// longer form of a spelling that is printed (`setfiletype` beside `setf`).
/// They are declared in the entry's `aliases` like every other, so they parse
/// and the manual's command table lists them; this only keeps a menu row short.
///
/// helix's long names are here too: each is a second spelling of a yumete
/// name that already says the same thing, and printing them would double
/// the row.
pub const QUIET: &[&str] = &[
    "setfiletype",
    "outline",
    "out",
    "bclose",
    "bd",
    "bdelete",
    "bw",
    "bwipeout",
    "change-current-directory",
    "show-directory",
    "set-language",
    "set-option",
    "run-shell-command",
    "clipboard-paste-after",
    "clipboard-yank-join",
    "preview-redraw",
    "select-for-compare",
    "compare-with-selected",
];

/// **Whether the words after `:settings` are vim's `:set` words** and not a
/// setting's name. A setting is named by its path, which is always
/// `table.key`, or by its label; neither has an `=`, and none is one of the
/// five options vim's `:set` is taken for here. A `?` asks after one of those
/// five here, and after any other name on the settings page.
fn vim_options(text: &str) -> bool {
    const OPTIONS: &[&str] = &[
        "ft",
        "filetype",
        "ts",
        "tabstop",
        "sw",
        "shiftwidth",
        "tw",
        "textwidth",
        "et",
        "expandtab",
        "noet",
        "noexpandtab",
    ];
    text.split_whitespace()
        .all(|word| word.contains('=') || OPTIONS.contains(&word.strip_suffix('?').unwrap_or(word)))
}

pub fn setting_names() -> &'static [Word] {
    SETTING_NAMES.get().copied().unwrap_or(&[])
}

/// The note that goes beside a word of `args`, when there is one (#291).
///
/// **Only the scheme registry answers**, and only when it has been filled: the
/// rows [`set_schemes`] builds keep the scheme's *name* in `help` — a name and
/// not a message key — because the front end was handed both and a tag says
/// nothing on its own. The built-in five fall back to `SCHEMES`, whose `help`
/// **is** a key, and a raw key beside a row is worse than no note at all.
///
/// Everything else in the tree is a word that says what it is, and a note
/// repeating it would be noise on every row to save one.
fn note_for(param: &Param, word: &Word) -> Option<&'static str> {
    match matches!(param, Param::Schemes) && FOUND_SCHEMES.get().is_some() {
        true => Some(word.help),
        false => None,
    }
}

/// What `:shot` makes a picture of, and what it leaves behind — see [`Shot`].
///
/// Words rather than a free string, because a free string had nothing to
/// offer: typing `:shot ` opened the command panel on an empty list, which is
/// what the writer saw and asked about. `png`, `html` and `txt` each take a
/// file name after them, and without one the picture is named after the
/// document and dated.
const SHOT: &[Word] = &[
    Word {
        name: "screen",
        help: "cmd.shot.screen",
        needs: &[],
    },
    Word {
        name: "png",
        help: "cmd.shot.png",
        needs: &[],
    },
    Word {
        name: "html",
        help: "cmd.shot.html",
        needs: &[],
    },
    Word {
        name: "txt",
        help: "cmd.shot.txt",
        needs: &[],
    },
];

/// A piece of Markdown the editor can write for you.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkdownBit {
    /// `[^3]` here, `[^3]: ` at the foot, the cursor in the note.
    Footnote,
    /// `^[…]`, the cursor inside the brackets.
    InlineNote,
}

/// The sections `:help` offers.
const HELP_SECTIONS: &[Word] = &[
    Word {
        name: "chinese",
        help: "help.chinese.section-summary",
        needs: &[],
    },
    Word {
        name: "vertical",
        help: "help.vertical.title",
        needs: &[],
    },
    Word {
        name: "table",
        help: "help.table.section-summary",
        needs: &[],
    },
    Word {
        name: "commands",
        help: "help.common.every-command",
        needs: &[],
    },
];

/// One word a command accepts, and what may follow *it*.
pub struct Word {
    pub name: &'static str,
    pub help: &'static str,
    /// What has to be true before this word does anything (Feature #170).
    pub needs: &'static [Need],
}

/// A state a command needs before it can do what it says.
///
/// **The editor does not answer these with silence.** `:hanging on` on a
/// horizontal page would set a flag that nothing reads: the setting on, the
/// page unchanged, and nowhere to find out why. A prerequisite is
/// part of what a command *is*, so it is declared beside it — and then it can
/// be shown in the menu before the command is run, said plainly when it is,
/// and satisfied on request with `force`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// The page runs 縱書.
    Vertical,
    /// The margin exists — `:view-margin never` leaves nowhere to draw this.
    Margin,
    /// A table is open.
    Table,
    /// A 碼表 has been loaded.
    Scheme,
}

impl Need {
    /// What it is, in a sentence a status line can hold.
    pub fn says(self) -> String {
        match self {
            Need::Vertical => say!("need.vertical"),
            Need::Margin => say!("need.margin"),
            Need::Table => say!("need.table"),
            Need::Scheme => say!("need.scheme"),
        }
    }

    /// The command that brings it about, for the message and for `force`.
    pub fn how(self) -> &'static str {
        match self {
            Need::Vertical => ":vertical",
            Need::Margin => ":view-margin dense",
            Need::Table => ":table-render full",
            Need::Scheme => ":yume-scheme",
        }
    }
}

/// **What a switch was asked for.**
///
/// **A switch takes `on｜off`, and flips when it is typed bare; a command
/// whose argument is a value reports when typed bare**. A key, an import or a kept session has to name the
/// state it wants, since it cannot look at the screen first; a hand typing
/// wants the shortest way to turn it round. Emacs's minor modes, vim's `:set
/// wrap`/`:set wrap!` and helix's `:set`/`:toggle` all keep both.
///
/// Warning: **`Option<bool>` is one state short** — each switch would invent the
/// missing one, and the same bare command would give three different answers
/// (turn on, flip, report), with `toggle` a word only some accept. Three states
/// and one word list is what makes the rule sayable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch {
    /// The bare command: whatever it is, the other one.
    Flip,
    /// `on` or `off`.
    To(bool),
}

impl Switch {
    /// What the setting becomes, given what it is now.
    pub fn over(self, now: bool) -> bool {
        match self {
            Switch::Flip => !now,
            Switch::To(want) => want,
        }
    }

    /// The word it was asked with — for the requests the core hands the front
    /// end as text (`predict:on`).
    pub fn word(self) -> &'static str {
        match self {
            Switch::Flip => "toggle",
            Switch::To(true) => "on",
            Switch::To(false) => "off",
        }
    }
}

/// Read a line against what its command says it takes (#368).
///
/// **One walk for every command**, so that what a parameter may be is declared
/// once, checked once and refused once. Hand-written arms would each invent
/// their own answer to 「that is not one of the words」, and each one would be a
/// place the table could drift away from without anybody noticing — the menu
/// printing `check (ch)` beside words `:table ch` does not accept.
///
/// Read `on｜off`, or the bare command, which flips.
fn switched(p: &Parsed) -> Switch {
    match p.arg(0) {
        None => Switch::Flip,
        Some(word) => Switch::To(word == "on"),
    }
}

/// A window's size as `:window-width` and `:window-height` read it: `N`
/// cells, `+N` more or `-N` fewer; nothing, to be told the size.
fn cells(p: &Parsed) -> Result<Option<crate::window::Size>, CommandError> {
    use crate::window::Size;
    let Some(text) = p.arg(0) else {
        return Ok(None);
    };
    let refused = || CommandError::Wants {
        command: p.name,
        value: text.to_string(),
        wants: Wants::Said("cmd.takes.cells"),
    };
    // More than a screen has is as much as it has: the floors stop it.
    let cells = |digits: &str| -> Result<u16, CommandError> {
        let all_digits = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
        match all_digits {
            true => Ok(digits.parse().unwrap_or(u16::MAX)),
            false => Err(refused()),
        }
    };
    let size = match text.strip_prefix(['+', '-']) {
        Some(by) => {
            let by = i32::from(cells(by)?);
            Size::By(if text.starts_with('-') { -by } else { by })
        }
        None => Size::To(cells(text)?),
    };
    Ok(Some(size))
}

/// A subcommand of this command, written with a space instead of a hyphen.
///
/// Warning: **the leftover guard in [`read_params`] cannot see this one.** It reads
/// what no parameter took, and a parameter that takes the rest takes
/// everything — so `:wiki panel on` would look up an entry named 「panel on」,
/// `:write all` save the page to a file called `all`, `:search project`
/// search a path of that name, and each would look like it had worked.
/// Nine commands have both a subcommand and a first parameter wide enough to
/// swallow its name (measured: `:indent`, `:pipe`, `:replace`,
/// `:search`, `:table`, `:theme`, `:view-wrap`, `:wiki`, `:write`).
///
/// **The parameter's own words win**, so a theme or a level that happens to be
/// spelled like a subcommand is still read as itself. Only the first word is
/// asked about: a subcommand is the word right after the command, and anything
/// further along is the leftover guard's.
fn means_the_hyphenated_one(entry: &'static Entry, rest: &str) -> Option<CommandError> {
    let word = rest.split_whitespace().next()?;
    let hyphenated = format!("{}-{word}", entry.name);
    if !COMMANDS.iter().any(|e| e.name == hyphenated) {
        return None;
    }
    let declared = entry.params.first().and_then(Param::words);
    if declared.is_some_and(|list| pick(word, list).is_some()) {
        return None;
    }
    Some(CommandError::MeansTheHyphenatedOne {
        command: entry.name,
        word: word.to_string(),
    })
}

fn read_params(
    entry: &'static Entry,
    rest: &str,
    force: bool,
) -> Option<Result<Command, CommandError>> {
    let build = entry.build?;
    let mut left = rest.trim();
    if let Some(wrong) = means_the_hyphenated_one(entry, left) {
        return Some(Err(wrong));
    }
    let mut args: Vec<String> = Vec::with_capacity(entry.params.len());
    for (slot, param) in entry.params.iter().enumerate() {
        // **The last kind of parameter eats the line.** A path may hold
        // spaces, and so may the text of a `:grep`; a word never does.
        if param.takes_the_rest() {
            // A path is unquoted, the text of a `:pipe` is not — that one goes
            // to a shell, which does its own quoting, and stripping the quotes
            // here would hand it a different command.
            args.push(match matches!(param, Param::Path) {
                false if matches!(param, Param::Options(_)) => {
                    spelt_out(left, param.words().unwrap_or_default())
                }
                // A path by its shortest unambiguous spelling, as a word is;
                // anything else whole, its quotes off, for the panel to find.
                false if matches!(param, Param::Settings) => {
                    let name = ['"', '\'']
                        .iter()
                        .find_map(|q| left.strip_prefix(*q).and_then(|n| n.strip_suffix(*q)))
                        .unwrap_or(left)
                        .trim();
                    match pick(name, param.words().unwrap_or_default()) {
                        Some(word) => word.name.to_string(),
                        None => name.to_string(),
                    }
                }
                true => match unquote(left) {
                    Some(path) => path,
                    None => {
                        return Some(Err(CommandError::Wants {
                            command: entry.name,
                            value: left.to_string(),
                            wants: Wants::Said("cmd.takes.closed-quote"),
                        }))
                    }
                },
                false => left.to_string(),
            });
            left = "";
            continue;
        }
        let (head, tail) = match left.split_once(char::is_whitespace) {
            Some((head, tail)) => (head, tail.trim_start()),
            None => (left, ""),
        };
        if head.is_empty() {
            // Left off: the default if it has one, and otherwise nothing —
            // `build` decides whether it could do without it.
            args.push(param.default().unwrap_or("").to_string());
            continue;
        }
        match (
            param.words(),
            matches!(param, Param::WordsOr { .. } | Param::Settings),
        ) {
            // **The prefix rule is the walk's, not the parser's.** The menu
            // prints the shortest unambiguous spelling of every word; that
            // parenthesis is a promise, and this is where it is kept.
            (Some(list), open) => match pick(head, list)
                .map(|w| w.name)
                .or_else(|| word_from_helix(entry.name, head))
            {
                Some(word) => args.push(word.to_string()),
                None if open => args.push(head.to_string()),
                // The first list is what a bare refusal names; a later
                // one is named by its slot.
                None => {
                    let first = entry
                        .params
                        .iter()
                        .position(|p| p.words().is_some_and(|w| !w.is_empty()));
                    return Some(Err(match first == Some(slot) {
                        true => CommandError::InvalidArgument {
                            command: entry.name,
                            value: head.to_string(),
                        },
                        false => CommandError::Wants {
                            command: entry.name,
                            value: head.to_string(),
                            wants: Wants::WordsOf(slot),
                        },
                    }));
                }
            },
            (None, _) => args.push(head.to_string()),
        }
        left = tail;
    }
    // Warning: **Text nobody asked for is a typo, not a decoration.** Every regular
    // command has read what it declared by now, and `rest` is read by nothing
    // in the tree — so anything still standing here would be silently dropped.
    // `:word show off` would print the report and leave the tinting on;
    // `:buffer next` would open the picker and swallow `next`; both look like
    // the command worked.
    if !left.is_empty() {
        // When the leftover's first word is this command's own subcommand
        // spelled with a space, say the spelling instead of just「多了」——
        // that is the mistake the manual taught, and the reader is one
        // hyphen from what they meant.
        let head = left.split_whitespace().next().unwrap_or(left);
        let hyphenated = format!("{}-{head}", entry.name);
        if COMMANDS.iter().any(|e| e.name == hyphenated) {
            return Some(Err(CommandError::MeansTheHyphenatedOne {
                command: entry.name,
                word: head.to_string(),
            }));
        }
        return Some(Err(CommandError::TakesNoArgument {
            command: entry.name,
            value: left.to_string(),
        }));
    }
    Some(build(&Parsed {
        name: entry.name,
        force,
        args,
        rest: left,
    }))
}

/// What may stand between the two numbers of a size — `3x4`, `3X4`, `3×4`,
/// `3*4`, `3,4`.
///
/// One list, because two parsers for the same shape with two different lists
/// is the bug: `--shot=80,6` taken and `:table 3,4` refused with 「不認得「3,4」」.
/// The comma is in for the reason that applies to both — it is what everyone
/// tries first (§5.63).
///
/// Whitespace is not in it, because the two differ there for a real reason:
/// `:table 3 4` is two words on a command line, while `--shot` reads one
/// argument and lets ` 40 x 10 ` be trimmed at the ends.
/// **The furthest column `:rulers` takes**, the top of the range
/// `[editor] rulers` declares for a column (`settings_ui::columns`; this
/// crate cannot see that one, and `yumete-tui/tests/suite/declared_ranges.rs`
/// holds the two to one number).
pub const RULER_MOST: usize = 400;

pub const BETWEEN_TWO_NUMBERS: &[char] = &['x', 'X', '×', '*', ','];

/// What a path argument says once its quotes are off, or `None` if a quote
/// was opened and never closed.
///
/// **Measured against helix 25.07.1 rather than against the idea of a shell**
/// (in a pty, reading which file appeared on disk):
///
/// | typed | helix writes |
/// | --- | --- |
/// | `:w "a.txt"` | `a.txt` |
/// | `:w "a b.txt"` | `a b.txt` |
/// | `:w 'a.txt'` | `a.txt` |
/// | `:w a\ b.txt` | `a b.txt` |
/// | `:w 'a\ b.txt'` | `a\ b.txt` — no escapes inside quotes |
/// | `:w a"b.txt` | `a"b.txt` — a quote that does not *open* is a character |
/// | `:w pre"fix".txt` | `pre"fix".txt` |
/// | `:w "a.txt` | nothing; `'write': unterminated token a.txt` |
///
/// So a quote quotes only at the front, and inside one nothing is special.
/// That is why this is not a shell's rules: `'a\ b.txt'` keeps its backslash.
///
/// Warning: **one measured case is deliberately not matched**. `:w "a\"b.txt"`
/// writes nothing in helix, because its tokenizer ends the token at the
/// escaped quote and `:w` then has two arguments; a path here takes the whole
/// of the line, has never counted its arguments, and would write `a\"b.txt`.
///
/// A backslash outside quotes escapes the next character, **except on
/// Windows**, where it is a path separator and helix leaves it alone.
fn unquote(raw: &str) -> Option<String> {
    let mut chars = raw.chars();
    if let Some(quote @ ('"' | '\'')) = raw.chars().next() {
        let body = &raw[quote.len_utf8()..];
        return body.strip_suffix(quote).map(str::to_string);
    }
    if cfg!(windows) {
        return Some(raw.to_string());
    }
    let mut out = String::with_capacity(raw.len());
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push(chars.next().unwrap_or('\\')),
            c => out.push(c),
        }
    }
    Some(out)
}

/// **An `Options` parameter with its words written out**: each
/// piece between spaces that the prefix rule turns into one of `list`'s words
/// becomes that word, as the menu's short spellings promise (`:export html v`
/// is `vertical`); the rest — a path, a value, a quoted font list — is left
/// exactly as typed.
fn spelt_out(rest: &str, list: &[Word]) -> String {
    let mut out = String::with_capacity(rest.len());
    let mut piece = String::new();
    let flush = |piece: &mut String, out: &mut String| {
        let plain = !piece.contains(['=', '/', '\\', '.', '"', '\'', ',']);
        match pick(piece, list).filter(|_| plain && !piece.is_empty()) {
            Some(word) => out.push_str(word.name),
            None => out.push_str(piece),
        }
        piece.clear();
    };
    // Inside quotes a space does not end the piece: `"my v.html"` is a path.
    let mut quote: Option<char> = None;
    for c in rest.chars() {
        match (quote, c) {
            (None, c) if c.is_whitespace() => {
                flush(&mut piece, &mut out);
                out.push(c);
                continue;
            }
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            _ => {}
        }
        piece.push(c);
    }
    flush(&mut piece, &mut out);
    out
}

/// The command a typed word names, by prefix when it is not a whole name.
///
/// **One rule, at every level**: an unambiguous prefix names the thing. It is
/// already how subcommands work — `:yume s l` — and a command line where the
/// rule held for the second word but not the first would be a rule nobody
/// could state.
///
/// Exact names and declared aliases win over it, in that order, so `:w` stays
/// `write` even though `w` begins three commands. A prefix that names two
/// commands names neither: the word passes through unchanged and comes back as
/// "unknown", which is the truth.
fn resolve(word: &str) -> &str {
    if COMMANDS
        .iter()
        .any(|e| e.name == word || e.aliases.contains(&word))
    {
        return word;
    }
    // **A signposted old name is not a prefix**: `:ls` points
    // to `:buffer`, and once `:lsp-rename` existed it also began that name,
    // so the prefix rule ran a rename where the reader meant a list. The
    // signpost exists to answer that word; it answers it.
    if RENAMED.iter().any(|(was, _)| *was == word) {
        return word;
    }
    // **`!` composes with the prefix rule.** `:expo html` resolved and
    // `:exp! html` did not, so the shorthand a writer had settled into stopped
    // working at exactly the moment they meant「yes, overwrite it」. The bang
    // belongs to the command, not to its spelling.
    //
    // **The bang is read after the spelling, never during it**.
    // The stem names what it names without the bang, and the bang is then
    // either that command's or nothing. A walk over the forceable names alone
    // would narrow a spelling the bang has no business narrowing: `:e!` would
    // come out as `export!` (`e` is `open`'s), and `:write-q!` and `:write-!` as
    // `write-quit-all!` — overwrite everything, drop what failed, leave —
    // because `write-quit` takes no bang and the other two `write-` commands
    // take none either.
    if let Some(stem) = word.strip_suffix('!') {
        let plain = resolve(stem);
        return COMMANDS
            .iter()
            .find(|e| e.name == plain || e.aliases.contains(&plain))
            .and_then(|e| forceable(e.name))
            .unwrap_or(word);
    }
    let hits: Vec<&Entry> = COMMANDS
        .iter()
        .filter(|e| e.name.starts_with(word))
        .collect();
    if let [only] = hits.as_slice() {
        return only.name;
    }
    // **A head is not ambiguous with its own family** (#368). `:tab` matches
    // `table` and the twelve `table-…` beside it, and it has always meant the
    // first of them: the hyphen says the others are *under* it — 「命令雖然
    // 現在變成了 hyphen 連接的詞，但本質上還是有級別的」
    // — so a spelling that reaches the head reaches the head.
    let child_of = |head: &str, name: &str| {
        name.len() > head.len() + 1 && name.starts_with(head) && name.as_bytes()[head.len()] == b'-'
    };
    match hits.iter().find(|e| {
        hits.iter()
            .all(|o| o.name == e.name || child_of(e.name, o.name))
    }) {
        Some(stem) => stem.name,
        None => word,
    }
}

/// What `:export` writes, and what follows the format — **the file name comes
/// second** (§5.2.2 fault 7).
///
/// The commands that take a `!`, so a prefix of one can too — spelled the way
/// `parse` reads them back, because that spelling is the other half of the
/// answer and a second list of it goes stale: a name missing from it would
/// make `:recover!` work and `:rec!` `:recov!` `:recove!` all 「没有這個命令」
/// while `:rec` is fine. One list cannot drift from itself.
const FORCEABLE: &[&str] = &[
    // Spelled as a whole line, because the fold moved this bang off the head
    // and onto a word: `:bclose!` is now `:buffer-close!`, and a bang belongs
    // to the line it ends, not to `buffer`.
    "buffer-close!",
    "buffer-close-others!",
    "buffer-close-all!",
    "write-buffer-close!",
    // helix's `:move!` (`:mv!`): rename over a file that is already there.
    "file-rename!",
    // vim's `:sort!`, in reverse.
    "sort!",
    // vim's `:normal!`, without the reader's key bindings.
    "normal!",
    // vim's `:read! cmd`, a command's output read in.
    "read!",
    // vim's `:put!`, above the line.
    "put!",
    "write!",
    // helix's `write-all!` (`:wa!`): `:w!` for every changed buffer.
    "write-all!",
    "quit-all!",
    "quit-error!",
    // `:wqa!`: overwrite what changed outside, as `:w!` does,
    // then leave, as `:qa!` does. The oversize question still stops it — a
    // bang never answers that one (see `write_forcing`).
    "write-quit-all!",
    // `:wq!`, helix's `write-quit!`.
    "write-quit!",
    // `:x!` / `:xit!`, helix's `exit!`: `:wq!` behind `:x`'s gate.
    "exit!",
    "reload!",
    "reload-all!",
    // Opened with unsaved text, which lazygit cannot see.
    "git-lazygit!",
    "quit!",
    "export!",
    "export-as-preview!",
    // All four spellings of the panel, because the bang is the panel's
    // permission and not one command's: `:replace-project!` means over all
    // those files what `:replace!` means in this one.
    "replace!",
    "replace-buffers!",
    "replace-working!",
    "replace-project!",
    "shot!",
    // **前提一併補上，也是這一下**。不是行末一個 `force` 字——那個詞會吃掉別人的
    // 參數（`:open force` 開的是挑選器）；它是命令本身的一部分。兩個意思——「改過也要退」與「前提一併補上」——是同一個
    // 手勢：別問了，做。所以它們共用同一個 `!`，倉裏本來就有的那一個。
    //
    // 這一串就是全樹聲明了 `needs:` 的那些（`:convert!` 另算，它那個 `force` 說
    // 的是「做大的那一種改寫」）。
    "convert!",
    "yume-annotation!",
    "yume-commit!",
    "yume-autocompletion!",
    "view-sentence!",
    "view-hanging!",
    "view-meter!",
    "table-check!",
    "table-rules!",
    "table-sort!",
    "table-detail!",
    "table-numbers!",
    "table-header!",
    "table-schema!",
    "table-jump!",
];

/// **這一行末尾那個 `!` 是說給命令聽的嗎**。
///
/// [`Editor::execute`](crate::editor::Editor::execute) 要在解析**之前**知道這件事：它先算前提夠不夠，不夠而人
/// 又說了「做」，就把前提一併補上再跑。
pub fn forced(line: &str) -> bool {
    let line = line.strip_prefix(':').unwrap_or(line);
    let Some(head) = line.split_whitespace().next() else {
        return false;
    };
    head.ends_with('!') && entry_named(head).is_some()
}

/// The banged spelling of `name`, if the command takes a bang at all.
fn forceable(name: &str) -> Option<&'static str> {
    FORCEABLE
        .iter()
        .copied()
        .find(|banged| banged.strip_suffix('!') == Some(name))
}

/// The shortest unambiguous way to write `name`, among `others`.
///
/// What the menu shows in parentheses, and it is *true* — the same prefix rule
/// resolves it when typed, at every level. Worked out rather than declared, so
/// it cannot promise a spelling that a later word made ambiguous.
pub fn shortest(
    name: &'static str,
    among: impl Iterator<Item = &'static str>,
) -> Option<&'static str> {
    // **A name's own family is not competition** (#368). `y` reaches `yume`
    // and the eight `yume-…` under it, and `resolve` settles that the same way
    // a reader would: a spelling that reaches the head reaches the head. So
    // the shortest spelling is measured against everything *except* what is
    // beneath this name.
    let others: Vec<&str> = among
        .filter(|&o| o != name)
        .filter(|o| {
            !(o.len() > name.len() + 1 && o.starts_with(name) && o.as_bytes()[name.len()] == b'-')
        })
        .collect();
    for (at, _) in name.char_indices().skip(1) {
        // A signposted old name is never an abbreviation (see `resolve`).
        let signposted = RENAMED.iter().any(|(was, _)| *was == &name[..at]);
        if !signposted && !others.iter().any(|o| o.starts_with(&name[..at])) {
            return Some(&name[..at]);
        }
    }
    None
}

/// The one word of `from` that `typed` names, exactly or by prefix.
///
/// `:yume s l` is `:yume-scheme lingming` — because `s` is the only word there
/// starting with `s`, and `l` the only scheme starting with `l`. An ambiguous
/// prefix names nothing rather than guessing: `:ruby t` could be `typst` and
/// nothing else, but if a second `t` word were ever added it would stop
/// working, loudly, instead of quietly meaning the older one.
/// Warning: **大小寫不算數**。逐字節比的話，`Param::WordsOr` 那一路比不中就落到命令
/// 自己的解析器上，那些解析器多半折了大小寫——於是 `:syntax MARKDOWN`、`:theme INK`、`:layout VERTICAL` 收得下，而
/// `:language ZH`、`:export HTML`、`:render FULL`、`:keymap VIM` 一概不認。
/// **同一種參數兩種脾氣**，而讀者分不出哪個命令走哪一路。表裏的詞全是小寫 ASCII，
/// 所以折一下没有別的影響。
pub fn pick<'a>(typed: &str, from: &'a [Word]) -> Option<&'a Word> {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    if let Some(exact) = from.iter().find(|w| same(w.name, typed)) {
        return Some(exact);
    }
    let lower = typed.to_ascii_lowercase();
    let mut starting = from
        .iter()
        .filter(|w| w.name.to_ascii_lowercase().starts_with(&lower));
    match (starting.next(), starting.next()) {
        (Some(only), None) => Some(only),
        _ => None,
    }
}

/// The command a head word names — **by the parser's rule, not a stricter one**.
///
/// `resolve` for the prefix, `forceable` for the bang, and only then the
/// table. Four readers of `COMMANDS` had spelled this walk out by hand and two
/// of them stopped at the exact name, so `:tab rules` **ran** while `:tab `
/// drew nothing: the menu vanished on the abbreviation it had printed itself
/// (§5.2.2 fault 1).
///
/// The bang belongs to the command, not to its spelling — without it, the line
/// where a path is *most* likely to be Chinese, `:w! 第三章.md`, the one you
/// type because the file is already there, would be the one line that
/// refused the IME. How far the bang is followed is the comment below.
fn entry_named(head: &str) -> Option<&'static Entry> {
    let spelled = |word: &str| {
        COMMANDS
            .iter()
            .find(|e| e.name == word || e.aliases.contains(&word))
    };
    let head = resolve(head);
    if let Some(entry) = spelled(head) {
        return Some(entry);
    }
    // A banged spelling `resolve` could not settle on its own. It hands back
    // `write!` for `:w!`, but leaves `:q!` exactly as it found it, because two
    // commands begin with `q` and only their **banged** spellings tell them
    // apart — which is what `parse` matches on and what a hand meaning「不存了」
    // actually types. So the stem is resolved in its own right.
    //
    // **Only where the bang is really this command's**: `:o!` and `:e!` are
    // retired outright, and an unconditional strip would resurrect them — `:o!
    // 第三章.md` would become `open` and be offered the IME for a line that can
    // only end in an error.
    let entry = spelled(resolve(head.strip_suffix('!')?))?;
    forceable(entry.name).map(|_| entry)
}

/// A word offered by completion, whether a command or an argument.
#[derive(Debug, Clone)]
pub struct Choice {
    /// How many commands stand **under** this one, folded away (#369).
    ///
    /// `Some(12)` on the row that stands for the whole `view-…` family while
    /// nothing has narrowed it. The hyphen says a name has levels — 「`view-aaaa`
    /// 就是 `view` 的二級命令」 — and a menu is glanced at rather than read, so
    /// the levels are what it folds along. Nothing is *declared* for this: it
    /// is read off the names, which is why there is still one place a command
    /// says what it is called.
    pub family: Option<usize>,
    pub name: &'static str,
    /// The other spellings of this same command, joined for the brackets.
    ///
    /// **All of them, not the first.** `exit` answers to `:x` and to `:xit`,
    /// and no alias has a line of its own in the menu — so a
    /// bracket showing only the first would be the only place the second
    /// could have been found, showing half.
    pub alias: Option<String>,
    /// The shortest prefix that names this and nothing else beside it, when
    /// that is shorter than the whole word.
    ///
    /// Worked out rather than declared, so it cannot go stale: adding a second
    /// word starting with `s` lengthens what `scheme` shows, in the same edit
    /// that made it true.
    pub short: Option<&'static str>,
    pub help: &'static str,
    /// What is written before it when it is shown: `:` for a command, nothing
    /// for a word it takes. A colon on `on` would be a lie about how to type
    /// it.
    pub leading: &'static str,
    /// The words this one lives under, when it is being shown *beside* its
    /// parent rather than after it — `yume`, for the `scheme` in `:yume`'s
    /// list. Empty for everything else.
    ///
    /// A `String` rather than a `&'static str` because a deep match (#223)
    /// carries a whole path: `:lingming` is answered with `yume scheme
    /// lingming`, and `yume scheme` is two words that exist separately in the
    /// table and nowhere together.
    pub under: String,
    /// What has to be true before it does anything.
    pub needs: &'static [Need],
    /// A word beside the name, for the rows whose name does not say what they
    /// are (#291).
    ///
    /// **Not every row wants one** — 「on」 beside 「on」 is noise, and the
    /// footer already explains whatever is highlighted. The row that needs one
    /// is the row whose name is an *identifier*: a scheme somebody installed
    /// is `custom.6947b838` on the line and 「冰雪清韻」 in their head, and a
    /// list of eight hexadecimal names is a list you have to Tab through to
    /// read. The tag stays the value — it is stable and it cannot collide —
    /// and the name comes along beside it, in the quiet ink.
    pub note: Option<&'static str>,
}

impl Choice {
    /// What Tab writes for this choice, and what the menu shows.
    ///
    /// A promoted child carries its parent with it: picking `scheme` out of
    /// `:yume`'s list has to leave `:yume-scheme` on the line, not `:scheme`.
    pub fn written(&self) -> String {
        match self.under.is_empty() {
            true => self.name.to_string(),
            false => format!("{} {}", self.under, self.name),
        }
    }

    /// The **other** spellings worth printing beside this one, if any.
    ///
    /// Not all of them: a menu is read, and a column of
    /// parentheses holding `(rec)` `(rel)` `(red)` `(lay)` `(sho)` is a column
    /// of noise. Two rules, and between them they keep only what a reader
    /// could not have worked out:
    ///
    /// * **Two characters or fewer** is worth knowing however it was arrived
    ///   at — `(w)` `(q)` `(th)` — because nobody wants to type the other
    ///   five letters and nothing else says they need not.
    /// * **A different word** is worth knowing at any length: `wc` is 「word
    ///   count」, `ro` is not how `readonly` begins, and `fmt` is a
    ///   contraction somebody chose. None of these could be guessed from the
    ///   name.
    ///
    /// What that leaves out is a **clipped name** longer than two — `syn`,
    /// `red`, `rel` — which says only 「the first three letters work」, and the
    /// prefix rule already says that about every command; and the
    /// [`QUIET`] ones, which a shorter spelling beside them already stands for.
    pub fn spelt(&self) -> Option<String> {
        let worth = |spelling: &str| {
            !QUIET.contains(&spelling)
                && (spelling.chars().count() <= 2 || !self.name.starts_with(spelling))
        };
        let declared: Vec<&str> = self
            .alias
            .iter()
            .flat_map(|all| all.split(' '))
            .filter(|a| worth(a))
            .collect();
        match declared.is_empty() {
            false => Some(declared.join(" ")),
            true => self.short.filter(|s| worth(s)).map(str::to_string),
        }
    }

    /// The whole row, **as a menu draws it** (#369).
    ///
    /// Told apart from [`Choice::written`] because Tab writes one of those
    /// onto the command line and a menu draws one of these: `:table  (ta) +12`
    /// says what is there, and is not something anybody can type.
    pub fn shown(&self) -> String {
        let mut out = self.written();
        if let Some(spelt) = self.spelt() {
            out.push_str(&format!(" ({spelt})"));
        }
        if let Some(more) = self.family {
            out.push_str(&format!(" +{more}"));
        }
        out
    }
}

/// The words a command takes, shown under the command itself.
///
/// Typing `:yume` must not answer with one entry — `:yume` — leaving a reader
/// no way to find out from there that the input method's whole set of commands
/// lives under that word. The list says so: the command, and then everything
/// it takes, spelled the way you would type it.
fn children(under: &'static str, param: &Param) -> Vec<Choice> {
    match param.words() {
        Some(list) => list
            .iter()
            .map(|w| Choice {
                name: w.name,
                family: None,
                needs: w.needs,
                alias: None,
                // The short form of a word is only short beside its siblings;
                // spelled out under its parent it would be a second way to
                // read the same row.
                short: None,
                help: w.help,
                leading: "",
                under: under.to_string(),
                note: note_for(param, w),
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Every word deeper in the tree whose name starts with `typed`, carrying the
/// path that has to be typed to reach it (#223).
///
/// The fallback for a word that names nothing at the depth it was typed at.
/// `:vert` is not a command — but `vertical` is a word `:layout` takes, and
/// that is what the reader who typed it meant. The tree is already walked to
/// offer children; this walks the rest of it.
///
/// **Only when nothing matched at this depth.** `:t` is a question about
/// `:table`, and answering it with a dozen grandchildren called `top` and
/// `tight` would bury the answer under the guesses.
fn deep(
    param: &'static Param,
    path: &[&'static str],
    typed: &str,
    leading: &'static str,
    out: &mut Vec<Choice>,
) {
    // The `Param` rather than the list it holds, because a note is a property
    // of *where the words came from* and not of the words (#291) — `note_for`
    // has to be able to ask.
    let Some(list) = param.words() else {
        return;
    };
    for w in list {
        let note = note_for(param, w);
        if w.name.starts_with(typed) || note.is_some_and(|n| n.contains(typed)) {
            out.push(Choice {
                name: w.name,
                family: None,
                needs: w.needs,
                alias: None,
                // Same reason as `children`: a short form is only short beside
                // its siblings, and this row is being read beside its path.
                short: None,
                help: w.help,
                leading,
                under: path.join(" "),
                note,
            });
        }
    }
}

/// The same, from the top: every subcommand of every command.
///
/// Sorted shallowest first, so `:vertical` is offered before something
/// three words down that happens to share the prefix.
///
/// **`:help`'s own words go last.** Every one of them is the name of something
/// else — that is what a help topic *is* — so in a deep match they shadow the
/// thing itself: `:vert` would be answered 「read about 竪排」 before 「switch
/// to 竪排」. The reader who typed the name of a thing meant the thing.
fn deep_from_root(typed: &str) -> Vec<Choice> {
    let mut out = Vec::new();
    for e in COMMANDS {
        // **Every parameter, not only the first.** `:vert` reaches
        // `:vertical` because `vertical` is what `:layout`'s one
        // parameter may be; a mood is what `:theme-mode`'s may be, and a
        // reader typing `dark` means that just as plainly.
        //
        // Warning: **不是「`:theme` 的*第二個*參數」**。`:theme` 只有一個參數，
        // `:theme ink dark` 是被拒的——明暗在 `:theme-mode`。
        let before = out.len();
        for param in e.params {
            deep(param, &[e.name], typed, ":", &mut out);
        }
        // `:convert` reads a side into both of its slots, so the same word
        // stands in two of them — and it is still one word.
        let mut seen: Vec<&str> = Vec::new();
        let tail: Vec<Choice> = out
            .split_off(before)
            .into_iter()
            .filter(|c| match seen.contains(&c.name) {
                true => false,
                false => {
                    seen.push(c.name);
                    true
                }
            })
            .collect();
        out.extend(tail);
    }
    let about = |c: &Choice| c.under.starts_with("help");
    out.sort_by(|a, b| {
        (about(a), a.under.split(' ').count(), &a.under, a.name).cmp(&(
            about(b),
            b.under.split(' ').count(),
            &b.under,
            b.name,
        ))
    });
    out
}

/// Dark, light, or whichever the terminal is.
///
/// Not a colour and not a theme: the same three anchors read one way on a dark
/// ground and another on a light one, so this says which of the two the theme
/// is being asked for — and `System` says *don't ask me, ask the terminal*.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    /// Whatever the terminal answered when it was asked its background.
    System,
    Dark,
    Light,
}

/// Which way a search runs.
const AXIS: &[Word] = &[
    Word {
        name: "row",
        help: "cmd.axis.row",
        needs: &[],
    },
    Word {
        name: "column",
        help: "cmd.axis.column",
        needs: &[],
    },
];

/// How loudly the editor talks beside the caret (Feature #284).
const HUD: &[Word] = &[
    Word {
        name: "off",
        help: "cmd.hud.off",
        needs: &[],
    },
    Word {
        name: "basic",
        help: "cmd.hud.basic",
        needs: &[],
    },
    Word {
        name: "full",
        help: "cmd.hud.full",
        needs: &[],
    },
];

const RENDER: &[Word] = &[
    Word {
        name: "off",
        help: "cmd.render.off",
        needs: &[],
    },
    Word {
        name: "basic",
        help: "cmd.render.basic",
        needs: &[],
    },
    Word {
        name: "full",
        help: "cmd.render.full",
        needs: &[],
    },
];

/// `:preview-fit` takes one of these.
const PREVIEW_FIT: &[Word] = &[
    Word {
        name: "width",
        help: "cmd.preview-fit.width",
        needs: &[],
    },
    Word {
        name: "page",
        help: "cmd.preview-fit.page",
        needs: &[],
    },
];

/// `:view-wrap-height`'s one word: `0` follows the window.
const WRAP_HEIGHT: &[Word] = &[Word {
    name: "0",
    help: "cmd.wrap.zong-0",
    needs: &[],
}];

/// `:line-numbers` takes one of these.
const LINE_NUMBER_WORDS: &[Word] = &[
    Word {
        name: "absolute",
        help: "label.line-numbers.absolute",
        needs: &[],
    },
    Word {
        name: "relative",
        help: "label.line-numbers.relative",
        needs: &[],
    },
    Word {
        name: "none",
        help: "label.line-numbers.none",
        needs: &[],
    },
];

/// `:view-wrap-width`'s one word: `0` follows the window.
const WRAP_WIDTH: &[Word] = &[Word {
    name: "0",
    help: "cmd.wrap.0",
    needs: &[],
}];

/// `:yume-annotation`'s words: off, the next, and yume's two modes. A mode
/// the config adds is typed by name.
const ANNOTATIONS: &[Word] = &[
    Word {
        name: "off",
        help: "cmd.annotations.off",
        needs: &[],
    },
    Word {
        name: "next",
        help: "cmd.annotations.next",
        needs: &[],
    },
    Word {
        name: "multi",
        help: "cmd.annotations.multi",
        needs: &[],
    },
    Word {
        name: "double",
        help: "cmd.annotations.double",
        needs: &[],
    },
];

/// The three 上屏方式 — *when* a finished code goes to the page.
///
/// The names are yume's own tags (`CommitStrategy::from_str_tag`), so that a
/// setting written here means the same thing in the input method's own panel
/// on macOS and Windows. `auto` is taken as 唯一 because that is what the
/// habit calls it — 自動上屏.
const COMMITS: &[Word] = &[
    // **`default` 是「算了，認方案的」**。没有它，撥過一次上屏方式就回不去了：
    // 別的詞都是一個具體的方式，而「這個方案自己說了算」是配置不寫
    // 那一格的意思，命令行上說不出來。
    //
    // Warning: `d` 認不出一個——`def` 與 `del` 纔分得開。
    Word {
        name: "default",
        help: "cmd.commits.default",
        needs: &[],
    },
    Word {
        name: "delayed",
        help: "cmd.commits.delayed",
        needs: &[],
    },
    Word {
        name: "unique",
        help: "cmd.commits.unique",
        needs: &[],
    },
    Word {
        name: "fluency",
        help: "cmd.commits.fluency",
        needs: &[],
    },
];

/// `:view-diagnostics`'s words: the three levels `[editor]
/// end_of_line_diagnostics` writes.
const EOL_LEVELS: &[Word] = &[
    Word {
        name: "off",
        help: "settings.pick.eol-diagnostics.off",
        needs: &[],
    },
    Word {
        name: "basic",
        help: "settings.pick.eol-diagnostics.basic",
        needs: &[],
    },
    Word {
        name: "full",
        help: "settings.pick.eol-diagnostics.full",
        needs: &[],
    },
];

/// `:encoding`'s words, [`crate::encoding::NAMES`].
const ENCODINGS: &[Word] = &[
    Word {
        name: "utf-8",
        help: "cmd.encodings.utf-8",
        needs: &[],
    },
    Word {
        name: "gb18030",
        help: "cmd.encodings.gb18030",
        needs: &[],
    },
    Word {
        name: "big5",
        help: "cmd.encodings.big5",
        needs: &[],
    },
    Word {
        name: "shift-jis",
        help: "cmd.encodings.shift-jis",
        needs: &[],
    },
    Word {
        name: "euc-jp",
        help: "cmd.encodings.euc-jp",
        needs: &[],
    },
    Word {
        name: "euc-kr",
        help: "cmd.encodings.euc-kr",
        needs: &[],
    },
    Word {
        name: "utf-16le",
        help: "cmd.encodings.utf-16le",
        needs: &[],
    },
    Word {
        name: "utf-16be",
        help: "cmd.encodings.utf-16be",
        needs: &[],
    },
];

/// 字集過濾——`:yume-charset` 的四個詞，yume 自己的名字。
const CHARSETS: &[Word] = &[
    Word {
        name: "all",
        help: "ime.charset.all",
        needs: &[],
    },
    Word {
        name: "common",
        help: "ime.charset.common",
        needs: &[],
    },
    Word {
        name: "tonggui",
        help: "ime.charset.tonggui",
        needs: &[],
    },
    Word {
        name: "harmonic",
        help: "ime.charset.harmonic",
        needs: &[],
    },
];

/// 單字派——`:yume-single-char` 的三個詞，yume 自己的名字，⌃⇧D 輪換的次序。
const SINGLE_CHARS: &[Word] = &[
    Word {
        name: "both",
        help: "ime.single-char.both",
        needs: &[],
    },
    Word {
        name: "primary",
        help: "ime.single-char.primary",
        needs: &[],
    },
    Word {
        name: "strict",
        help: "ime.single-char.strict",
        needs: &[],
    },
];

/// 字集排序——`:yume-charset-sort` 的四個詞。
const CHARSET_SORTS: &[Word] = &[
    Word {
        name: "original",
        help: "ime.sort.original",
        needs: &[],
    },
    Word {
        name: "common",
        help: "ime.sort.common",
        needs: &[],
    },
    Word {
        name: "tonggui",
        help: "ime.sort.tonggui",
        needs: &[],
    },
    Word {
        name: "harmonic",
        help: "ime.sort.harmonic",
        needs: &[],
    },
];

/// 整句字集軌——`:yume-lanes` 的詞：一軌的名字提到首軌，`default` 回到宇夢的次序。
const LANES: &[Word] = &[
    Word {
        name: "tonggui",
        help: "ime.lane.tonggui",
        needs: &[],
    },
    Word {
        name: "tongfan",
        help: "ime.lane.tongfan",
        needs: &[],
    },
    Word {
        name: "tai",
        help: "ime.lane.tai",
        needs: &[],
    },
    Word {
        name: "common",
        help: "ime.lane.common",
        needs: &[],
    },
    Word {
        name: "harmonic",
        help: "ime.lane.harmonic",
        needs: &[],
    },
    Word {
        name: "guji",
        help: "ime.lane.guji",
        needs: &[],
    },
    Word {
        name: "gang",
        help: "ime.lane.gang",
        needs: &[],
    },
    Word {
        name: "default",
        help: "cmd.lanes.default",
        needs: &[],
    },
];

/// How many characters `:genda-top` and its scopes take: the number typed,
/// or [`crate::genda::DEFAULT_TOP`].
fn genda_top_count(p: &Parsed) -> Result<usize, CommandError> {
    match p.arg(0).map(str::trim) {
        None | Some("") => Ok(crate::genda::DEFAULT_TOP),
        Some(text) => match text.parse::<usize>() {
            Ok(n) if n > 0 => Ok(n),
            _ => Err(CommandError::Wants {
                command: p.name,
                value: text.to_string(),
                wants: Wants::AtLeast(1),
            }),
        },
    }
}

/// The ranks `:genda-top-chars` takes ([`crate::genda::ranks`]): ranks 1
/// to [`crate::genda::DEFAULT_TOP`] when nothing is typed.
fn genda_top_ranks(p: &Parsed) -> Result<(usize, usize), CommandError> {
    match p.arg(0).map(str::trim) {
        None | Some("") => Ok((1, crate::genda::DEFAULT_TOP)),
        Some(text) => crate::genda::ranks(text).ok_or_else(|| CommandError::Wants {
            command: p.name,
            value: text.to_string(),
            wants: Wants::Said("cmd.takes.ranks"),
        }),
    }
}

/// A criterion of `:genda-goal-…`, in hundredths: a number, or `off` or `0`
/// for none.
fn genda_goal_value(p: &Parsed) -> Result<u32, CommandError> {
    let text = p.need(0)?;
    crate::genda::hundredths(text).ok_or_else(|| CommandError::Wants {
        command: p.name,
        value: text.to_string(),
        wants: Wants::Said("cmd.takes.a-number"),
    })
}

/// `:genda-goal` and each of its criteria: `off`.
const GENDA_GOAL: &[Word] = &[Word {
    name: "off",
    help: "cmd.genda-goal.off",
    needs: &[],
}];

/// `:genda-length`: the presets, and `all` for 全文.
const GENDA_LENGTHS: &[Word] = &[
    Word {
        name: "10",
        help: "cmd.genda-lengths.n",
        needs: &[],
    },
    Word {
        name: "15",
        help: "cmd.genda-lengths.n",
        needs: &[],
    },
    Word {
        name: "25",
        help: "cmd.genda-lengths.n",
        needs: &[],
    },
    Word {
        name: "50",
        help: "cmd.genda-lengths.n",
        needs: &[],
    },
    Word {
        name: "100",
        help: "cmd.genda-lengths.n",
        needs: &[],
    },
    Word {
        name: "200",
        help: "cmd.genda-lengths.n",
        needs: &[],
    },
    Word {
        name: "500",
        help: "cmd.genda-lengths.n",
        needs: &[],
    },
    Word {
        name: "all",
        help: "cmd.genda-lengths.all",
        needs: &[],
    },
];

/// 候選擺在哪——`:yume-panel` 的三個詞。
const PANELS: &[Word] = &[
    Word {
        name: "box",
        help: "cmd.panels.box",
        needs: &[],
    },
    Word {
        name: "bottom",
        help: "cmd.panels.bottom",
        needs: &[],
    },
    Word {
        name: "inline",
        help: "cmd.panels.inline",
        needs: &[],
    },
];

/// 正在打的那一段寫在哪、寫什麼——`:yume-inline-preedit` 的三個詞。
const PREEDITS: &[Word] = &[
    Word {
        name: "off",
        help: "cmd.inline-preedits.off",
        needs: &[],
    },
    Word {
        name: "composition",
        help: "cmd.inline-preedits.composition",
        needs: &[],
    },
    Word {
        name: "preview",
        help: "cmd.inline-preedits.preview",
        needs: &[],
    },
];

/// The input schemes yume ships with.
const SCHEMES: &[Word] = &[
    Word {
        name: "lingming",
        help: "cmd.schemes.lingming",
        needs: &[],
    },
    Word {
        name: "xingchen",
        help: "cmd.schemes.xingchen",
        needs: &[],
    },
    Word {
        name: "qingyun",
        help: "cmd.schemes.qingyun",
        needs: &[],
    },
    Word {
        name: "riyue",
        help: "cmd.schemes.riyue",
        needs: &[],
    },
    Word {
        name: "pinyin",
        help: "cmd.schemes.pinyin",
        needs: &[],
    },
];

/// The languages a file may be read as.
const SYNTAXES: &[Word] = &[
    Word {
        name: "markdown",
        help: "cmd.syntaxes.markdown",
        needs: &[],
    },
    Word {
        name: "typst",
        help: "cmd.syntaxes.typst",
        needs: &[],
    },
    Word {
        name: "text",
        help: "cmd.syntaxes.text",
        needs: &[],
    },
    // A file that is code (#420): coloured by its grammar, no markup.
    Word {
        name: "python",
        help: "cmd.syntaxes.code",
        needs: &[],
    },
    Word {
        name: "javascript",
        help: "cmd.syntaxes.code",
        needs: &[],
    },
    Word {
        name: "json",
        help: "cmd.syntaxes.code",
        needs: &[],
    },
    Word {
        name: "yaml",
        help: "cmd.syntaxes.code",
        needs: &[],
    },
    Word {
        name: "toml",
        help: "cmd.syntaxes.code",
        needs: &[],
    },
    Word {
        name: "html",
        help: "cmd.syntaxes.code",
        needs: &[],
    },
    Word {
        name: "css",
        help: "cmd.syntaxes.code",
        needs: &[],
    },
    // Warning: **這張表就是 `:syntax` 收得了什麼**。前綴規則（`pick`）跑在它上面，
    // 而真正解析參數的 `Syntax::parse` 認二十幾個名字——表裏少了的話，`c` 唯一命中
    // `css`、`java` 唯一命中 `javascript`，而 C 和 Java 都是真語言，`:syntax` 卻
    // **一個都選不到**。少寫一行不是少一條補全，
    // 是少一個答案。
    Word {
        name: "ada",
        help: "cmd.syntaxes.code",
        needs: &[],
    },
    Word {
        name: "c",
        help: "cmd.syntaxes.code",
        needs: &[],
    },
    Word {
        name: "gas",
        help: "cmd.syntaxes.code",
        needs: &[],
    },
    Word {
        name: "go",
        help: "cmd.syntaxes.code",
        needs: &[],
    },
    Word {
        name: "java",
        help: "cmd.syntaxes.code",
        needs: &[],
    },
    Word {
        name: "nasm",
        help: "cmd.syntaxes.code",
        needs: &[],
    },
    Word {
        name: "pascal",
        help: "cmd.syntaxes.code",
        needs: &[],
    },
    Word {
        name: "r",
        help: "cmd.syntaxes.code",
        needs: &[],
    },
    Word {
        name: "rust",
        help: "cmd.syntaxes.code",
        needs: &[],
    },
];

/// How much 首行縮進 is drawn — the same three levels `:render` has.
const INDENT_LEVELS: &[Word] = &[
    Word {
        name: "off",
        help: "cmd.indent.off",
        needs: &[],
    },
    Word {
        name: "basic",
        help: "cmd.indent.basic",
        needs: &[],
    },
    Word {
        name: "full",
        help: "cmd.indent.full",
        needs: &[],
    },
];

/// The shipped keymaps (#428).
const KEYMAPS: &[Word] = &[
    Word {
        name: "helix",
        help: "cmd.keymaps.helix",
        needs: &[],
    },
    Word {
        name: "vim",
        help: "cmd.keymaps.vim",
        needs: &[],
    },
];

/// The yumete flavour's levels, as `yumete_cjk::FlavorLevel::NAMES` spells them.
const FLAVOR_LEVELS: &[Word] = &[
    Word {
        name: "off",
        help: "cmd.flavor.off",
        needs: &[],
    },
    Word {
        name: "basic",
        help: "cmd.flavor.basic",
        needs: &[],
    },
    Word {
        name: "full",
        help: "cmd.flavor.full",
        needs: &[],
    },
];

/// What Tab types in Insert mode.
const TAB_INSERTS: &[Word] = &[
    Word {
        name: "spaces",
        help: "cmd.tabs.spaces",
        needs: &[],
    },
    Word {
        name: "tab",
        help: "cmd.tabs.tab",
        needs: &[],
    },
];

const AUTO_PAIRS: &[Word] = &[
    Word {
        name: "off",
        help: "settings.pick.auto-pairs.off",
        needs: &[],
    },
    Word {
        name: "minimal",
        help: "settings.pick.auto-pairs.minimal",
        needs: &[],
    },
    Word {
        name: "basic",
        help: "settings.pick.auto-pairs.basic",
        needs: &[],
    },
    Word {
        name: "full",
        help: "settings.pick.auto-pairs.full",
        needs: &[],
    },
];

const HINTS: &[Word] = &[
    Word {
        name: "none",
        help: "cmd.hints.none",
        needs: &[],
    },
    Word {
        name: "color",
        help: "cmd.hints.color",
        needs: &[],
    },
    Word {
        name: "symbol",
        help: "cmd.hints.symbol",
        needs: &[],
    },
];

/// How much of a `|` table is drawn — the same three levels `:render` has,
/// in this dimension's own words.
///
/// The three levels `:table-render` takes — **and the `空格 t o|b|f` menu's own
/// three lines**, read from the one entry each, so the wording is written once.
/// The key and the
/// argument do the same thing, so a reader who has read one of them has read
/// the other, and there is no second wording to keep true.
const TABLE_LEVELS: &[Word] = &[
    Word {
        name: "off",
        help: "hint.table.back-to-prose",
        needs: &[],
    },
    Word {
        name: "basic",
        help: "hint.table.operate-it",
        needs: &[],
    },
    // **全窗 is the third answer to the same question**: `␣tt` is
    // `table-render window`, since it does not overlap the other levels.
    // `空格 t q` stays a key with no command of its own — it acts only in 全窗.
    Word {
        name: "window",
        help: "hint.table.whole-window",
        needs: &[],
    },
];

const RULES: &[Word] = &[
    Word {
        name: "off",
        help: "cmd.rules.off",
        needs: &[],
    },
    Word {
        name: "color",
        help: "cmd.rules.color",
        needs: &[],
    },
    Word {
        name: "line",
        help: "cmd.rules.line",
        needs: &[],
    },
];

/// Which line `:table-rules line` draws.
const STROKES: &[Word] = &[
    Word {
        name: "solid",
        help: "cmd.strokes.solid",
        needs: &[],
    },
    Word {
        name: "dash",
        help: "cmd.strokes.dash",
        needs: &[],
    },
    Word {
        name: "double",
        help: "cmd.strokes.double",
        needs: &[],
    },
];

/// `:theme` and what may follow it.
///
/// The mood words sit at both levels, so `:theme dark` and `:theme moxiang
/// dark` are both sentences — the theme's name is worth saying and worth
/// leaving out, and neither should be a special case.
const THEMES: &[Word] = &[
    // Warning: **The three moods are not here** (#449): 「主題」 would mean both
    // 「哪一套墨」 and 「深還是淺」 on one menu. They live under `:theme-mode`
    // ([`MOODS`]).
    Word {
        // 墨香
        name: "ink",
        help: "cmd.themes.ink",
        needs: &[],
    },
    Word {
        // One Dark, after One Dark Pro, under 墨香: the two most used.
        name: "one-dark",
        help: "cmd.themes.one-dark",
        needs: &[],
    },
    Word {
        // GitHub, light and dark.
        name: "github",
        help: "cmd.themes.github",
        needs: &[],
    },
    Word {
        // Monokai, as VS Code ships it.
        name: "monokai",
        help: "cmd.themes.monokai",
        needs: &[],
    },
    Word {
        // Dracula.
        name: "dracula",
        help: "cmd.themes.dracula",
        needs: &[],
    },
    Word {
        name: "tokyo-night",
        help: "cmd.themes.tokyo-night",
        needs: &[],
    },
    Word {
        name: "catppuccin",
        help: "cmd.themes.catppuccin",
        needs: &[],
    },
    Word {
        name: "gruvbox",
        help: "cmd.themes.gruvbox",
        needs: &[],
    },
    Word {
        // 黑白
        name: "bw",
        help: "cmd.themes.bw",
        needs: &[],
    },
    Word {
        // 莫蘭迪
        name: "morandi",
        help: "cmd.themes.morandi",
        needs: &[],
    },
];

/// The table declares the formats, not `Args::Free("<檔名>")`, because `parse`
/// reads the format first: a prompt asking for a file name would answer
/// `:export 第三章.md` with 「没有『第三章.md』這種格式」. And a free argument
/// has no words in it, so `html` `typst` `csv` `tsv` would appear nowhere in
/// `::`'s corpus: four names you would have to already know to find.
const EXPORT_FORMATS: &[Word] = &[
    Word {
        name: "html",
        help: "cmd.export.html",
        needs: &[],
    },
    Word {
        name: "typst",
        help: "cmd.export.typst",
        needs: &[],
    },
    Word {
        name: "epub",
        help: "cmd.export.epub",
        needs: &[],
    },
    Word {
        name: "docx",
        help: "cmd.export.docx",
        needs: &[],
    },
    // A grid, not a page: these come from the table under the cursor. See
    // [`crate::export::delimiter_of`] for why they are not `Format` variants.
    //
    // **No `Need::Table`**, although one would parse: away from a table the
    // export already answers with the row it wanted and the `|` it was looking
    // for, and a prerequisite would replace that with 「需要：表格模式——句末加
    // force 一併打開」 — an offer to *open* a table where there is none.
    Word {
        name: "csv",
        help: "cmd.export.csv",
        needs: &[],
    },
    Word {
        name: "tsv",
        help: "cmd.export.tsv",
        needs: &[],
    },
];

/// **The words `:export` takes after its format**, each the
/// `[export]` setting of the same name for this one export; the same list
/// `ye --export` reads ([`crate::export::WORDS`]).
const EXPORT_WORDS: &[Word] = &[
    Word {
        name: "vertical",
        help: "cmd.export.vertical",
        needs: &[],
    },
    Word {
        name: "horizontal",
        help: "cmd.export.horizontal",
        needs: &[],
    },
    Word {
        name: "hanging",
        help: "cmd.export.hanging",
        needs: &[],
    },
    Word {
        name: "no-hanging",
        help: "cmd.export.no-hanging",
        needs: &[],
    },
    Word {
        name: "ruby-html",
        help: "cmd.export.ruby-html",
        needs: &[],
    },
    Word {
        name: "no-ruby-html",
        help: "cmd.export.no-ruby-html",
        needs: &[],
    },
    Word {
        name: "ruby-typst",
        help: "cmd.export.ruby-typst",
        needs: &[],
    },
    Word {
        name: "no-ruby-typst",
        help: "cmd.export.no-ruby-typst",
        needs: &[],
    },
    Word {
        name: "ruby-markdown",
        help: "cmd.export.ruby-markdown",
        needs: &[],
    },
    Word {
        name: "no-ruby-markdown",
        help: "cmd.export.no-ruby-markdown",
        needs: &[],
    },
    Word {
        name: "turn",
        help: "cmd.export.turn",
        needs: &[],
    },
    Word {
        name: "jlreq",
        help: "cmd.export.jlreq",
        needs: &[],
    },
    Word {
        name: "page=",
        help: "cmd.export.page",
        needs: &[],
    },
    Word {
        name: "font=",
        help: "cmd.export.font",
        needs: &[],
    },
];

/// **What `:export-as-preview` writes**: the Markdown
/// preview as a page, the Typst preview's document as a PDF
/// ([`crate::as_preview::Format`]).
const PREVIEW_FORMATS: &[Word] = &[
    Word {
        name: "html",
        help: "cmd.export-as-preview.html",
        needs: &[],
    },
    Word {
        name: "pdf",
        help: "cmd.export-as-preview.pdf",
        needs: &[],
    },
];

/// Dark, light, or the terminal's answer.
///
/// **A theme and an appearance are two questions**, and mixing them in one
/// list would make `:theme` offer 「moxiang、heibai、system、dark、light」 as
/// though they were five of a kind. They are not: one says which set of inks, the
/// other says which way round they go. `:theme` asks the second on its
/// own, and `:theme moxiang dark` still asks both in one line.
const MOODS: &[Word] = &[
    Word {
        name: "system",
        help: "cmd.moods.system",
        needs: &[],
    },
    Word {
        name: "dark",
        help: "cmd.moods.dark",
        needs: &[],
    },
    Word {
        name: "light",
        help: "cmd.moods.light",
        needs: &[],
    },
];

/// The three languages the editor speaks (#494).
const LANGUAGES: &[Word] = &[
    Word {
        name: "zht",
        help: "cmd.languages.zh",
        needs: &[],
    },
    Word {
        name: "zhs",
        help: "cmd.languages.zhs",
        needs: &[],
    },
    Word {
        name: "en",
        help: "cmd.languages.en",
        needs: &[],
    },
];

/// What `:vertical-keys` may be given.
const VERTICAL_KEY_WAYS: &[Word] = &[
    Word {
        name: "logical",
        help: "cmd.vertical-keys.logical",
        needs: &[],
    },
    Word {
        name: "visual",
        help: "cmd.vertical-keys.visual",
        needs: &[],
    },
];

/// How much of a reading is drawn — the same three levels `:render` has.
const RUBY_LEVELS: &[Word] = &[
    Word {
        name: "off",
        help: "cmd.ruby.off",
        needs: &[],
    },
    Word {
        name: "basic",
        help: "cmd.ruby.basic",
        needs: &[],
    },
    Word {
        name: "full",
        help: "cmd.ruby.full",
        needs: &[],
    },
];

/// The dialects `:ruby-format` writes every reading into.
const DIALECTS: &[Word] = &[
    Word {
        name: "html",
        help: "cmd.ruby.format.html",
        needs: &[],
    },
    Word {
        name: "typst",
        help: "cmd.ruby.format.typst",
        needs: &[],
    },
    Word {
        name: "markdown",
        help: "cmd.ruby.format.markdown",
        needs: &[],
    },
];

/// What `:word-mark` may be given: `off` and the four ways.
///
/// Every word the parser takes is listed (底色/字色 too, through
/// `WordMark::parse`): a word the editor accepts and no reader can find is a
/// word only its author has — §5.2.2 fault 7.
const WORD_MARKS: &[Word] = &[
    Word {
        name: "off",
        help: "hint.close",
        needs: &[],
    },
    Word {
        name: "color",
        help: "cmd.word-mark.color",
        needs: &[],
    },
    Word {
        name: "ink",
        help: "cmd.word-mark.ink",
        needs: &[],
    },
    Word {
        name: "tint",
        help: "cmd.word-mark.tint",
        needs: &[],
    },
    Word {
        name: "line",
        help: "cmd.word-mark.line",
        needs: &[],
    },
];

/// What `:wiki-mark` takes — **how** a wiki name is marked in the prose.
///
/// Warning: **These are the only wiki words, because they are the only ones that
/// are values**. `edit`, `panel` and `reload` are things to *do*:
/// `:wiki-edit`, `:wiki-panel`, `:wiki-reload`. `off`, not `hide`, so it reads
/// as one family with `:wiki-panel on|off`.
const WIKI_MARKS: &[Word] = &[
    Word {
        name: "color",
        help: "cmd.wikis.color",
        needs: &[],
    },
    Word {
        name: "line",
        help: "cmd.wikis.line",
        needs: &[],
    },
    Word {
        name: "off",
        help: "cmd.wikis.off",
        needs: &[],
    },
];

const WORD_LEVELS: &[Word] = &[
    Word {
        name: "off",
        help: "cmd.word-levels.off",
        needs: &[],
    },
    Word {
        name: "strict",
        help: "cmd.word-levels.strict",
        needs: &[],
    },
    Word {
        name: "balanced",
        help: "cmd.word-levels.balanced",
        needs: &[],
    },
    Word {
        name: "full",
        help: "cmd.word-levels.full",
        needs: &[],
    },
];

/// The two halves of a 簡繁 conversion — which writing it is now, and which
/// it should become.
const SIDES: &[Word] = &[
    Word {
        name: "s",
        help: "cmd.convert.s",
        needs: &[],
    },
    Word {
        name: "t",
        help: "cmd.convert.t",
        needs: &[],
    },
    Word {
        name: "tw",
        help: "cmd.convert.tw",
        needs: &[],
    },
    Word {
        name: "hk",
        help: "cmd.convert.hk",
        needs: &[],
    },
    Word {
        name: "jp",
        help: "cmd.convert.jp",
        needs: &[],
    },
    Word {
        name: "c",
        help: "cmd.convert.c",
        needs: &[],
    },
    Word {
        name: "g",
        help: "cmd.convert.g",
        needs: &[],
    },
];

/// The side `:convert` starts from.
///
/// `on｜off`, and **the other way** — which the parser has always accepted
/// and no word list ever said (#368). A word the menu cannot show is a word
/// only the code knows about, which is the drift this table exists to stop.
/// `:table-schema write`'s one word.
const WRITE: &[Word] = &[Word {
    name: "write",
    help: "cmd.table.schema.write",
    needs: &[Need::Table],
}];

/// `:view-wrap`'s two words, said for what they do to a paragraph.
const WRAP_WORDS: &[Word] = &[
    Word {
        name: "on",
        help: "cmd.wrap.on",
        needs: &[],
    },
    Word {
        name: "off",
        help: "cmd.wrap.off",
        needs: &[],
    },
];

/// `:yume`'s two words: 中文 at once, or the keyboard handed back.
///
/// Warning: **没有 `abc`。** 它說的是另一根軸——引擎挂着而打的是字母——而那一根由
/// Shift 管（`press_modifier`），和「挂没挂上」是兩件事。一句命令同時動兩根軸的話，
/// `:y abc` 既是「開」又是「別出中文」，說不清它關掉了什麼。兩者解耦，所以 `:yume`
/// 只有 on、off 兩個選項。
const YUME_WORDS: &[Word] = &[
    Word {
        name: "on",
        help: "cmd.yume.on",
        needs: &[],
    },
    Word {
        name: "off",
        help: "cmd.yume.off",
        needs: &[],
    },
];

/// The two words every switch takes — read back by [`switched`].
const SWITCH: &[Word] = &[
    Word {
        name: "on",
        help: "cmd.on-off.on",
        needs: &[],
    },
    Word {
        name: "off",
        help: "hint.close",
        needs: &[],
    },
];

/// `off`, alone: a command that has nothing to turn on.
const OFF: &[Word] = &[Word {
    name: "off",
    help: "hint.close",
    needs: &[],
}];

/// The kinds of mark a scrollbar carries (`:view-scrollbar-marks`), in the
/// order of `ScrollbarMarks::WORDS`.
const SCROLLBAR_MARKS: &[Word] = &[
    Word {
        name: "search",
        help: "cmd.scrollbar-marks.search",
        needs: &[],
    },
    Word {
        name: "listing",
        help: "cmd.scrollbar-marks.listing",
        needs: &[],
    },
    Word {
        name: "selections",
        help: "cmd.scrollbar-marks.selections",
        needs: &[],
    },
    Word {
        name: "changes",
        help: "cmd.scrollbar-marks.changes",
        needs: &[],
    },
    Word {
        name: "problems",
        help: "cmd.scrollbar-marks.problems",
        needs: &[],
    },
];

/// The four margins, tightest first (`:view-margin`).
const MARGINS: &[Word] = &[
    Word {
        name: "never",
        help: "cmd.margins.never",
        needs: &[],
    },
    Word {
        name: "dense",
        help: "cmd.margins.dense",
        needs: &[],
    },
    Word {
        name: "loose",
        help: "cmd.margins.loose",
        needs: &[],
    },
    Word {
        name: "always",
        help: "cmd.margins.always",
        needs: &[],
    },
];

/// `off` 和没別的：`:view-long-line` 的參數不是開關，是一個數目，而 `off` 是那個
/// 數目的「没有上限」那一格（vim 的 `synmaxcol=0`）。
const OFF_ONLY: &[Word] = &[Word {
    name: "off",
    help: "hint.close",
    needs: &[],
}];

/// **`:info` 收的那五個詞**（#426）。界面上的標題是中文，這裏是打得出來的名字。
///
/// The order follows [`crate::sidebar::Info::ALL`], so the menu lists the
/// kinds in the order the panel shows them. (`PageUp`/`PageDown` in the panel
/// scroll by a page; they do not step through the kinds.)
/// `:links` takes one of these.
/// How much a `:check-…` reads: the file in front of you, or the whole book.
const CHECK_SCOPES: &[Word] = &[
    Word {
        name: "file",
        help: "label.check.file",
        needs: &[],
    },
    Word {
        name: "book",
        help: "label.check.book",
        needs: &[],
    },
];

/// Whether a `:check-…` reads the whole book. The parser has already held
/// the word to [`CHECK_SCOPES`] and put in `file` when none was given.
fn book_scope(p: &Parsed) -> bool {
    p.arg(0) == Some("book")
}

/// The table formats a `:paste-table` or `:convert-table` names, the target
/// and then the source: the last word is always the target, so one word is
/// that alone and two are 「from … to …」.
fn table_shapes(
    p: &Parsed,
    command: &'static str,
) -> Result<(crate::table::Shape, Option<crate::table::Shape>), CommandError> {
    let shape = |word: &str| {
        crate::table::Shape::named(word).ok_or(CommandError::Wants {
            command,
            value: word.to_string(),
            wants: Wants::Said("cmd.takes.table-formats"),
        })
    };
    let words: Vec<&str> = p.arg(0).unwrap_or("").split_whitespace().collect();
    match words.as_slice() {
        [] => Err(CommandError::MissingArgument(command)),
        [one] => Ok((shape(one)?, None)),
        [from, to] => {
            let to = shape(to)?;
            Ok((to, Some(shape(from)?)))
        }
        _ => Err(CommandError::Wants {
            command,
            value: p.arg(0).unwrap_or("").to_string(),
            wants: Wants::Said("cmd.takes.table-formats"),
        }),
    }
}

const LINKS_LOOKS: &[Word] = &[
    Word {
        name: "list",
        help: "label.links.list",
        needs: &[],
    },
    Word {
        name: "graph",
        help: "label.links.graph",
        needs: &[],
    },
    Word {
        name: "off",
        help: "label.sidebar-off",
        needs: &[],
    },
];

const INFO_KINDS: &[Word] = &[
    Word {
        name: "character",
        help: "label.panel.dictionary",
        needs: &[],
    },
    Word {
        name: "wiki",
        help: "label.panel.wiki",
        needs: &[],
    },
    Word {
        name: "record",
        help: "label.panel.record",
        needs: &[],
    },
    Word {
        name: "docs",
        help: "label.panel.docs",
        needs: &[],
    },
    Word {
        name: "diagnostics",
        help: "label.panel.problems",
        needs: &[],
    },
    Word {
        name: "change",
        help: "label.panel.change",
        needs: &[],
    },
];

/// Every command, for the completion list.
///
/// This is a second copy of the names in [`parse`], and deliberately so: the
/// parser is a `match` on string literals, which cannot be enumerated. Keeping
/// the list here rather than deriving it means adding a command is two edits —
/// the price of the table being the one place that says what each one is *for*,
/// which is what the user is reading when they cannot remember the name.
pub const COMMANDS: &[Entry] = &[
    // Warning: **名字就叫 `cd`，不叫 `change-current-directory`**。
    // helix 的全名是後者，而這一頭的 `:` 選單按第一個連字符摺家族——
    // `change-current-directory` 於是摺出一個只有一個成員的 `:change- +1`，
    // 旁邊再單列一個 `:cd`，同一條命令佔兩格還都看不懂。長名字進 `find`。
    Entry {
        name: "cd",
        aliases: &["change-current-directory"],
        help: "cmd.commands.cd",
        needs: &[],
        params: &[Param::Path],
        build: Some(|p| Ok(Command::ChangeDir(p.arg(0).map(str::to_string)))),
    },
    Entry {
        name: "pwd",
        aliases: &["show-directory"],
        help: "cmd.commands.pwd",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::ShowDir)),
    },
    Entry {
        name: "vsplit",
        aliases: &["vs"],
        help: "cmd.commands.vsplit",
        needs: &[],
        params: &[Param::Path],
        build: Some(|p| {
            Ok(Command::SplitWindow {
                how: crate::window::Split::Beside,
                file: p.arg(0).map(str::to_string),
            })
        }),
    },
    Entry {
        name: "hsplit",
        aliases: &["hs", "split"],
        help: "cmd.commands.hsplit",
        needs: &[],
        params: &[Param::Path],
        build: Some(|p| {
            Ok(Command::SplitWindow {
                how: crate::window::Split::Below,
                file: p.arg(0).map(str::to_string),
            })
        }),
    },
    Entry {
        name: "vsplit-new",
        aliases: &["vnew", "vne"],
        help: "cmd.commands.vsplit-new",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::NewWindow(crate::window::Split::Beside))),
    },
    Entry {
        name: "hsplit-new",
        aliases: &["hnew"],
        help: "cmd.commands.hsplit-new",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::NewWindow(crate::window::Split::Below))),
    },
    Entry {
        name: "open",
        aliases: &["o", "e", "edit"],
        help: "cmd.commands.open",
        needs: &[],
        params: &[Param::Path],
        build: Some(|p| {
            Ok(match p.arg(0) {
                Some(path) => Command::Open(path.to_string()),
                None => Command::OpenPicker,
            })
        }),
    },
    // A buffer with no name, in this window. A file by its name, whether it
    // is on disk yet or not, is `:open`'s; in a new window, `:hsplit`'s.
    Entry {
        name: "new",
        aliases: &["enew", "ene"],
        help: "cmd.commands.new",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::NewBuffer)),
    },
    Entry {
        name: "write",
        aliases: &["w"],
        help: "cmd.commands.write",
        needs: &[],
        params: &[Param::Path],
        build: Some(|p| {
            // **A path, nothing else** (#368): no word list beside it, so a
            // 中文 name is never read as a word; `all` and `as` are commands
            // of their own.
            // Warning: `:write all` is not a path — and the guard that says so is
            // [`means_the_hyphenated_one`], which every command passes
            // through: otherwise a copy of the manuscript would appear in the
            // working directory under the name `all`, the status line say
            // 「抄了一份到 all」, and every other modified buffer stay unsaved.
            // Naming a file `./all` works.
            Ok(match p.force {
                true => Command::WriteForce(p.arg(0).map(|s| s.to_string())),
                false => Command::Write(p.arg(0).map(|s| s.to_string())),
            })
        }),
    },
    Entry {
        name: "write-all",
        aliases: &["wa"],
        help: "cmd.write.all",
        needs: &[],
        params: &[],
        build: Some(|p| Ok(Command::WriteAll { force: p.force })),
    },
    Entry {
        name: "write-as",
        aliases: &[],
        help: "cmd.write.as",
        needs: &[],
        params: &[Param::Path],
        build: Some(|p| {
            Ok(Command::SaveAs {
                path: p.need(0)?.to_string(),
                force: p.force,
            })
        }),
    },
    Entry {
        name: "file-rename",
        aliases: &["mv"],
        help: "cmd.commands.file-rename",
        needs: &[],
        params: &[Param::Path],
        build: Some(|p| {
            Ok(Command::FileRename {
                path: p.need(0)?.to_string(),
                force: p.force,
            })
        }),
    },
    Entry {
        name: "file-trash",
        aliases: &[],
        help: "cmd.commands.file-trash",
        needs: &[],
        params: &[Param::Path],
        build: Some(|p| Ok(Command::FileTrash(p.arg(0).map(str::to_string)))),
    },
    Entry {
        name: "file-new",
        aliases: &[],
        help: "cmd.commands.file-new",
        needs: &[],
        params: &[Param::Path],
        build: Some(|p| Ok(Command::FileNew(p.need(0)?.to_string()))),
    },
    Entry {
        name: "write-buffer-close",
        aliases: &["wbc"],
        help: "cmd.commands.write-buffer-close",
        needs: &[],
        params: &[Param::Path],
        build: Some(|p| {
            Ok(Command::WriteBufferClose {
                path: p.arg(0).map(|s| s.to_string()),
                force: p.force,
            })
        }),
    },
    Entry {
        name: "recover",
        aliases: &[],
        help: "cmd.commands.recover",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Recover)),
    },
    Entry {
        name: "history",
        aliases: &[],
        help: "cmd.commands.history",
        needs: &[],
        params: &[Param::Path],
        build: Some(|p| {
            Ok(Command::History(
                crate::versions::HistoryMode::Open,
                p.arg(0).map(|s| s.to_string()),
            ))
        }),
    },
    Entry {
        name: "history-diff",
        aliases: &[],
        help: "cmd.commands.history-diff",
        needs: &[],
        params: &[Param::Path],
        build: Some(|p| {
            Ok(Command::History(
                crate::versions::HistoryMode::Diff,
                p.arg(0).map(|s| s.to_string()),
            ))
        }),
    },
    Entry {
        name: "history-changes",
        aliases: &[],
        help: "cmd.commands.history-changes",
        needs: &[],
        params: &[Param::Path],
        build: Some(|p| {
            Ok(Command::History(
                crate::versions::HistoryMode::Changes,
                p.arg(0).map(|s| s.to_string()),
            ))
        }),
    },
    Entry {
        name: "history-label",
        aliases: &[],
        help: "cmd.commands.history-label",
        needs: &[],
        params: &[Param::Free("cmd.arg.label")],
        build: Some(|p| Ok(Command::HistoryLabel(p.need(0)?.to_string()))),
    },
    Entry {
        name: "encoding",
        aliases: &[],
        help: "cmd.commands.encoding",
        needs: &[],
        params: &[Param::Words {
            of: ENCODINGS,
            default: None,
        }],
        build: Some(|p| Ok(Command::Encoding(p.arg(0).map(str::to_string)))),
    },
    Entry {
        name: "reload",
        // helix's short name.
        aliases: &["rl"],
        help: "cmd.commands.reload",
        needs: &[],
        params: &[],
        build: Some(|p| Ok(Command::Reload { force: p.force })),
    },
    Entry {
        name: "reload-all",
        // helix's short name.
        aliases: &["rla"],
        help: "cmd.reload.all",
        needs: &[],
        params: &[],
        build: Some(|p| Ok(Command::ReloadAll { force: p.force })),
    },
    Entry {
        // **一個詞的參數表就是名字的一半**。旁邊就是
        // `:reload-auto`，而「再讀一遍設定」卻是 `:reload config`——同一族兩種
        // 拼法。
        //
        // Warning: 選單的預算不是掛成參數的理由：#369 折疊同族，`reload-config` 折進
        // `:reload` 那一行，頂層一格都不多佔。
        name: "reload-config",
        // helix's name for it.
        aliases: &["config-reload"],
        help: "cmd.reload.config",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::ReloadConfig)),
    },
    Entry {
        name: "config-open",
        aliases: &[],
        help: "cmd.config.open",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::ConfigOpen { workspace: false })),
    },
    Entry {
        name: "log-open",
        aliases: &[],
        help: "cmd.commands.log-open",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::LogOpen)),
    },
    Entry {
        name: "config-open-workspace",
        aliases: &[],
        help: "cmd.config.open-workspace",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::ConfigOpen { workspace: true })),
    },
    Entry {
        name: "reload-auto",
        aliases: &[],
        help: "cmd.reload.auto",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| {
            // The bang answers 「throw this buffer's changes away」, which is
            // not a question `auto` asks — so `:reload-auto!` is a typo,
            // not a setting, and saying so beats obeying half of it.
            match p.force {
                true => Err(CommandError::InvalidArgument {
                    command: "reload-auto",
                    value: "!".to_string(),
                }),
                false => Ok(Command::ReloadAuto(switched(p))),
            }
        }),
    },
    Entry {
        // 只讀 (Feature #213).
        name: "readonly",
        aliases: &["ro"],
        help: "cmd.commands.readonly",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::SetReadonly(switched(p)))),
    },
    Entry {
        name: "goto",
        // Warning: **没有 `:g` 這個別名**。`:20` 本來就跳第 20 行，別名多餘；而 `:g` 在 vim 裏是 `:global`——「對每一條配得上
        // 的行做一件事」——佔着那個名字去做跳行，是這張單子上最容易出事的一種。
        aliases: &[],
        help: "cmd.commands.goto",
        needs: &[],
        params: &[Param::Free("cmd.arg.line")],
        // Warning: **讀不懂的數字不是「没給」**。`:goto abc` 不許答「goto 後面要跟
        // 一個參數」——參數明明給了。
        // [`Parsed::number`] 手裏就有對的那一句（「goto：不認得「abc」」），
        // 丟掉它纔換來一句假話。`:wheel abc` 一直是對的，比一下就看得出來。
        build: Some(|p| p.number(0).map(Command::GotoLine)),
    },
    Entry {
        name: "count",
        aliases: &["wc"],
        help: "cmd.commands.count",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Count)),
    },
    Entry {
        name: "count-progress",
        aliases: &[],
        help: "cmd.count.progress",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Progress)),
    },
    Entry {
        name: "count-target",
        aliases: &[],
        help: "cmd.count.target",
        needs: &[],
        params: &[Param::Free("cmd.arg.count-or-off")],
        build: Some(|p| {
            // A bare `:count-target` is the question, not half a command:
            // somebody who types it wants to know what the target is and how
            // far off it is, and that is what `progress` answers.
            match p.arg(0) {
                None => Ok(Command::Progress),
                Some("off" | "none" | "0") => Ok(Command::Target(None)),
                Some(text) => match text.parse() {
                    Ok(n) => Ok(Command::Target(Some(n))),
                    Err(_) => Err(CommandError::Wants {
                        command: p.name,
                        value: text.to_string(),
                        wants: Wants::Said("cmd.takes.count-or-off"),
                    }),
                },
            }
        }),
    },
    Entry {
        name: "check-usage",
        aliases: &[],
        help: "cmd.check.usage",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::CheckUsage)),
    },
    Entry {
        // **The config file's own check.** In the `check-`
        // family because that is what it is — one more 「look this over and
        // tell me what is wrong」 — and not under `config-`, which would fold
        // a family of one beside `:reload-config`.
        name: "check-config",
        aliases: &[],
        help: "cmd.check.config",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::CheckConfig)),
    },
    Entry {
        name: "check-names",
        aliases: &[],
        help: "cmd.check.names",
        needs: &[],
        params: &[Param::Words {
            of: CHECK_SCOPES,
            default: Some("file"),
        }],
        build: Some(|p| {
            Ok(Command::CheckNames {
                book: book_scope(p),
            })
        }),
    },
    Entry {
        name: "check-spelling",
        aliases: &[],
        help: "cmd.check.spelling",
        needs: &[],
        params: &[Param::Words {
            of: CHECK_SCOPES,
            default: Some("file"),
        }],
        build: Some(|p| {
            Ok(Command::CheckSpelling {
                book: book_scope(p),
            })
        }),
    },
    Entry {
        name: "check-typo",
        aliases: &[],
        help: "cmd.check.typo",
        needs: &[],
        params: &[Param::Words {
            of: CHECK_SCOPES,
            default: Some("file"),
        }],
        build: Some(|p| {
            Ok(Command::CheckTypo {
                book: book_scope(p),
            })
        }),
    },
    Entry {
        // `diagnostics-all`：它和 `:diagnostics`（即時開關）是一件事的兩半，跟那一家
        // 比跟 `check-*` 那一排更近。舊名不留別名。
        name: "diagnostics-all",
        // Warning: **別名會在 `:` 選單上自己佔一行。** `diagnostics` 當過別名，那張
        // 「一眼掃得完」的表當場從 54 漲到 55，一條滾出了窗口（#369）。要讓
        // vim/helix 那個詞找得到，靠 `find` 裏的關鍵詞就夠了，不花一行。
        aliases: &[],
        help: "cmd.check.code",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::CheckCode)),
    },
    Entry {
        name: "check-charset",
        aliases: &[],
        help: "cmd.check.charset",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::CheckCharset)),
    },
    Entry {
        name: "check-merge",
        aliases: &[],
        help: "cmd.check.merge",
        needs: &[],
        params: &[],
        build: Some(|_| {
            // Was `:conflicts` — the subject is a merge, `:check` is the verb
            // (§5.2.3 ④).
            Ok(Command::Conflicts)
        }),
    },
    Entry {
        name: "check-punct",
        aliases: &[],
        help: "cmd.check.punct",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::CheckPunct)),
    },
    Entry {
        name: "convert",
        aliases: &[],
        help: "cmd.commands.convert",
        needs: &[],
        params: &[
            Param::Words {
                of: SIDES,
                default: None,
            },
            Param::Words {
                of: SIDES,
                default: None,
            },
        ],
        build: Some(|p| {
            // 簡繁 (Feature #241). Two sides, and the bang says 「連詞一起換」:
            // the pair names an opencc config (`s tw` is `s2tw`), so what the
            // editor runs is readable from what was typed. With neither, it
            // explains which ways it can go.
            //
            // **`force` 是 `!`，不是第三個參數**：那樣 `execute` 為了讓前提那一路也
            // 認得這個詞，會把行末的 ` force` 無條件削掉，`:open force` 開的就是挑選器。
            let (Some(from), Some(to)) = (p.arg(0), p.arg(1)) else {
                return Ok(Command::Convert(ConvertAsk::Explain));
            };
            match (Side::parse(from), Side::parse(to)) {
                (Some(from), Some(to)) => Ok(Command::Convert(ConvertAsk::Run {
                    from,
                    to,
                    force: p.force,
                })),
                (None, _) => Err(CommandError::InvalidArgument {
                    command: "convert",
                    value: from.to_string(),
                }),
                (_, None) => Err(CommandError::InvalidArgument {
                    command: "convert",
                    value: to.to_string(),
                }),
            }
        }),
    },
    Entry {
        name: "quit",
        aliases: &["q"],
        help: "cmd.commands.quit",
        needs: &[],
        params: &[],
        build: Some(|p| Ok(Command::Quit { force: p.force })),
    },
    Entry {
        name: "quit-window",
        aliases: &["close", "clo"],
        help: "cmd.quit.window",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::QuitWindow)),
    },
    Entry {
        name: "quit-others",
        aliases: &["only", "on"],
        help: "cmd.quit.others",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::QuitOthers)),
    },
    Entry {
        name: "window-width",
        aliases: &[],
        help: "cmd.window.width",
        needs: &[],
        params: &[Param::Free("cmd.arg.cells")],
        build: Some(|p| {
            Ok(Command::WindowSize {
                along: crate::window::Split::Beside,
                size: cells(p)?,
            })
        }),
    },
    Entry {
        // vim's `:resize` is the height; its width is `:vertical resize`,
        // a modifier there is none of here.
        name: "window-height",
        aliases: &["resize", "res"],
        help: "cmd.window.height",
        needs: &[],
        params: &[Param::Free("cmd.arg.cells")],
        build: Some(|p| {
            Ok(Command::WindowSize {
                along: crate::window::Split::Below,
                size: cells(p)?,
            })
        }),
    },
    Entry {
        name: "window-equal",
        aliases: &[],
        help: "cmd.window.equal",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::WindowEqual)),
    },
    Entry {
        name: "window-zoom",
        aliases: &[],
        help: "cmd.window.zoom",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::WindowZoom(switched(p)))),
    },
    Entry {
        name: "quit-all",
        aliases: &["qa"],
        help: "cmd.quit.all",
        needs: &[],
        params: &[],
        build: Some(|p| Ok(Command::QuitAll { force: p.force })),
    },
    // **A quit, so in the quit family**: what `:cquit` does is `:quit-all`
    // with another exit status, and the name says the second half.
    Entry {
        name: "quit-error",
        aliases: &["cquit", "cq"],
        help: "cmd.quit.error",
        needs: &[],
        params: &[Param::Free("cmd.arg.exit-status")],
        build: Some(|p| {
            let code = match p.arg(0) {
                None => 1,
                // An exit status is one byte; a number past it would be
                // cut to another status without a word.
                Some(_) => p.number_in(0, 0, 255)? as u8,
            };
            Ok(Command::QuitError {
                code,
                force: p.force,
            })
        }),
    },
    Entry {
        name: "write-quit",
        aliases: &["wq"],
        help: "cmd.commands.write-quit",
        needs: &[],
        params: &[Param::Path],
        build: Some(|p| {
            Ok(Command::WriteQuit {
                path: p.arg(0).map(|s| s.to_string()),
                force: p.force,
            })
        }),
    },
    // `:xa` beside `:wqa`, as in vim and helix: both save only what changed,
    // the way `:x` does, so the two spellings are one command here too.
    Entry {
        name: "write-quit-all",
        aliases: &["wqa", "xa"],
        help: "cmd.write.quit-all",
        needs: &[],
        params: &[],
        build: Some(|p| Ok(Command::WriteQuitAll { force: p.force })),
    },
    // **`:x` is not `:wq`**. In vi and in helix both, `:x` writes *only when the file changed* — a file opened, read and
    // left alone keeps its timestamp, which is what `make`, rsync and a sync
    // folder go by. `:update` is the same gate without the leaving.
    Entry {
        name: "exit",
        aliases: &["x", "xit"],
        help: "cmd.commands.exit",
        needs: &[],
        params: &[Param::Path],
        build: Some(|p| {
            Ok(Command::Exit {
                path: p.arg(0).map(|s| s.to_string()),
                force: p.force,
            })
        }),
    },
    Entry {
        name: "write-if-changed",
        aliases: &["update", "up"],
        help: "cmd.commands.write-if-changed",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Update)),
    },
    Entry {
        name: "undo",
        aliases: &["u"],
        help: "cmd.commands.undo",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Undo)),
    },
    Entry {
        name: "earlier",
        aliases: &["ear"],
        help: "cmd.commands.earlier",
        needs: &[],
        params: &[Param::Free("cmd.arg.steps-or-time")],
        build: Some(|p| match UndoSpan::parse(p.arg(0)) {
            Some(span) => Ok(Command::Earlier(span)),
            None => Err(CommandError::Wants {
                command: p.name,
                value: p.arg(0).unwrap_or_default().to_string(),
                wants: Wants::Said("cmd.takes.undo-span"),
            }),
        }),
    },
    Entry {
        name: "later",
        aliases: &["lat"],
        help: "cmd.commands.later",
        needs: &[],
        params: &[Param::Free("cmd.arg.steps-or-time")],
        build: Some(|p| match UndoSpan::parse(p.arg(0)) {
            Some(span) => Ok(Command::Later(span)),
            None => Err(CommandError::Wants {
                command: p.name,
                value: p.arg(0).unwrap_or_default().to_string(),
                wants: Wants::Said("cmd.takes.undo-span"),
            }),
        }),
    },
    Entry {
        name: "redo",
        aliases: &["red"],
        help: "cmd.commands.redo",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Redo)),
    },
    Entry {
        name: "word",
        aliases: &["wd"],
        help: "cmd.commands.word",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Word(WordCommand::Report))),
    },
    Entry {
        name: "word-mark",
        aliases: &[],
        help: "cmd.word-topics.mark",
        needs: &[],
        params: &[Param::WordsOr {
            of: WORD_MARKS,
            default: None,
            or: "cmd.arg.word-mark-other",
        }],
        build: Some(|p| {
            // **One choice, `off` among the ways**, not `on|off` beside the
            // ways — two settings in one argument, where `on` would mean
            // 「whichever way it was last」. Every value says what the page will
            // show, as `:wiki-mark` and `:render` do.
            Ok(Command::Word(match p.arg(0) {
                None => WordCommand::MarkReport,
                Some("off") => WordCommand::Unmark,
                Some(how) => match yumete_cjk::WordMark::parse(how) {
                    Some(mark) => WordCommand::Mark(mark),
                    None => {
                        return Err(CommandError::InvalidArgument {
                            command: "word-mark",
                            value: how.to_string(),
                        })
                    }
                },
            }))
        }),
    },
    Entry {
        name: "wiki",
        aliases: &[],
        help: "cmd.commands.wiki",
        needs: &[],
        // Warning: **自由文本，不是一張詞表**：這裏收的是詞條名，而詞條名是這本書自己
        // 的話（「朱宇浩」「洞庭湖」），没有哪張表列得完。
        params: &[Param::Free("cmd.arg.wiki-entry")],
        build: Some(|p| {
            // **不帶名字也開那扇面板，空着查**：`:wiki` 就是
            // 「翻百科」，天天用的是這個。那一份報告挑走了，叫 `:wiki-where`。
            Ok(Command::Wiki(WikiCommand::Find(
                p.arg(0).unwrap_or_default().to_string(),
            )))
        }),
    },
    Entry {
        name: "wiki-edit",
        aliases: &[],
        help: "cmd.wikis.edit",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Wiki(WikiCommand::Edit))),
    },
    Entry {
        name: "wiki-global",
        aliases: &[],
        help: "cmd.wikis.global",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Wiki(WikiCommand::Global))),
    },
    Entry {
        // **一條命令管一個開關**。
        //
        // Warning: **它是個設置，不是往配置檔裏寫那四行。** `[keys.normal]` 裏寫得出同一
        // 件事（手冊那一節有那四行），可寫進去的是**鍵**：以後出廠值改了，那四行
        // 還壓着（§5.113）。
        // **也不是第三套鍵位**：一套預設是整張表、要一直跟着 helix 上游走，而這是一張
        // 差異清單。`yank-on-delete` 是集合裏的第一項。
        name: "keymap-yumete-flavor",
        aliases: &[],
        help: "cmd.keymap-yumete-flavor",
        needs: &[],
        params: &[Param::Words {
            of: FLAVOR_LEVELS,
            default: None,
        }],
        build: Some(|p| {
            Ok(Command::KeymapYumeteFlavor(
                p.arg(0).and_then(yumete_cjk::FlavorLevel::parse),
            ))
        }),
    },
    Entry {
        name: "links",
        aliases: &[],
        help: "cmd.commands.links",
        needs: &[],
        params: &[Param::Words {
            of: LINKS_LOOKS,
            default: None,
        }],
        build: Some(|p| {
            Ok(Command::Links(match p.arg(0) {
                None => LinksCommand::Show(None),
                Some("list") => LinksCommand::Show(Some(crate::links::Look::List)),
                Some("graph") => LinksCommand::Show(Some(crate::links::Look::Graph)),
                Some("off") => LinksCommand::Off,
                Some(other) => {
                    return Err(CommandError::InvalidArgument {
                        command: "links",
                        value: other.to_string(),
                    })
                }
            }))
        }),
    },
    Entry {
        name: "links-export",
        aliases: &[],
        help: "cmd.commands.links-export",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Links(LinksCommand::Export))),
    },
    Entry {
        name: "links-reindex",
        aliases: &[],
        help: "cmd.commands.links-reindex",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Links(LinksCommand::Reindex))),
    },
    Entry {
        name: "wiki-mark",
        aliases: &[],
        help: "cmd.commands.wiki-mark",
        needs: &[],
        params: &[Param::Words {
            of: WIKI_MARKS,
            default: None,
        }],
        build: Some(|p| {
            Ok(Command::Wiki(WikiCommand::Mark(match p.arg(0) {
                None => None,
                Some("line") => Some(crate::wiki::Mark::Line),
                Some("off") => Some(crate::wiki::Mark::Off),
                _ => Some(crate::wiki::Mark::Color),
            })))
        }),
    },
    Entry {
        name: "wiki-where",
        aliases: &[],
        help: "cmd.commands.wiki-where",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Wiki(WikiCommand::Report))),
    },
    Entry {
        name: "wiki-reload",
        aliases: &[],
        help: "cmd.wikis.reload",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Wiki(WikiCommand::Reload))),
    },
    Entry {
        // **三條命令，不是三個參數**。`:word-list edit` 開本書那一份、
        // `:word-list global` 開全域那一份的話——兩件事**只差哪一個檔**，可一個用
        // 動詞起名、一個用範圍起名，誰都猜不到另一個：知道 `edit` 的人猜不出
        // `global`，反過來也一樣。
        //
        // 隔壁那一家本來就是這個形狀（`:word-discover` / `-cd` / `-gd`），而
        // `:` 選單按連字號前綴併行（今天是 `:word (wd) +7`），所以多三條不多佔
        // 一行。光禿禿的 `:word-list` 照舊答「此刻用的是哪一份」，同光禿禿的
        // `:word-discover` 是「這一篇」。
        name: "word-list",
        aliases: &[],
        help: "cmd.word-topics.list",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Word(WordCommand::List))),
    },
    Entry {
        name: "word-list-local",
        aliases: &[],
        help: "cmd.word-lists.local",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Word(WordCommand::Edit))),
    },
    Entry {
        name: "word-list-global",
        aliases: &[],
        help: "cmd.word-lists.global",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Word(WordCommand::Global))),
    },
    Entry {
        name: "word-list-reload",
        aliases: &[],
        help: "cmd.word-lists.reload",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Word(WordCommand::Reload))),
    },
    Entry {
        name: "word-level",
        aliases: &[],
        help: "cmd.word-topics.level",
        needs: &[],
        params: &[Param::Words {
            of: WORD_LEVELS,
            default: None,
        }],
        build: Some(|p| {
            Ok(Command::Word(WordCommand::Level(match p.arg(0) {
                None => None,
                Some(name) => match yumete_cjk::WordLevel::parse(name) {
                    Some(level) => Some(level),
                    None => {
                        return Err(CommandError::InvalidArgument {
                            command: "word-level",
                            value: name.to_string(),
                        })
                    }
                },
            })))
        }),
    },
    Entry {
        name: "word-discover",
        aliases: &[],
        help: "cmd.word-topics.discover",
        needs: &[],
        params: &[],
        build: Some(|_| {
            Ok(Command::Word(WordCommand::Discover(
                crate::search_panel::Where::Buffer,
            )))
        }),
    },
    Entry {
        name: "word-discover-working",
        aliases: &[],
        help: "cmd.word-topics.discover-working",
        needs: &[],
        params: &[],
        build: Some(|_| {
            Ok(Command::Word(WordCommand::Discover(
                crate::search_panel::Where::Working,
            )))
        }),
    },
    Entry {
        name: "word-discover-project",
        aliases: &[],
        help: "cmd.word-topics.discover-project",
        needs: &[],
        params: &[],
        build: Some(|_| {
            Ok(Command::Word(WordCommand::Discover(
                crate::search_panel::Where::Project,
            )))
        }),
    },
    Entry {
        name: "word-habit",
        aliases: &[],
        help: "cmd.word-topics.habit",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Word(WordCommand::Habit))),
    },
    // **兩個方向各自一條命令，`:layout` 整條没了**。
    //
    // 有了 `:vertical-keys`，`vertical` 就是它的唯一前綴——一個想把頁轉過來而打
    // `:vertical` 的人，按下去是把 `hjkl` 那個設置互換了，頁没轉而手下四個鍵全變了
    // 意思。把兩個方向定成命令，就是把那個詞佔住。
    //
    // Warning: **是替換，不是加別名。** 倉裏那條規矩寫着舊拼法刪掉不留別名，而手冊那一節自己說「keeping two spellings would
    // mean this philosophy was only talk」。互換那一條也一併刪了——没有人想「互
    // 換」，想的是「轉成竪排」。
    // **One switch**: `on` vertical, `off` across, alone it turns round.
    Entry {
        name: "vertical",
        aliases: &[],
        help: "cmd.commands.vertical",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| {
            Ok(match switched(p) {
                Switch::To(true) => Command::SetLayout(Some(Layout::Vertical)),
                Switch::To(false) => Command::SetLayout(Some(Layout::Horizontal)),
                Switch::Flip => Command::SetLayout(None),
            })
        }),
    },
    Entry {
        name: "vertical-keys",
        aliases: &["vk"],
        help: "cmd.commands.vertical-keys",
        needs: &[],
        params: &[Param::WordsOr {
            of: VERTICAL_KEY_WAYS,
            default: None,
            or: "cmd.arg.vertical-keys-other",
        }],
        build: Some(|p| match p.arg(0) {
            None => Ok(Command::SetVerticalKeys(None)),
            Some(word) => yumete_cjk::VerticalKeys::parse(word)
                .map(|w| Command::SetVerticalKeys(Some(w)))
                .ok_or_else(|| CommandError::InvalidArgument {
                    command: "vertical-keys",
                    value: word.to_string(),
                }),
        }),
    },
    Entry {
        name: "theme",
        aliases: &[],
        help: "cmd.commands.theme",
        needs: &[],
        params: &[Param::WordsOr {
            of: THEMES,
            default: None,
            or: "cmd.arg.theme",
        }],
        build: Some(|p| {
            // 「墨香」 and `moxiang` are the same word. Which names exist is the
            // front end's business — it is the one holding the colours — so an
            // unknown one is answered there, in a sentence, rather than refused
            // here.
            //
            // Warning: **The mood is not here** (#449): `:theme light` and
            // `:theme moxiang dark` would make 「主題」 mean two things on one
            // line, the inks and which way round they go. The mood is
            // `:theme-mode`'s, and this command names a theme and nothing else.
            Ok(Command::Theme {
                name: p.arg(0).map(|w| w.to_string()),
                mood: None,
            })
        }),
    },
    Entry {
        name: "theme-mode",
        aliases: &[],
        help: "cmd.commands.theme-mode",
        needs: &[],
        params: &[Param::Words {
            of: MOODS,
            default: None,
        }],
        build: Some(|p| {
            let mood = match p.arg(0) {
                Some("system") => Some(Mood::System),
                Some("dark") => Some(Mood::Dark),
                Some("light") => Some(Mood::Light),
                // Bare, it is the question — the front end says which is on.
                _ => None,
            };
            Ok(Command::Theme { name: None, mood })
        }),
    },
    Entry {
        // **Not an alias of anything** (#494). `:run` is the *programming*
        // language's formatter; this is the language the editor speaks, which
        // is the one a reader who cannot read the current one needs to reach —
        // and `yumete --lang=en` is the same answer for a reader who cannot
        // reach the command line either.
        name: "language",
        aliases: &["lang"],
        help: "cmd.commands.language",
        needs: &[],
        // `zht`, `zhs`, `en` are the names shown; `zh`, `tc`,
        // `sc` and the other spellings `Language::parse` knows still work.
        params: &[Param::WordsOr {
            of: LANGUAGES,
            default: None,
            or: "cmd.arg.language",
        }],
        build: Some(|p| {
            // Bare, it is the question — the status line says which is on.
            match p.arg(0) {
                None => Ok(Command::SayIn(None)),
                Some(word) => match crate::messages::Language::parse(word) {
                    Some(language) => Ok(Command::SayIn(Some(language))),
                    None => Err(CommandError::InvalidArgument {
                        command: "language",
                        value: word.to_string(),
                    }),
                },
            }
        }),
    },
    Entry {
        // **`:version` 的重點不是版本號，是「東西都在哪」**：配置文件在哪裏。人裝完
        // 軟件第一個問題就是「我該去改哪個文件」，而 `:reload-config` 重讀，可不說路徑。
        name: "version",
        aliases: &["ver"],
        help: "cmd.commands.version",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Version)),
    },
    Entry {
        name: "keymap",
        aliases: &[],
        help: "cmd.commands.keymap",
        needs: &[],
        params: &[Param::Words {
            of: KEYMAPS,
            default: None,
        }],
        build: Some(|p| {
            Ok(Command::SetKeymap(
                p.arg(0).and_then(yumete_cjk::KeyPreset::parse),
            ))
        }),
    },
    Entry {
        // **A name of its own, not a third word in `:keymap`**: a command, not
        // an option. `helix` and `vim` are what a
        // keymap *is*; listing what a key may be bound to is a different verb,
        // and a word that answers a different question is half a command name
        // sitting in someone else's parameter list — the same reason
        // `reload-config` is a command of its own.
        name: "keymap-actions",
        aliases: &[],
        help: "cmd.keymap.actions",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::ListActions)),
    },
    Entry {
        // **這個名字說的是「這份檔案是什麼」**，即時顯示那一條叫 `:instant-info`（見
        // 下面那一條）。
        name: "info",
        aliases: &[],
        help: "cmd.commands.file-info",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::FileInfo)),
    },
    Entry {
        // helix's name, and its short form: neither is vim's.
        name: "character-info",
        aliases: &["char"],
        help: "cmd.commands.character-info",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::CharacterInfo)),
    },
    Entry {
        // **「什麽時候問」與「畫在哪」分開**：即時顯示是一個命令開關，不是快捷鍵。畫在
        // 哪是 `空格 k`/`空格 K` 與 `PageUp`/`PageDown`。
        //
        // Warning: **叫 `:instant-info`，不叫 `:info`**：`:info docs` 讀起來像查看這份
        // 文檔的信息（位置、大小、編輯時間、關聯的 LSP）。這條命令管的是**什麼時候
        // 問**，「及時」兩個字要在名字裏。
        name: "instant-info",
        aliases: &[],
        help: "cmd.commands.info",
        needs: &[],
        params: &[Param::Words {
            of: INFO_KINDS,
            default: None,
        }],
        build: Some(|p| {
            Ok(Command::Info(
                p.arg(0).and_then(crate::sidebar::Info::parse),
            ))
        }),
    },
    Entry {
        name: "rulers",
        aliases: &[],
        help: "cmd.commands.rulers",
        needs: &[],
        params: &[Param::Free("cmd.arg.columns-or-off")],
        build: Some(|p| {
            Ok(Command::Rulers(match p.arg(0) {
                // **光禿禿的 `:rulers` ＝ 80 和 100**：Python 的文檔字串一道，
                // 代碼一道，本來就是兩條。
                None => vec![80, 100],
                Some("off" | "none" | "0") => Vec::new(),
                // Warning: `Param::Free` 交回來的是**剩下的一整串**，不是一個
                // 一個詞——`:rulers 80 100 120` 到這裏是 `"80 100 120"`。
                //
                // Each column 1 to 400, the range `[editor] rulers` holds a
                // column to: a number the config would refuse is refused here too.
                Some(rest) => rest
                    .split_whitespace()
                    .map(|word| match word.parse::<usize>() {
                        Ok(n) if (1..=RULER_MOST).contains(&n) => Ok(n),
                        _ => Err(CommandError::Wants {
                            command: "rulers",
                            value: word.to_string(),
                            wants: Wants::Said("cmd.takes.rulers"),
                        }),
                    })
                    .collect::<Result<Vec<usize>, _>>()?,
            }))
        }),
    },
    Entry {
        name: "theme-fill",
        aliases: &[],
        help: "cmd.commands.theme-fill",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::ThemeFill(switched(p)))),
    },
    Entry {
        name: "shot",
        aliases: &[],
        help: "cmd.commands.shot",
        needs: &[],
        params: &[
            Param::Words {
                of: SHOT,
                default: None,
            },
            Param::Path,
        ],
        build: Some(|p| {
            let named = p.arg(1).map(|path| path.to_string());
            let file = |how| Shot::File { how, path: named };
            let shot = match p.arg(0) {
                // **Bare `:shot` is the screen.** 「截圖」 means a picture you
                // can paste; the drawn page is the specialist and says so.
                None => Shot::Screen,
                // A name after `screen` is refused rather than dropped: the
                // clipboard has nowhere to put one, and a path that quietly
                // did nothing would be worse than a sentence saying so.
                Some("screen") => match p.arg(1) {
                    None => Shot::Screen,
                    Some(path) => {
                        return Err(CommandError::TakesNoArgument {
                            command: "shot screen",
                            value: path.to_string(),
                        })
                    }
                },
                Some("png") => file(ShotFormat::Png),
                Some("html") => file(ShotFormat::Html),
                _ => file(ShotFormat::Text),
            };
            Ok(Command::Screenshot {
                shot,
                force: p.force,
            })
        }),
    },
    Entry {
        name: "yume",
        // Warning: **`y` 是明寫的，不是前綴猜出來的**。`:yuhao` 一加
        // 進來，`y` 就同時是兩條命令的前綴，而 `:y` 是這一條——明寫的別名
        // 壓過前綴規則（見 `names_something`）。
        //
        // Warning: **`:yu` 不通**：兩邊都沾。`:y` 和 `:yum`
        // 都通，`:yuhao` 自己最短是 `:yuh`。只明寫 `y` 不明寫 `yu`，是因為選單
        // 會把明寫的別名**全列出來**，`(y yu)` 比 `(y)` 吵而換不到什麼。
        aliases: &["y"],
        help: "cmd.commands.yume",
        needs: &[],
        params: &[Param::Words {
            of: YUME_WORDS,
            default: None,
        }],
        // **A switch**: `on` goes straight to 中文, `off` hands
        // the keyboard back, and bare turns it round as `Space z z` does;
        // 中文 or ABC is the lone Shift's.
        build: Some(|p| Ok(Command::Yume(switched(p)))),
    },
    Entry {
        name: "yume-where",
        aliases: &[],
        help: "cmd.yume.where",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::YumeWhere)),
    },
    Entry {
        name: "yume-words",
        aliases: &[],
        help: "cmd.yume.words",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::YumeWords)),
    },
    Entry {
        name: "yume-which",
        aliases: &[],
        help: "cmd.yume.which",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::YumeStatus)),
    },
    Entry {
        name: "yume-scheme",
        // `yume-s` by name: by prefix it begins `yume-single-char` too, and
        // `:yume-s l` is the whole of starting to type.
        aliases: &["yume-s"],
        help: "cmd.yume.scheme",
        needs: &[],
        params: &[Param::Schemes],
        build: Some(|p| {
            // No name is 「the one the config asked for」 — `:yume-scheme s`
            // is the whole of starting to type.
            Ok(Command::SetScheme(p.arg(0).unwrap_or("").to_string()))
        }),
    },
    Entry {
        name: "yume-annotation",
        aliases: &[],
        help: "cmd.yume.annotation",
        needs: &[Need::Scheme],
        // 草稿: the placeholder.
        params: &[Param::WordsOr {
            of: ANNOTATIONS,
            default: None,
            or: "cmd.arg.mode-name",
        }],
        build: Some(|p| Ok(Command::YumeAnnotation(p.arg(0).map(str::to_string)))),
    },
    Entry {
        name: "yume-commit",
        aliases: &[],
        help: "cmd.yume.commit",
        needs: &[Need::Scheme],
        params: &[Param::WordsOr {
            of: COMMITS,
            default: None,
            or: "cmd.arg.auto",
        }],
        build: Some(|p| {
            // On its own it is the question — which of the three is answering.
            // `auto` is 唯一 under the name people use for it — declared, so
            // the menu can show it, rather than known only to the parser.
            Ok(Command::YumeCommit(match p.arg(0) {
                None => None,
                Some("auto") => Some("unique".to_string()),
                Some(name) if COMMITS.iter().any(|w| w.name == name) => Some(name.to_string()),
                Some(other) => {
                    return Err(CommandError::InvalidArgument {
                        command: "yume-commit",
                        value: other.to_string(),
                    })
                }
            }))
        }),
    },
    Entry {
        name: "yume-charset",
        aliases: &[],
        help: "cmd.yume.charset",
        needs: &[],
        params: &[Param::Words {
            of: CHARSETS,
            default: None,
        }],
        build: Some(|p| Ok(Command::YumeCharset(p.arg(0).map(str::to_string)))),
    },
    Entry {
        name: "yume-single-char",
        aliases: &[],
        help: "cmd.yume.single-char",
        needs: &[],
        params: &[Param::Words {
            of: SINGLE_CHARS,
            default: None,
        }],
        build: Some(|p| Ok(Command::YumeSingleChar(p.arg(0).map(str::to_string)))),
    },
    Entry {
        name: "yume-charset-sort",
        aliases: &[],
        help: "cmd.yume.charset-sort",
        needs: &[],
        params: &[Param::Words {
            of: CHARSET_SORTS,
            default: None,
        }],
        build: Some(|p| Ok(Command::YumeCharsetSort(p.arg(0).map(str::to_string)))),
    },
    Entry {
        name: "yume-lanes",
        aliases: &[],
        help: "cmd.yume.lanes",
        needs: &[],
        params: &[Param::Words {
            of: LANES,
            default: None,
        }],
        build: Some(|p| Ok(Command::YumeLanes(p.arg(0).map(str::to_string)))),
    },
    Entry {
        name: "yume-panel",
        aliases: &[],
        help: "cmd.yume.panel",
        // Warning: **沒有 `needs:`**。掛着 `Need::Scheme` 的話，沒載碼表的時候這一條答
        // 「還不行，需要：載入碼表」——而它不要碼表：候選擺在哪是會話上的一格，碼表在不在都有，而 `[panel] display` 開機就撥了
        // 它。加 `!` 更糟，那是為了挪一條候選欄去載一張碼表。
        //
        // 同一條理由放了 `:yume-inline-preedit` 與 `:yume-menu-size`。還掛着的
        // 三個（`annotation`/`commit`/`autocompletion`）動的是引擎那一頭。
        needs: &[],
        params: &[Param::Words {
            of: PANELS,
            default: None,
        }],
        build: Some(|p| {
            // Likewise a question on its own — and one word for both halves of
            // it, because「面板」is what a reader calls the thing whether it is
            // drawn or not.
            Ok(Command::YumePanel(p.arg(0).map(|w| w.to_string())))
        }),
    },
    Entry {
        name: "yume-inline-preedit",
        aliases: &[],
        help: "cmd.yume.inline-preedit",
        needs: &[],
        params: &[Param::Words {
            of: PREEDITS,
            default: None,
        }],
        build: Some(|p| Ok(Command::YumeInlinePreedit(p.arg(0).map(|w| w.to_string())))),
    },
    Entry {
        name: "yume-menu-size",
        aliases: &[],
        help: "cmd.yume.menu-size",
        needs: &[],
        params: &[Param::Free("cmd.arg.one-to-nine")],
        build: Some(|p| {
            // On its own it is the question, like `:yume-panel`.
            if p.arg(0).is_none() {
                return Ok(Command::YumeMenuSize(None));
            }
            // **The panel's own limit, not an opinion about taste.** The
            // selection keys are `1`–`9`, so a tenth candidate on the page
            // would have no key to pick it with.
            p.number_in(0, 1, 9).map(|n| Command::YumeMenuSize(Some(n)))
        }),
    },
    Entry {
        name: "yume-autocompletion",
        aliases: &[],
        help: "cmd.yume.autocompletion",
        needs: &[Need::Scheme],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::YumeAutocompletion(switched(p)))),
    },
    Entry {
        name: "yume-installed",
        aliases: &[],
        help: "cmd.yume.installed",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::InstalledScheme)),
    },
    Entry {
        name: "yume-builtin",
        aliases: &[],
        help: "cmd.yume.builtin",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::BuiltinScheme)),
    },
    Entry {
        name: "yume-table",
        aliases: &[],
        help: "cmd.yume.table",
        needs: &[],
        params: &[Param::Path],
        build: Some(|p| Ok(Command::UserTable(p.need(0)?.to_string()))),
    },
    // vim's `:setlocal` words, for this buffer — which is where `:settings`
    // puts them too; bare, it says what they are.
    Entry {
        name: "settings-buffer",
        aliases: &["setlocal", "setl"],
        help: "cmd.commands.settings-buffer",
        needs: &[],
        params: &[Param::Free("cmd.arg.options")],
        build: Some(|p| {
            let options = format!("{} {}", p.arg(0).unwrap_or(""), p.rest)
                .trim()
                .to_string();
            Ok(Command::VimSet(match options.is_empty() {
                true => "ft? ts? sw? et? tw?".to_string(),
                false => options,
            }))
        }),
    },
    Entry {
        name: "syntax",
        aliases: &["syn", "setf", "setfiletype", "set-language"],
        help: "cmd.commands.syntax",
        needs: &[],
        params: &[Param::WordsOr {
            of: SYNTAXES,
            default: None,
            or: "cmd.arg.syntax",
        }],
        build: Some(|p| Ok(Command::SetSyntax(p.arg(0).map(|w| w.to_string())))),
    },
    Entry {
        name: "pipe",
        aliases: &[],
        help: "cmd.commands.pipe",
        needs: &[],
        params: &[Param::Free("cmd.arg.command")],
        build: Some(|p| match p.arg(0) {
            None => Err(CommandError::MissingArgument("pipe")),
            Some(line) => Ok(Command::Pipe(line.to_string())),
        }),
    },
    Entry {
        name: "run-shell-in-buffer",
        aliases: &["sh", "run-shell-command"],
        help: "cmd.commands.run-shell-in-buffer",
        needs: &[],
        params: &[Param::Free("cmd.arg.command")],
        build: Some(|p| match p.arg(0) {
            None => Err(CommandError::MissingArgument("run-shell-in-buffer")),
            Some(line) => Ok(Command::Shell {
                line: line.to_string(),
                interactive: false,
            }),
        }),
    },
    Entry {
        name: "!command",
        aliases: &[],
        help: "cmd.commands.shell",
        needs: &[],
        params: &[],
        build: None,
    },
    Entry {
        // **和 `[editor] which_wrap` 是同一格**，命令只是不開配置檔也改得動它。
        // 說明借設置那一條的（同一句話，没有第二種說法）。
        name: "which-wrap",
        aliases: &[],
        help: "settings.editor.which-wrap.hint",
        needs: &[],
        params: &[Param::Free("cmd.arg.letters")],
        build: Some(|p| Ok(Command::WhichWrap(p.arg(0).map(str::to_string)))),
    },
    Entry {
        name: "line-numbers",
        aliases: &["ln"],
        help: "cmd.view.line-numbers",
        needs: &[],
        params: &[Param::Words {
            of: LINE_NUMBER_WORDS,
            default: None,
        }],
        build: Some(|p| {
            Ok(Command::LineNumbers(match p.arg(0) {
                None => None,
                Some(word) => Some(crate::editor::LineNumbers::parse(word).ok_or_else(|| {
                    CommandError::InvalidArgument {
                        command: "line-numbers",
                        value: word.to_string(),
                    }
                })?),
            }))
        }),
    },
    Entry {
        name: "view-wrap",
        aliases: &[],
        help: "cmd.view.wrap",
        needs: &[],
        // A switch; the width is `:view-wrap-width`'s.
        params: &[Param::Words {
            of: WRAP_WORDS,
            default: None,
        }],
        build: Some(|p| Ok(Command::SetSoftWrap(switched(p)))),
    },
    Entry {
        name: "view-wrap-width",
        aliases: &[],
        help: "cmd.view.wrap-width",
        needs: &[],
        params: &[Param::WordsOr {
            of: WRAP_WIDTH,
            default: None,
            or: "cmd.arg.width",
        }],
        build: Some(|p| match p.arg(0) {
            None => Ok(Command::SetMeasure(None)),
            Some("0") => Ok(Command::SetMeasure(Some(None))),
            Some(_) => Ok(Command::SetMeasure(Some(Some(p.number(0)?)))),
        }),
    },
    Entry {
        // Beside the width it centres. British spelling, as every other
        // word yumete owns (`colour`, `centred`); `center` is only in the
        // names helix gives its own commands.
        name: "view-centre",
        aliases: &[],
        help: "cmd.view.centre",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::SetCentre(switched(p)))),
    },
    Entry {
        // **The page alone**, as the zen modes of VS Code, Sublime and
        // JetBrains have it. Focus and typewriter stay switches of their
        // own: a writer may want either without the other.
        name: "view-zen",
        aliases: &[],
        help: "cmd.view.zen",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::SetZen(switched(p)))),
    },
    Entry {
        // vim and helix have no scrollbar, so no name of theirs to take;
        // the family is the view one, beside the other switches of the page.
        name: "view-scrollbar",
        aliases: &[],
        help: "cmd.view.scrollbar",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::SetScrollbar(switched(p)))),
    },
    Entry {
        // helix and vim have no such row of their own to name it after;
        // the family is the view one, beside the other things a window
        // keeps a row or a column for.
        name: "view-heading-path",
        aliases: &[],
        help: "cmd.view.heading-path",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::SetHeadingPath(switched(p)))),
    },
    Entry {
        // One kind at a time, as `:view-scrollbar` turns the bar: the
        // kind, then the switch, so a session or a key can say each
        // exactly; bare, the status line says which are on.
        name: "view-scrollbar-marks",
        aliases: &[],
        help: "cmd.view.scrollbar-marks",
        needs: &[],
        params: &[
            Param::Words {
                of: SCROLLBAR_MARKS,
                default: None,
            },
            Param::Words {
                of: SWITCH,
                default: None,
            },
        ],
        build: Some(|p| {
            Ok(Command::SetScrollbarMarks(p.arg(0).map(|kind| {
                let on = match p.arg(1) {
                    None => Switch::Flip,
                    Some(word) => Switch::To(word == "on"),
                };
                (kind.to_string(), on)
            })))
        }),
    },
    Entry {
        // `height`, not `vertical`: the horizontal one is a width, this one a
        // height.
        name: "view-wrap-height",
        aliases: &[],
        help: "cmd.view.wrap-height",
        needs: &[],
        params: &[Param::WordsOr {
            of: WRAP_HEIGHT,
            default: None,
            or: "cmd.arg.characters",
        }],
        build: Some(|p| match p.arg(0) {
            None => Ok(Command::SetZongMeasure(None)),
            Some("0") => Ok(Command::SetZongMeasure(Some(None))),
            Some(_) => Ok(Command::SetZongMeasure(Some(Some(p.number(0)?)))),
        }),
    },
    Entry {
        name: "view-margin",
        aliases: &[],
        help: "cmd.view.margin",
        needs: &[],
        params: &[Param::Words {
            of: MARGINS,
            default: None,
        }],
        build: Some(|p| {
            Ok(Command::SetMargin(
                p.arg(0).and_then(yumete_cjk::Margin::parse),
            ))
        }),
    },
    // **Two commands, a count each** (renamed from `:view-bands`):
    // one per layout, so two pages stacked in 縱書 do not bring two side by
    // side in 橫排. A count, not a switch: only 1–4, no `on`/`off`, which had
    // no meaning on a page already cut in three. Neither needs its layout to
    // be the one in use; the number waits until it is.
    Entry {
        name: "view-pages-horizontal",
        aliases: &[],
        help: "cmd.view.pages-horizontal",
        needs: &[],
        params: &[Param::Free("cmd.arg.one-to-four")],
        build: Some(|p| match p.arg(0) {
            None => Ok(Command::SetPagesHorizontal(None)),
            Some(_) => Ok(Command::SetPagesHorizontal(Some(p.number_in(0, 1, 4)?))),
        }),
    },
    Entry {
        name: "view-pages-vertical",
        aliases: &[],
        help: "cmd.view.pages-vertical",
        needs: &[],
        params: &[Param::Free("cmd.arg.one-to-four")],
        build: Some(|p| match p.arg(0) {
            None => Ok(Command::SetPagesVertical(None)),
            Some(_) => Ok(Command::SetPagesVertical(Some(p.number_in(0, 1, 4)?))),
        }),
    },
    Entry {
        name: "view-sentence",
        aliases: &[],
        help: "cmd.view.sentence",
        needs: &[Need::Vertical],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::SetSentences(switched(p)))),
    },
    Entry {
        name: "view-hanging",
        aliases: &[],
        help: "cmd.view.hanging",
        needs: &[Need::Vertical, Need::Margin],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::SetHanging(switched(p)))),
    },
    Entry {
        // There is only one thing of the numbers to fill, so it is the command.
        name: "view-numbers-fill",
        aliases: &[],
        help: "cmd.numbers.fill",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::SetNumberFill(switched(p)))),
    },
    Entry {
        name: "view-diagnostics",
        aliases: &[],
        help: "cmd.view.diagnostics",
        needs: &[],
        params: &[Param::Words {
            of: EOL_LEVELS,
            default: None,
        }],
        build: Some(|p| Ok(Command::SetEolDiagnostics(p.arg(0).map(str::to_string)))),
    },
    Entry {
        // 跟 `:view-numbers-fill` 排在一起：兩個說的都是行號那一帶（#55）。
        // 名字裏没有 git——那一格將來也會說「跟磁碟上那一份比」（#298 第二步），
        // 而那時要換的是**來源**，不是這個開關。
        name: "view-diff",
        aliases: &[],
        help: "cmd.view.diff",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::SetDiffGutter(switched(p)))),
    },
    Entry {
        // Beside `:view-diff`: both say what git knows about the lines.
        name: "view-blame",
        aliases: &[],
        help: "cmd.view.blame",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::SetBlame(switched(p)))),
    },
    Entry {
        name: "view-typewriter",
        aliases: &[],
        help: "cmd.view.typewriter",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::SetTypewriter(switched(p)))),
    },
    Entry {
        name: "view-focus",
        aliases: &[],
        help: "cmd.view.focus",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::SetFocus(switched(p)))),
    },
    Entry {
        name: "view-meter",
        aliases: &[],
        help: "cmd.view.meter",
        needs: &[Need::Margin],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::SetMeter(switched(p)))),
    },
    Entry {
        // Not `:note`, which reads as footnotes (§5.2.3 ④).
        name: "view-punct",
        aliases: &[],
        help: "cmd.view.punct",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::SetNote(switched(p)))),
    },
    Entry {
        name: "view-code",
        aliases: &[],
        help: "cmd.view.code",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::SetCode(switched(p)))),
    },
    Entry {
        name: "view-line-breaks",
        aliases: &[],
        help: "cmd.view.line-breaks",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::SetLineBreaks(switched(p)))),
    },
    Entry {
        // **一行長過多少列就不上色**。vim 的 `synmaxcol`，同數
        // （3000），只是這裏管得寬一點——標記、語法、分詞三筆賬一起摔，所以名字
        // 說的是「長的行」而不是「語法」。裸的報告現在多少，同 `:view-hud`。
        name: "view-long-line",
        aliases: &[],
        help: "cmd.view.long-line",
        needs: &[],
        params: &[Param::WordsOr {
            of: OFF_ONLY,
            default: None,
            // 數的是**字**，不是列：量一行有多少列要逐字量寬度，
            // 而那正是這道閘要省的開銷。見 `Editor::LONG_LINE`。
            or: "cmd.arg.characters",
        }],
        build: Some(|p| {
            Ok(Command::SetLongLine(match p.arg(0) {
                None => None,
                Some("off") | Some("0") => Some(None),
                Some(_) => Some(Some(p.number(0)?)),
            }))
        }),
    },
    Entry {
        // The bare word reports, the same shape `:render` has: with three
        // levels, 「which one am I on」 is a better use of the word than a
        // fourth spelling of the middle one.
        name: "view-hud",
        aliases: &[],
        help: "cmd.view.hud",
        needs: &[],
        params: &[Param::Words {
            of: HUD,
            default: None,
        }],
        build: Some(|p| {
            Ok(match p.arg(0) {
                None => Command::ReportHud,
                Some("off") => Command::SetHud(crate::editor::Hud::Off),
                Some("basic") => Command::SetHud(crate::editor::Hud::Basic),
                _ => Command::SetHud(crate::editor::Hud::Full),
            })
        }),
    },
    Entry {
        name: "preview",
        aliases: &[],
        help: "cmd.view.preview",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::Preview(switched(p)))),
    },
    Entry {
        name: "preview-window",
        aliases: &[],
        help: "cmd.view.preview-window",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::PreviewWindow(switched(p)))),
    },
    Entry {
        name: "preview-browser",
        aliases: &[],
        help: "cmd.view.preview-browser",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::PreviewBrowser(switched(p)))),
    },
    Entry {
        name: "preview-lock",
        aliases: &[],
        help: "cmd.view.preview-lock",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::PreviewLock(switched(p)))),
    },
    Entry {
        name: "preview-fit",
        aliases: &[],
        help: "cmd.view.preview-fit",
        needs: &[],
        params: &[Param::Words {
            of: PREVIEW_FIT,
            default: None,
        }],
        build: Some(|p| {
            Ok(Command::PreviewFit(
                p.arg(0).and_then(crate::editor::PreviewFit::parse),
            ))
        }),
    },
    Entry {
        name: "preview-theme",
        aliases: &[],
        help: "cmd.view.preview-theme",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::PreviewTheme(switched(p)))),
    },
    Entry {
        name: "preview-vertical",
        aliases: &[],
        help: "cmd.view.preview-vertical",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::PreviewVertical(switched(p)))),
    },
    Entry {
        name: "redraw",
        aliases: &["preview-redraw"],
        help: "cmd.view.redraw",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Redraw)),
    },
    Entry {
        name: "render",
        aliases: &[],
        help: "cmd.commands.render",
        needs: &[],
        params: &[Param::Words {
            of: RENDER,
            default: None,
        }],
        build: Some(|p| {
            // **The bare word reports** (#283): with three levels — and three
            // more dimensions taking their level from this one — 「which level
            // am I on」 is the better use of the word.
            Ok(match p.arg(0) {
                None => Command::ReportRender,
                Some("off") => Command::SetRender(crate::editor::Render::Off),
                Some("basic") => Command::SetRender(crate::editor::Render::Basic),
                _ => Command::SetRender(crate::editor::Render::Full),
            })
        }),
    },
    Entry {
        name: "indent",
        aliases: &[],
        help: "cmd.commands.indent",
        needs: &[],
        params: &[Param::WordsOr {
            of: INDENT_LEVELS,
            default: None,
            or: "cmd.arg.indent-level",
        }],
        build: Some(|p| {
            // A number is the *width*; a word is the level. `:indent 4` on a
            // page at 中階 widens the indent and still does not fold, because
            // those are two questions and the reader answered one of them.
            // The bare word reports, for the reason bare `:render` reports.
            Ok(match p.arg(0) {
                None => Command::ReportIndent,
                Some("full") => Command::SetIndentLevel(crate::editor::Render::Full),
                Some("basic") => Command::SetIndentLevel(crate::editor::Render::Basic),
                Some("off" | "0") => Command::SetIndentLevel(crate::editor::Render::Off),
                Some(_) => Command::SetIndent(p.number_in(0, 0, 8)?),
            })
        }),
    },
    Entry {
        name: "indent-tab",
        aliases: &[],
        help: "cmd.indent.tab",
        needs: &[],
        params: &[Param::Words {
            of: TAB_INSERTS,
            default: None,
        }],
        build: Some(|p| {
            Ok(Command::SetTabInserts(match p.arg(0) {
                None => None,
                Some("spaces") => Some(true),
                Some("tab") => Some(false),
                Some(other) => {
                    return Err(CommandError::InvalidArgument {
                        command: "indent-tab",
                        value: other.to_string(),
                    })
                }
            }))
        }),
    },
    Entry {
        // Warning: **1–16, which is what `[editor] indent_width` declares**, or
        // `indent_width = 12` would be legal written down and refused typed in.
        // The panel's declaration is the one fact (`settings_ui::counted`, which
        // is what `as_declared` reads), and no reference caps it anywhere near
        // 8: vim takes `tabstop` to 9999 and `shiftwidth` past 10000
        // (measured), helix's `indent.unit` is a string of whitespace with no
        // number in it, and EditorConfig's `indent_size` states no maximum.
        name: "indent-width",
        aliases: &[],
        help: "cmd.indent.width",
        needs: &[],
        params: &[Param::Free("cmd.arg.indent-width")],
        build: Some(|p| {
            Ok(Command::SetIndentWidth(match p.arg(0) {
                None => None,
                Some(_) => Some(p.number_in(0, 1, 16)?),
            }))
        }),
    },
    Entry {
        name: "hard-wrap",
        aliases: &[],
        help: "cmd.commands.hard-wrap",
        needs: &[],
        params: &[Param::Free("cmd.arg.width")],
        build: Some(|p| match p.arg(0) {
            None => Ok(Command::HardWrap(None)),
            Some(_) => Ok(Command::HardWrap(Some(p.number(0)?))),
        }),
    },
    Entry {
        name: "normal",
        aliases: &["norm"],
        help: "cmd.commands.normal",
        needs: &[],
        params: &[Param::Free("cmd.arg.keys")],
        // Read by [`parse_normal`] before the walk; this is what the menu
        // and the help show, and the walk's answer when that one has none.
        build: Some(|p| match p.arg(0).filter(|keys| !keys.is_empty()) {
            None => Err(CommandError::MissingArgument("normal")),
            Some(keys) => Ok(Command::Normal {
                keys: keys.to_string(),
                plain: p.force,
                rows: None,
            }),
        }),
    },
    Entry {
        name: "align",
        aliases: &[],
        help: "cmd.commands.align",
        needs: &[],
        params: &[Param::Free("cmd.arg.symbol")],
        build: Some(|p| Ok(Command::Align(p.arg(0).unwrap_or("=").to_string()))),
    },
    Entry {
        name: "trim",
        aliases: &[],
        help: "cmd.commands.trim",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Trim)),
    },
    Entry {
        name: "template",
        aliases: &[],
        help: "cmd.commands.template",
        needs: &[],
        // A template's name is the writer's own file name, so free text:
        // bare opens the picker of them.
        params: &[Param::Free("cmd.arg.template")],
        build: Some(|p| Ok(Command::Template(p.arg(0).unwrap_or_default().to_string()))),
    },
    // **helix's flags and vim's both**: `-r`/`--reverse` and
    // `-i`/`--insensitive` are helix's spellings, `!` `i` `n` `u` vim's,
    // which run together as vim lets them (`:sort nu`). vim's `r` is not
    // taken: there it sorts on a pattern's match, not in reverse.
    Entry {
        name: "sort",
        aliases: &[],
        help: "cmd.commands.sort",
        needs: &[],
        params: &[Param::Free("cmd.arg.sort-flags")],
        build: Some(|p| {
            let mut how = SortHow {
                reverse: p.force,
                ..SortHow::default()
            };
            for word in p.arg(0).unwrap_or("").split_whitespace() {
                match word {
                    "-r" | "--reverse" => how.reverse = true,
                    "-i" | "--insensitive" => how.insensitive = true,
                    _ if word.chars().all(|c| matches!(c, 'i' | 'n' | 'u')) => {
                        how.insensitive |= word.contains('i');
                        how.numeric |= word.contains('n');
                        how.unique |= word.contains('u');
                    }
                    _ => {
                        return Err(CommandError::Wants {
                            command: "sort",
                            value: word.to_string(),
                            wants: Wants::Said("cmd.takes.sort"),
                        })
                    }
                }
            }
            Ok(Command::Sort { how, rows: None })
        }),
    },
    // **Every flag has its long name**: `-k`/`--key`, `-l`/`--levels`,
    // `-r`/`--reverse` as `:sort` spells it; `--under` only long, since `u`
    // is `:sort`'s 去重 and a letter that means two things in two sorts is a
    // slip waiting to happen.
    Entry {
        name: "sort-sections",
        aliases: &[],
        help: "cmd.commands.sort-sections",
        needs: &[],
        params: &[Param::Free("cmd.arg.sort-sections-flags")],
        build: Some(|p| {
            let wants = |value: &str| CommandError::Wants {
                command: "sort-sections",
                value: value.to_string(),
                wants: Wants::Said("cmd.takes.sort-sections"),
            };
            let mut order = SectionOrder::default();
            let mut words = p.arg(0).unwrap_or("").split_whitespace();
            while let Some(word) = words.next() {
                let (flag, inline) = match word.split_once('=') {
                    Some((flag, value)) if flag.starts_with("--") => (flag, Some(value)),
                    _ => (word, None),
                };
                match flag {
                    "-r" | "--reverse" => order.reverse = true,
                    "--under" => order.under = true,
                    "-k" | "--key" => {
                        let value = inline.or_else(|| words.next()).ok_or_else(|| wants(word))?;
                        order.key = match value {
                            "pinyin" => SectionSort::Pinyin,
                            "unicode" => SectionSort::Unicode,
                            "number" => SectionSort::Number,
                            _ => return Err(wants(value)),
                        };
                    }
                    "-l" | "--levels" => {
                        let value = inline.or_else(|| words.next()).ok_or_else(|| wants(word))?;
                        let (lo, hi) = value.split_once('-').unwrap_or((value, value));
                        let level =
                            |v: &str| v.parse::<usize>().ok().filter(|n| (1..=6).contains(n));
                        match (level(lo), level(hi)) {
                            (Some(lo), Some(hi)) if lo <= hi => order.levels = Some((lo, hi)),
                            _ => return Err(wants(value)),
                        }
                    }
                    _ => return Err(wants(word)),
                }
            }
            Ok(Command::SortSections { order, rows: None })
        }),
    },
    Entry {
        name: "split-join",
        aliases: &[],
        help: "cmd.commands.split-join",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::SplitJoin)),
    },
    Entry {
        name: "reflow",
        aliases: &[],
        help: "cmd.commands.reflow",
        needs: &[],
        params: &[Param::Free("cmd.arg.width")],
        build: Some(|p| match p.arg(0) {
            None => Ok(Command::Reflow(None)),
            Some(_) => Ok(Command::Reflow(Some(p.number(0)?))),
        }),
    },
    Entry {
        name: "auto-pairs",
        aliases: &[],
        help: "cmd.commands.auto-pairs",
        needs: &[],
        params: &[Param::Words {
            of: AUTO_PAIRS,
            default: None,
        }],
        build: Some(|p| {
            let Some(given) = p.arg(0) else {
                return Ok(Command::SetAutoPairs(None));
            };
            match crate::editor::AutoPairs::parse(given) {
                Some(level) => Ok(Command::SetAutoPairs(Some(level))),
                None => Err(CommandError::InvalidArgument {
                    command: "auto-pairs",
                    value: given.to_string(),
                }),
            }
        }),
    },
    Entry {
        name: "indent-hint",
        aliases: &[],
        help: "cmd.indent.hint",
        needs: &[],
        params: &[Param::Words {
            of: HINTS,
            default: None,
        }],
        // Warning: **光打 `:indent-hint` 要答「現在是哪一檔」**。把空字串交給 `parse`
        // 的話，解不出來，答的是「不認得「」」——問的人連問了什麼都没說，而編輯器怪
        // 他說錯了。[`Param::Words`] 自己的
        // 註釋寫着一張值表「**幾乎總該**」有個缺省，理由是「a setting that cannot
        // answer 「which am I now」 is a setting with a hole in it」。這一支是全表
        // 唯一一個没有的。照隔壁 `:indent-tab` 寫。
        build: Some(|p| {
            let Some(given) = p.arg(0) else {
                return Ok(Command::SetIndentHint(None));
            };
            match crate::zong::IndentHint::parse(given) {
                Some(hint) => Ok(Command::SetIndentHint(Some(hint))),
                None => Err(CommandError::InvalidArgument {
                    command: "indent-hint",
                    value: given.to_string(),
                }),
            }
        }),
    },
    Entry {
        // **`:table` makes a table**, which is what a reader guesses it means,
        // as `ruby` makes or edits a reading. 「Which view」 is `:table-render`'s
        // question, so walking in is what asking for a view does.
        name: "table",
        // Declared, so the short forms the menu teaches stay `:table`'s.
        aliases: &["ta", "tab"],
        help: "cmd.commands.table",
        needs: &[],
        params: &[Param::Free("cmd.arg.rows-by-columns")],
        build: Some(|p| {
            // 「迅速在 markdown 中插入一個三行四列表格」 (#276). Two numbers,
            // 行 then 欄. **`rows` counts the heading**: the rule row
            // underneath is punctuation, and nobody means it when they say
            // three.
            let spec = p.arg(0).unwrap_or("");
            let mut numbers = spec
                .split(|c: char| BETWEEN_TWO_NUMBERS.contains(&c) || c.is_whitespace())
                .filter(|w| !w.is_empty());
            let first = numbers.next();
            // Warning: **分隔符自己不是一個數**。`:table x`、`:table ×`、`:table xXx`
            // 切完一個數都不剩，兩個 `unwrap_or("3")` 會一起開火，默默作一張出廠的
            // 3×3——而那個 `x` 是人打出來的。理由同下面
            // 那一條（第三個數是打錯了，不是可以丟掉的）。
            if first.is_none() && !spec.trim().is_empty() {
                return Err(CommandError::Wants {
                    command: "table",
                    value: spec.to_string(),
                    wants: Wants::Said("cmd.takes.table-size"),
                });
            }
            let rows = first.unwrap_or("3");
            let columns = numbers.next().unwrap_or("3");
            // Warning: **第三個數是打錯了，不是可以丟掉的**。
            // `:table 3 4 5` 不許默默作一張 3×4 的表：那個 `5` 是人打出來的——他要
            // 的多半不是 3×4。說一句，別自作主張。
            if numbers.next().is_some() {
                return Err(CommandError::Wants {
                    command: "table",
                    value: spec.to_string(),
                    wants: Wants::Said("cmd.takes.table-size"),
                });
            }
            match (rows.parse::<usize>(), columns.parse::<usize>()) {
                (Ok(r), Ok(c)) if (1..=200).contains(&r) && (1..=32).contains(&c) => {
                    Ok(Command::NewTable {
                        rows: r,
                        columns: c,
                    })
                }
                _ => Err(CommandError::Wants {
                    command: "table",
                    value: spec.to_string(),
                    wants: Wants::Said("cmd.takes.table-size"),
                }),
            }
        }),
    },
    Entry {
        name: "table-render",
        aliases: &[],
        help: "cmd.commands.table-render",
        needs: &[],
        params: &[Param::Words {
            of: TABLE_LEVELS,
            default: None,
        }],
        build: Some(|p| {
            // The bare word reports, for the reason bare `:render` reports.
            Ok(match p.arg(0) {
                None => Command::ReportTableLevel,
                Some("off") => Command::SetTableLevel(crate::editor::TableLevel::Off),
                Some("basic") => Command::SetTableLevel(crate::editor::TableLevel::Basic),
                Some("window") => Command::TableWindow,
                // **没有 `full`**：它只多把你打的 `|` 畫成一道牆，而要一張畫好的
                // 網格是 `window` 的事。`TABLE_LEVELS` 裏没有它，所以它和拼錯一樣
                // 被擋在門外——不留別名，也不悄悄當成 `basic`。
                _ => Command::SetTableLevel(crate::editor::TableLevel::Basic),
            })
        }),
    },
    Entry {
        name: "table-check",
        aliases: &[],
        help: "cmd.table.check",
        needs: &[Need::Table],
        params: &[],
        build: Some(|_| Ok(Command::CheckTable)),
    },
    Entry {
        name: "table-rules",
        aliases: &[],
        help: "cmd.table.rules",
        needs: &[Need::Table],
        params: &[
            Param::WordsOr {
                of: RULES,
                default: None,
                or: "cmd.arg.style",
            },
            Param::Words {
                of: STROKES,
                default: None,
            },
        ],
        build: Some(|p| {
            let Some(first) = p.arg(0) else {
                return Ok(Command::SetTableRules(None));
            };
            let said = match p.arg(1) {
                Some(stroke) => format!("{first} {stroke}"),
                None => first.to_string(),
            };
            match crate::table::Rules::parse(&said) {
                Some(rules) => Ok(Command::SetTableRules(Some(rules))),
                None => Err(CommandError::InvalidArgument {
                    command: "table-rules",
                    value: said,
                }),
            }
        }),
    },
    Entry {
        name: "table-sort",
        aliases: &[],
        help: "cmd.table.sort",
        needs: &[Need::Table],
        params: &[Param::Free("cmd.arg.sort-keys")],
        build: Some(|p| {
            // `:table-sort 1 a 2 d 4 a` — column, direction, column,
            // direction. Nothing at all sorts by the column you are in.
            let mut keys = Vec::new();
            let mut words = p.arg(0).unwrap_or("").split_whitespace();
            while let Some(word) = words.next() {
                let Ok(column) = word.parse::<usize>() else {
                    return Err(CommandError::Wants {
                        command: "table-sort",
                        value: word.to_string(),
                        wants: Wants::Said("cmd.takes.table-sort"),
                    });
                };
                let down = match words.next() {
                    None | Some("a") | Some("asc") => false,
                    Some("d") | Some("desc") => true,
                    Some(other) => {
                        return Err(CommandError::Wants {
                            command: "table-sort",
                            value: other.to_string(),
                            wants: Wants::Said("cmd.takes.table-sort"),
                        })
                    }
                };
                keys.push((column, down));
            }
            Ok(Command::SortTable(keys))
        }),
    },
    Entry {
        name: "replace",
        // `:r` pairs with `:s` for `:search`. vim and helix spend
        // it on `:read`, which yumete spells out in full; an alias is not
        // muscle memory the way a key is.
        aliases: &["r"],
        help: "cmd.commands.replace",
        needs: &[],
        params: &[Param::Path],
        build: Some(|p| {
            Ok(Command::OpenReplace {
                scope: match p.arg(0) {
                    None => crate::search_panel::Where::Buffer,
                    Some(path) => crate::search_panel::Where::Named(path.into()),
                },
                reshape: p.force,
            })
        }),
    },
    Entry {
        name: "replace-buffers",
        aliases: &["rb"],
        help: "cmd.commands.replace-buffers",
        needs: &[],
        params: &[],
        build: Some(|p| {
            Ok(Command::OpenReplace {
                scope: crate::search_panel::Where::Buffers,
                reshape: p.force,
            })
        }),
    },
    Entry {
        name: "replace-working",
        aliases: &["rw"],
        help: "cmd.commands.replace-working",
        needs: &[],
        params: &[],
        build: Some(|p| {
            Ok(Command::OpenReplace {
                scope: crate::search_panel::Where::Working,
                reshape: p.force,
            })
        }),
    },
    Entry {
        name: "replace-project",
        aliases: &["rp"],
        help: "cmd.commands.replace-project",
        needs: &[],
        params: &[],
        build: Some(|p| {
            Ok(Command::OpenReplace {
                scope: crate::search_panel::Where::Project,
                reshape: p.force,
            })
        }),
    },
    Entry {
        name: "pipe-before",
        aliases: &["insert-output"],
        help: "cmd.commands.pipe-before",
        needs: &[],
        params: &[Param::Free("cmd.arg.command")],
        build: Some(|p| match p.arg(0) {
            None => Err(CommandError::MissingArgument("pipe-before")),
            Some(line) => Ok(Command::PipeInto(
                line.to_string(),
                crate::editor::Put::Before,
            )),
        }),
    },
    Entry {
        name: "pipe-after",
        aliases: &["append-output"],
        help: "cmd.commands.pipe-after",
        needs: &[],
        params: &[Param::Free("cmd.arg.command")],
        build: Some(|p| match p.arg(0) {
            None => Err(CommandError::MissingArgument("pipe-after")),
            Some(line) => Ok(Command::PipeInto(
                line.to_string(),
                crate::editor::Put::After,
            )),
        }),
    },
    // `:read`, what `:pipe-after cat <file>` did by way of a
    // shell. Its `:r` stays with `:replace`.
    Entry {
        name: "read",
        aliases: &[],
        help: "cmd.commands.read",
        needs: &[],
        params: &[Param::Path],
        build: Some(|p| match p.arg(0) {
            None => Err(CommandError::MissingArgument("read")),
            Some(path) => Ok(Command::Read {
                what: path.to_string(),
                shell: false,
                after: None,
            }),
        }),
    },
    // vim's `:put` and `:delete`, the register named as vim names it.
    Entry {
        name: "put",
        aliases: &["pu"],
        help: "cmd.commands.put",
        needs: &[],
        params: &[Param::Free("cmd.arg.register")],
        build: Some(|p| {
            let register = match p.arg(0).map(str::trim) {
                None | Some("") => None,
                Some(name) => match name.chars().collect::<Vec<_>>()[..] {
                    [one] => Some(one),
                    _ => {
                        return Err(CommandError::Wants {
                            command: "put",
                            value: name.to_string(),
                            wants: Wants::Said("cmd.takes.register"),
                        })
                    }
                },
            };
            Ok(Command::Put {
                register,
                above: p.force,
                at: None,
            })
        }),
    },
    Entry {
        name: "delete",
        aliases: &["d", "de", "del"],
        help: "cmd.commands.delete",
        needs: &[],
        params: &[Param::Free("cmd.arg.register-count")],
        build: Some(|p| {
            let words: Vec<&str> = p.arg(0).unwrap_or("").split_whitespace().collect();
            let wrong = |value: &str| CommandError::Wants {
                command: "delete",
                value: value.to_string(),
                wants: Wants::Said("cmd.takes.register-count"),
            };
            // A register is any one character but a digit, which starts the
            // count (vim's `:d 3`).
            let (register, rest) = match words.first() {
                Some(word)
                    if word.chars().count() == 1
                        && !word.starts_with(|c: char| c.is_ascii_digit()) =>
                {
                    (word.chars().next(), &words[1..])
                }
                _ => (None, &words[..]),
            };
            let count = match rest {
                [] => None,
                [n] => match n.parse::<usize>() {
                    Ok(0) => {
                        return Err(CommandError::Wants {
                            command: "delete",
                            value: n.to_string(),
                            wants: Wants::AtLeast(1),
                        })
                    }
                    Ok(n) => Some(n),
                    Err(_) => return Err(wrong(n)),
                },
                [_, more, ..] => return Err(wrong(more)),
            };
            Ok(Command::Delete {
                register,
                count,
                rows: None,
            })
        }),
    },
    Entry {
        name: "view-fold",
        aliases: &[],
        help: "cmd.fold.make",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Fold)),
    },
    Entry {
        name: "keep-pipe",
        aliases: &[],
        help: "cmd.commands.keep-pipe",
        needs: &[],
        params: &[Param::Free("cmd.arg.command")],
        build: Some(|p| match p.arg(0) {
            None => Err(CommandError::MissingArgument("keep-pipe")),
            Some(line) => Ok(Command::KeepPipe(line.to_string())),
        }),
    },
    Entry {
        name: "git-lazygit",
        aliases: &["lazygit", "lg"],
        help: "cmd.commands.git-lazygit",
        needs: &[],
        params: &[],
        build: Some(|p| Ok(Command::Lazygit { force: p.force })),
    },
    Entry {
        name: "files-yazi",
        aliases: &["yazi"],
        help: "cmd.commands.files-yazi",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Yazi)),
    },
    Entry {
        name: "decimo",
        aliases: &["dm"],
        help: "cmd.commands.decimo",
        needs: &[],
        params: &[Param::Free("cmd.arg.expression")],
        build: Some(|p| match p.arg(0) {
            None => Err(CommandError::MissingArgument("decimo")),
            Some(args) => Ok(Command::Decimo {
                args: args.to_string(),
                put: crate::editor::Put::Value,
            }),
        }),
    },
    Entry {
        name: "decimo-replace",
        aliases: &[],
        help: "cmd.commands.decimo-replace",
        needs: &[],
        params: &[Param::Free("cmd.arg.options")],
        build: Some(|p| {
            Ok(Command::Decimo {
                args: p.arg(0).unwrap_or("").to_string(),
                put: crate::editor::Put::Replace,
            })
        }),
    },
    Entry {
        name: "decimo-append",
        aliases: &[],
        help: "cmd.commands.decimo-append",
        needs: &[],
        params: &[Param::Free("cmd.arg.options")],
        build: Some(|p| {
            Ok(Command::Decimo {
                args: p.arg(0).unwrap_or("").to_string(),
                put: crate::editor::Put::Equation,
            })
        }),
    },
    Entry {
        name: "pipe-to",
        aliases: &[],
        help: "cmd.commands.pipe-to",
        needs: &[],
        params: &[Param::Free("cmd.arg.command")],
        build: Some(|p| match p.arg(0) {
            None => Err(CommandError::MissingArgument("pipe-to")),
            Some(line) => Ok(Command::PipeInto(
                line.to_string(),
                crate::editor::Put::Nowhere,
            )),
        }),
    },
    Entry {
        name: "manual",
        aliases: &[],
        help: "cmd.commands.manual",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Manual)),
    },
    Entry {
        name: "yuhao",
        aliases: &[],
        help: "cmd.commands.yuhao",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Yuhao)),
    },
    Entry {
        name: "search",
        // **`:s` 開這扇面板**。`s` 在 vi 裏是 substitute，而
        // 這扇面板正是 substitute 的大號——找與換在同一張表上。
        // Warning: **`:s/找/換/` 還是 vi 那一行，不受影響**：`parse_substitution` 在命令
        // 表之前就攔下了帶分隔符的那一種，而它明說「光禿禿的 `:s` 是別的命令」
        // （那支函數開頭那段註釋）。所以兩者分得清：帶斜杠是一次性替換，不帶是
        // 開面板。
        // **`:grep` 也開這扇面板**（十三條的第五條）。vim 的 `:grep`
        // 跑外部 grep、結果進 quickfix 列表；共同產出是一張走得了的列表，而這扇
        // 面板就是那張表。
        aliases: &["s", "grep"],
        help: "cmd.commands.search",
        needs: &[],
        params: &[Param::Path],
        build: Some(|p| {
            Ok(Command::OpenSearch(match p.arg(0) {
                None => crate::search_panel::Where::Buffer,
                Some(path) => crate::search_panel::Where::Named(path.into()),
            }))
        }),
    },
    Entry {
        name: "search-buffers",
        // Two letters, the verb's and the scope's: `sb`/`sw`/`sp`,
        // and `rb`/`rw`/`rp` for the replace panel.
        aliases: &["sb"],
        help: "cmd.commands.search-buffers",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::OpenSearch(crate::search_panel::Where::Buffers))),
    },
    Entry {
        name: "search-working",
        aliases: &["sw"],
        help: "cmd.commands.search-working",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::OpenSearch(crate::search_panel::Where::Working))),
    },
    Entry {
        name: "search-project",
        aliases: &["sp"],
        help: "cmd.commands.search-project",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::OpenSearch(crate::search_panel::Where::Project))),
    },
    Entry {
        name: "sidebar-explorer",
        aliases: &[],
        help: "cmd.sidebar.explorer",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::Sidebar(crate::sidebar::Panel::Files, switched(p)))),
    },
    Entry {
        name: "sidebar-buffers",
        aliases: &[],
        help: "cmd.sidebar.buffers",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| {
            Ok(Command::Sidebar(
                crate::sidebar::Panel::Buffers,
                switched(p),
            ))
        }),
    },
    Entry {
        name: "sidebar-outline",
        aliases: &["outline", "out", "ou"],
        help: "cmd.sidebar.outline",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| {
            Ok(Command::Sidebar(
                crate::sidebar::Panel::Outline,
                switched(p),
            ))
        }),
    },
    Entry {
        name: "sidebar-outline-level",
        aliases: &[],
        help: "cmd.sidebar.outline-level",
        needs: &[],
        params: &[Param::Free("cmd.arg.level")],
        build: Some(|p| {
            Ok(Command::Outline(match p.arg(0) {
                None => None,
                Some(text) => Some(text.parse().map_err(|_| CommandError::Wants {
                    command: p.name,
                    value: text.to_string(),
                    wants: Wants::Said("cmd.takes.outline-level"),
                })?),
            }))
        }),
    },
    Entry {
        name: "sidebar-search",
        aliases: &[],
        help: "cmd.sidebar.search",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::Sidebar(crate::sidebar::Panel::Search, switched(p)))),
    },
    Entry {
        name: "sidebar-links",
        aliases: &[],
        help: "cmd.sidebar.links",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::Sidebar(crate::sidebar::Panel::Links, switched(p)))),
    },
    Entry {
        name: "sidebar-info",
        aliases: &[],
        help: "cmd.sidebar.info",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::Sidebar(crate::sidebar::Panel::Info, switched(p)))),
    },
    Entry {
        name: "table-detail",
        aliases: &[],
        help: "cmd.table.detail",
        needs: &[Need::Table],
        // Warning: **没有 `<寬>` 那個參數**：寬度歸側欄，面板說不上話——面板只是借用了
        // 側欄這個容器。
        // 要寬要窄按 `w`，三檔。
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::ShowDetail(switched(p)))),
    },
    Entry {
        name: "table-numbers",
        aliases: &[],
        help: "cmd.table.numbers",
        needs: &[Need::Table],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::SetTableNumbers(switched(p)))),
    },
    Entry {
        name: "table-header",
        aliases: &[],
        help: "cmd.table.header",
        needs: &[Need::Table],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::SetTableHeader(switched(p)))),
    },
    Entry {
        name: "table-schema",
        aliases: &[],
        help: "cmd.table.schema",
        needs: &[Need::Table],
        params: &[Param::Words {
            of: WRITE,
            default: None,
        }],
        build: Some(|p| {
            // 「這張表到底是怎麼讀的」 is a line; writing it down is asked for
            // by name.
            Ok(Command::TableSchema {
                write: p.arg(0) == Some("write"),
            })
        }),
    },
    Entry {
        name: "table-delimiter",
        aliases: &[],
        help: "cmd.table.delimiter",
        needs: &[],
        params: &[Param::Free("cmd.arg.delimiter")],
        build: Some(|p| {
            let word = p.need(0)?;
            if word == "auto" {
                return Ok(Command::TableDelimiter(None));
            }
            crate::table::delimiter_named(word)
                .map(|c| Command::TableDelimiter(Some(c)))
                .ok_or(CommandError::Wants {
                    command: "table-delimiter",
                    value: word.to_string(),
                    wants: Wants::Said("cmd.takes.delimiter"),
                })
        }),
    },
    Entry {
        name: "table-hide",
        aliases: &[],
        help: "cmd.table.hide",
        needs: &[Need::Table],
        params: &[Param::Free("cmd.arg.column")],
        build: Some(|p| {
            Ok(Command::HideTableColumn {
                column: p.number(0)?,
                hide: true,
            })
        }),
    },
    Entry {
        name: "table-show",
        aliases: &[],
        help: "cmd.table.show",
        needs: &[Need::Table],
        params: &[Param::Free("cmd.arg.column")],
        build: Some(|p| {
            Ok(Command::HideTableColumn {
                column: p.number(0)?,
                hide: false,
            })
        }),
    },
    Entry {
        name: "table-jump",
        aliases: &[],
        help: "cmd.table.jump",
        needs: &[Need::Table],
        params: &[Param::Free("cmd.arg.row-name")],
        build: Some(|p| {
            // Was `:row` (§5.2.3 ④): `row` under `:table` would have meant
            // the axis, and the axis is what `find` takes.
            Ok(Command::GotoRow(p.need(0)?.to_string()))
        }),
    },
    Entry {
        name: "table-find",
        aliases: &[],
        help: "cmd.table.find",
        needs: &[],
        params: &[
            Param::WordsOr {
                of: AXIS,
                default: None,
                or: "cmd.arg.text",
            },
            Param::Free("cmd.arg.text"),
        ],
        build: Some(|p| {
            // Was `:search`, whose two words *are* the axis (§5.2.3 ④). With
            // no direction it is a row search, because that is what a search
            // is anywhere but a table.
            let (by, pattern) = match (p.arg(0), p.arg(1)) {
                (Some("column"), rest) => (Axis::Column, rest.unwrap_or("").to_string()),
                (Some("row"), rest) => (Axis::Row, rest.unwrap_or("").to_string()),
                (Some(word), Some(rest)) => (Axis::Row, format!("{word} {rest}")),
                (Some(word), None) => (Axis::Row, word.to_string()),
                (None, _) => (Axis::Row, String::new()),
            };
            match pattern.is_empty() {
                true => Err(CommandError::MissingArgument("table-find")),
                false => Ok(Command::Search { pattern, by }),
            }
        }),
    },
    Entry {
        name: "paste-table",
        aliases: &[],
        help: "cmd.table.paste",
        needs: &[],
        // 和 `convert-table` 同一張參數表——一格 `Free`，詞在裏面自己分。
        params: &[Param::Free("cmd.arg.formats")],
        build: Some(|p| {
            let (to, from) = table_shapes(p, "paste-table")?;
            Ok(Command::PasteTable { to, from })
        }),
    },
    Entry {
        name: "convert-table",
        aliases: &[],
        help: "cmd.table.convert",
        needs: &[],
        // Warning: **一格 `Free`，不是兩格。** `Param::Free` 吃掉整行剩下的字
        // （路徑和 `:grep` 的文字裏都可能有空格），所以兩格 `Free` 的第二格永遠
        // 是空的——`:convert-table csv tsv` 會把 `"csv tsv"` 整個當成一個格式名
        // 去認。詞在這裏自己分。
        params: &[Param::Free("cmd.arg.formats")],
        build: Some(|p| {
            let (to, from) = table_shapes(p, "convert-table")?;
            Ok(Command::ConvertTable { to, from })
        }),
    },
    Entry {
        // Warning: **The range is declared once**. `[editor] wheel_step`
        // in the settings panel says 1–10 and a config file is clamped to it
        // (`settings_ui::counted`, which exists so that 「鉗的規矩和面板畫的
        // 規矩必須是同一個事實」) — and this command checks the same range, or
        // `:wheel 999999` would answer 「滾輪：一格 999999 行」 while the same
        // number written in `config.toml` comes back as 10. The core cannot see
        // `yumete-config`, so the two are held together by a drift test over
        // there (`tests/suite/settings_ui.rs`) rather than by one constant.
        name: "wheel",
        aliases: &[],
        help: "cmd.commands.wheel",
        needs: &[],
        params: &[Param::Free("cmd.arg.wheel-lines")],
        build: Some(|p| {
            Ok(Command::SetWheelStep(match p.arg(0) {
                None => None,
                // `0` is a spelling of `1` and not a refusal: zero is 「the
                // terminal's own notch」, which is one unit — a config file
                // clamps it the same way, and `set_wheel_step` is where the
                // `.max(1)` lives.
                Some(text) => match text.parse::<usize>() {
                    Ok(n) if n <= 10 => Some(n),
                    _ => {
                        return Err(CommandError::Wants {
                            command: p.name,
                            value: text.to_string(),
                            wants: Wants::Range(1, 10),
                        })
                    }
                },
            }))
        }),
    },
    Entry {
        // **裸的那個開粘貼選單**，和 `:wiki`、`:buffer`
        // 同形：一個命令自己的意思就是有用的那一個，後面不必再跟一個詞。
        // `空格 "` 是同一扇。
        name: "clipboard",
        // vim's `:reg` lists what could be put, as this menu does;
        // its longer spellings are signposts.
        aliases: &["reg"],
        help: "cmd.commands.clipboard",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::PasteMenu)),
    },
    Entry {
        name: "clipboard-yank",
        aliases: &["clipboard-yank-join"],
        help: "cmd.clipboard.yank",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Clipboard { yank: true })),
    },
    Entry {
        name: "clipboard-paste",
        aliases: &["clipboard-paste-after"],
        help: "cmd.clipboard.paste",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Clipboard { yank: false })),
    },
    Entry {
        // The bare word lists them: a command whose own meaning is the useful
        // one needs no word after it.
        name: "buffer",
        aliases: &[],
        help: "cmd.commands.buffer",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::ListBuffers)),
    },
    Entry {
        name: "buffer-next",
        // helix's two spellings; `:bnext` is vim's as well.
        aliases: &["bn", "bnext"],
        help: "cmd.buffers.next",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::NextBuffer)),
    },
    Entry {
        name: "buffer-previous",
        // helix's two spellings; `:bprev` is vim's as well.
        aliases: &["bp", "bprev"],
        help: "cmd.buffers.previous",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::PreviousBuffer)),
    },
    Entry {
        name: "buffer-close",
        // vim's `:bd`/`:bw` and helix's `:bclose` too: neither is taken for
        // anything else by the other editor.
        aliases: &["bc", "bclose", "bd", "bdelete", "bw", "bwipeout"],
        help: "cmd.buffers.close",
        needs: &[],
        params: &[],
        build: Some(|p| Ok(Command::CloseBuffer { force: p.force })),
    },
    Entry {
        name: "buffer-close-others",
        aliases: &["bco", "bcloseother"],
        help: "cmd.commands.buffer-close-others",
        needs: &[],
        params: &[],
        build: Some(|p| Ok(Command::CloseOtherBuffers { force: p.force })),
    },
    Entry {
        name: "buffer-close-all",
        aliases: &["bca", "bcloseall"],
        help: "cmd.commands.buffer-close-all",
        needs: &[],
        params: &[],
        build: Some(|p| Ok(Command::CloseAllBuffers { force: p.force })),
    },
    Entry {
        name: "format",
        aliases: &["fmt"],
        help: "cmd.commands.format",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Language("format".to_string()))),
    },
    Entry {
        name: "run",
        aliases: &[],
        help: "cmd.commands.run",
        needs: &[],
        params: &[Param::Free("cmd.arg.name")],
        build: Some(|p| match p.arg(0) {
            None => Err(CommandError::MissingArgument("run")),
            Some(name) => Ok(Command::Language(name.to_string())),
        }),
    },
    Entry {
        name: "run-in-terminal",
        aliases: &[],
        help: "cmd.commands.run-in-terminal",
        needs: &[],
        params: &[Param::Free("cmd.arg.command")],
        build: Some(|p| match p.arg(0) {
            None => Err(CommandError::MissingArgument("run-in-terminal")),
            Some(line) => Ok(Command::RunInTerminal(line.to_string())),
        }),
    },
    Entry {
        name: "markdown-footnote",
        aliases: &[],
        help: "cmd.markdown-bits.footnote",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Markdown(MarkdownBit::Footnote))),
    },
    Entry {
        name: "markdown-footnote-inline",
        aliases: &[],
        help: "cmd.footnote-kinds.inline",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Markdown(MarkdownBit::InlineNote))),
    },
    Entry {
        name: "settings",
        aliases: &["set", "se", "set-option"],
        help: "cmd.commands.settings",
        needs: &[],
        params: &[Param::Settings],
        // Bare, the panel; a setting's name, the panel on that row; vim's
        // option words (`ft=markdown`, `ts=4`, `et`, `tw?`), set as vim sets them.
        build: Some(|p| {
            Ok(
                match p.arg(0).map(str::trim).filter(|text| !text.is_empty()) {
                    None => Command::Settings(None),
                    Some(text) if vim_options(text) => Command::VimSet(text.to_string()),
                    Some(text) => Command::Settings(Some(text.to_string())),
                },
            )
        }),
    },
    Entry {
        name: "genda",
        aliases: &[],
        help: "cmd.commands.genda",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Genda(crate::genda::Ask::Open))),
    },
    Entry {
        name: "genda-next",
        aliases: &[],
        help: "cmd.commands.genda-next",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Genda(crate::genda::Ask::Next))),
    },
    Entry {
        name: "genda-previous",
        aliases: &[],
        help: "cmd.commands.genda-previous",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Genda(crate::genda::Ask::Previous))),
    },
    Entry {
        name: "genda-retry",
        aliases: &[],
        help: "cmd.commands.genda-retry",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Genda(crate::genda::Ask::Retry))),
    },
    Entry {
        name: "genda-shuffle",
        aliases: &[],
        help: "cmd.commands.genda-shuffle",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Genda(crate::genda::Ask::Shuffle))),
    },
    Entry {
        name: "genda-copy",
        aliases: &[],
        help: "cmd.commands.genda-copy",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Genda(crate::genda::Ask::Copy))),
    },
    Entry {
        name: "genda-copy-history",
        aliases: &[],
        help: "cmd.commands.genda-copy-history",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Genda(crate::genda::Ask::CopyHistory))),
    },
    Entry {
        name: "genda-history",
        aliases: &[],
        help: "cmd.commands.genda-history",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Genda(crate::genda::Ask::History))),
    },
    Entry {
        name: "genda-length",
        aliases: &[],
        help: "cmd.commands.genda-length",
        needs: &[],
        params: &[Param::WordsOr {
            of: GENDA_LENGTHS,
            default: None,
            or: "cmd.arg.count",
        }],
        // A value, not an action: how long a segment is. `all` is 全文.
        build: Some(|p| match p.need(0)? {
            "all" => Ok(Command::Genda(crate::genda::Ask::Length(None))),
            _ => Ok(Command::Genda(crate::genda::Ask::Length(Some(
                p.number_from(0, 1)?,
            )))),
        }),
    },
    Entry {
        name: "genda-whole",
        aliases: &[],
        help: "cmd.commands.genda-whole",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::Genda(crate::genda::Ask::Whole(switched(p))))),
    },
    Entry {
        name: "genda-top",
        aliases: &["gt"],
        help: "cmd.commands.genda-top",
        needs: &[],
        params: &[Param::Free("cmd.arg.count")],
        build: Some(|p| {
            Ok(Command::Genda(crate::genda::Ask::Top(
                crate::search_panel::Where::Buffer,
                genda_top_count(p)?,
            )))
        }),
    },
    Entry {
        name: "genda-top-buffers",
        aliases: &["gtb"],
        help: "cmd.commands.genda-top-buffers",
        needs: &[],
        params: &[Param::Free("cmd.arg.count")],
        build: Some(|p| {
            Ok(Command::Genda(crate::genda::Ask::Top(
                crate::search_panel::Where::Buffers,
                genda_top_count(p)?,
            )))
        }),
    },
    Entry {
        name: "genda-top-working",
        aliases: &["gtw"],
        help: "cmd.commands.genda-top-working",
        needs: &[],
        params: &[Param::Free("cmd.arg.count")],
        build: Some(|p| {
            Ok(Command::Genda(crate::genda::Ask::Top(
                crate::search_panel::Where::Working,
                genda_top_count(p)?,
            )))
        }),
    },
    Entry {
        name: "genda-top-project",
        aliases: &["gtp"],
        help: "cmd.commands.genda-top-project",
        needs: &[],
        params: &[Param::Free("cmd.arg.count")],
        build: Some(|p| {
            Ok(Command::Genda(crate::genda::Ask::Top(
                crate::search_panel::Where::Project,
                genda_top_count(p)?,
            )))
        }),
    },
    Entry {
        name: "genda-top-chars",
        aliases: &["gtc"],
        help: "cmd.commands.genda-top-chars",
        needs: &[],
        params: &[Param::Free("cmd.arg.ranks")],
        build: Some(|p| {
            let (from, to) = genda_top_ranks(p)?;
            Ok(Command::Genda(crate::genda::Ask::TopChars(from, to)))
        }),
    },
    Entry {
        name: "genda-hint",
        aliases: &[],
        help: "cmd.commands.genda-hint",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::Genda(crate::genda::Ask::Hint(switched(p))))),
    },
    Entry {
        name: "genda-auto",
        aliases: &[],
        help: "cmd.commands.genda-auto",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::Genda(crate::genda::Ask::Auto(switched(p))))),
    },
    Entry {
        name: "genda-goal",
        aliases: &[],
        help: "cmd.commands.genda-goal",
        needs: &[],
        params: &[Param::Words {
            of: GENDA_GOAL,
            default: None,
        }],
        // Bare, it says the goal; `off` takes every criterion off.
        build: Some(|p| match p.arg(0) {
            None => Ok(Command::Genda(crate::genda::Ask::GoalShow)),
            Some("off") => Ok(Command::Genda(crate::genda::Ask::GoalOff)),
            Some(word) => Err(CommandError::InvalidArgument {
                command: p.name,
                value: word.to_string(),
            }),
        }),
    },
    Entry {
        name: "genda-goal-speed",
        aliases: &[],
        help: "cmd.commands.genda-goal-speed",
        needs: &[],
        params: &[Param::WordsOr {
            of: GENDA_GOAL,
            default: None,
            or: "cmd.arg.per-minute",
        }],
        build: Some(|p| {
            Ok(Command::Genda(crate::genda::Ask::GoalSpeed(
                genda_goal_value(p)?,
            )))
        }),
    },
    Entry {
        name: "genda-goal-kps",
        aliases: &[],
        help: "cmd.commands.genda-goal-kps",
        needs: &[],
        params: &[Param::WordsOr {
            of: GENDA_GOAL,
            default: None,
            or: "cmd.arg.per-second",
        }],
        build: Some(|p| {
            Ok(Command::Genda(crate::genda::Ask::GoalKps(
                genda_goal_value(p)?,
            )))
        }),
    },
    Entry {
        name: "genda-goal-accuracy",
        aliases: &[],
        help: "cmd.commands.genda-goal-accuracy",
        needs: &[],
        params: &[Param::WordsOr {
            of: GENDA_GOAL,
            default: None,
            or: "cmd.arg.percent",
        }],
        build: Some(|p| {
            Ok(Command::Genda(crate::genda::Ask::GoalAccuracy(
                genda_goal_value(p)?,
            )))
        }),
    },
    Entry {
        name: "genda-goal-clean",
        aliases: &[],
        help: "cmd.commands.genda-goal-clean",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::Genda(crate::genda::Ask::GoalClean(switched(p))))),
    },
    Entry {
        name: "genda-retry-wrong",
        aliases: &[],
        help: "cmd.commands.genda-retry-wrong",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Genda(crate::genda::Ask::RetryWrong))),
    },
    Entry {
        name: "genda-retry-slow",
        aliases: &[],
        help: "cmd.commands.genda-retry-slow",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Genda(crate::genda::Ask::RetrySlow))),
    },
    Entry {
        name: "resume",
        aliases: &[],
        help: "cmd.commands.resume",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Resume)),
    },
    Entry {
        name: "recent-files",
        aliases: &[],
        help: "cmd.commands.recent-files",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::RecentFiles)),
    },
    Entry {
        name: "recent-files-global",
        aliases: &[],
        help: "cmd.commands.recent-files-global",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::RecentFilesGlobal)),
    },
    Entry {
        name: "git-changed",
        aliases: &["changed-files"],
        help: "cmd.commands.git-changed",
        needs: &[],
        params: &[Param::Free("cmd.arg.commit")],
        build: Some(|p| Ok(Command::ChangedFiles(p.arg(0).map(|s| s.to_string())))),
    },
    Entry {
        name: "recent-projects",
        aliases: &[],
        help: "cmd.commands.recent-projects",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::RecentProjects)),
    },
    Entry {
        name: "tutor",
        aliases: &[],
        help: "cmd.commands.tutor",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Tutor)),
    },
    // **The patterns live in the file**, so the command takes none: the
    // front matter's `heading-numbering` list, or the same list in a
    // comment above the first heading. `-off` takes the numbers off by that
    // same list — the way to change it is off, edit, on.
    Entry {
        name: "heading-numbering",
        aliases: &[],
        help: "cmd.commands.heading-numbering",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::HeadingNumbering { on: true })),
    },
    Entry {
        name: "heading-numbering-off",
        aliases: &[],
        help: "cmd.commands.heading-numbering-off",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::HeadingNumbering { on: false })),
    },
    // **N is for the cursor's heading, up and down for a selection**: one
    // level for every heading of a selection keeps what each was to the
    // others, where one N for all of them would flatten them.
    Entry {
        name: "heading-level-up",
        aliases: &[],
        help: "cmd.commands.heading-level-up",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::HeadingLevel(LevelChange::Up))),
    },
    Entry {
        name: "heading-level-down",
        aliases: &[],
        help: "cmd.commands.heading-level-down",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::HeadingLevel(LevelChange::Down))),
    },
    Entry {
        name: "heading-level",
        aliases: &[],
        help: "cmd.commands.heading-level",
        needs: &[],
        params: &[Param::Free("cmd.arg.level")],
        build: Some(|p| {
            Ok(Command::HeadingLevel(LevelChange::To(
                p.number_in(0, 1, 6)?,
            )))
        }),
    },
    Entry {
        name: "help",
        aliases: &["h"],
        help: "cmd.commands.help",
        needs: &[],
        params: &[Param::WordsOr {
            of: HELP_SECTIONS,
            default: None,
            or: "cmd.arg.topic",
        }],
        build: Some(|p| Ok(Command::Help(p.arg(0).map(|w| w.to_string())))),
    },
    Entry {
        name: "export",
        aliases: &["ex"],
        help: "cmd.commands.export",
        needs: &[],
        params: &[
            Param::Words {
                of: EXPORT_FORMATS,
                default: None,
            },
            Param::Options(EXPORT_WORDS),
        ],
        build: Some(|p| {
            Ok(Command::Export {
                format: p.need(0)?.to_string(),
                words: p.arg(1).unwrap_or("").to_string(),
                force: p.force,
            })
        }),
    },
    Entry {
        name: "export-as-preview",
        aliases: &[],
        help: "cmd.commands.export-as-preview",
        needs: &[],
        params: &[Param::Options(PREVIEW_FORMATS)],
        build: Some(|p| {
            Ok(Command::ExportAsPreview {
                words: p.arg(0).unwrap_or("").to_string(),
                force: p.force,
            })
        }),
    },
    Entry {
        name: "diff",
        aliases: &[],
        help: "cmd.commands.diff",
        needs: &[],
        params: &[Param::Path],
        build: Some(|p| Ok(Command::Diff(p.arg(0).map(|s| s.to_string())))),
    },
    Entry {
        name: "diff-report",
        aliases: &[],
        help: "cmd.commands.diff-report",
        needs: &[],
        params: &[Param::Path],
        build: Some(|p| Ok(Command::DiffReport(p.arg(0).map(|s| s.to_string())))),
    },
    // VS Code's 「Select for Compare」 and 「Compare with Selected」, by those
    // names too.
    Entry {
        name: "diff-mark",
        aliases: &["select-for-compare"],
        help: "cmd.commands.diff-mark",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::DiffMark)),
    },
    Entry {
        name: "diff-marked",
        aliases: &["compare-with-selected"],
        help: "cmd.commands.diff-marked",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::DiffMarked)),
    },
    Entry {
        name: "diff-get",
        aliases: &[],
        help: "cmd.commands.diff-get",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::DiffGet)),
    },
    Entry {
        name: "diff-put",
        aliases: &[],
        help: "cmd.commands.diff-put",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::DiffPut)),
    },
    Entry {
        name: "diff-fold",
        aliases: &[],
        help: "cmd.commands.diff-fold",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| Ok(Command::DiffFold(switched(p)))),
    },
    Entry {
        name: "diff-swap",
        aliases: &[],
        help: "cmd.commands.diff-swap",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::DiffSwap)),
    },
    Entry {
        name: "diff-align",
        aliases: &[],
        help: "cmd.commands.diff-align",
        needs: &[],
        params: &[Param::Words {
            of: OFF,
            default: None,
        }],
        build: Some(|p| Ok(Command::DiffAlign(p.arg(0).is_some()))),
    },
    Entry {
        name: "lsp-rename",
        aliases: &[],
        help: "cmd.commands.lsp-rename",
        needs: &[],
        params: &[Param::Free("cmd.arg.new-name")],
        build: Some(|p| Ok(Command::LspRename(p.need(0)?.to_string()))),
    },
    Entry {
        name: "lsp-restart",
        aliases: &[],
        help: "cmd.commands.lsp-restart",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Lsp(crate::editor::LspControl::Restart))),
    },
    Entry {
        name: "lsp-stop",
        aliases: &[],
        help: "cmd.commands.lsp-stop",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Lsp(crate::editor::LspControl::Stop))),
    },
    // helix's names, with `:workspace-exclude` beside them: what a project
    // folder's own programs may do is said once and kept (#1112).
    Entry {
        name: "workspace-trust",
        aliases: &[],
        help: "cmd.commands.workspace-trust",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Lsp(crate::editor::LspControl::Trust(None)))),
    },
    Entry {
        name: "workspace-untrust",
        aliases: &[],
        help: "cmd.commands.workspace-untrust",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Lsp(crate::editor::LspControl::Untrust))),
    },
    Entry {
        name: "workspace-exclude",
        aliases: &[],
        help: "cmd.commands.workspace-exclude",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Lsp(crate::editor::LspControl::Exclude(None)))),
    },
    // Warning: **helix has no such command** (25.07: `hx --health <language>`
    // says what is configured and found, and nothing says what is running).
    // The name follows the `lsp-` family and neovim's `:LspInfo`.
    Entry {
        name: "lsp-info",
        aliases: &[],
        help: "cmd.commands.lsp-info",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::Lsp(crate::editor::LspControl::Info))),
    },
    Entry {
        name: "git-show",
        aliases: &[],
        help: "cmd.commands.git-show",
        needs: &[],
        params: &[Param::Free("cmd.arg.commit")],
        build: Some(|p| Ok(Command::GitShow(p.arg(0).map(|s| s.to_string())))),
    },
    Entry {
        name: "git-diff",
        aliases: &[],
        help: "cmd.commands.git-diff",
        needs: &[],
        params: &[Param::Free("cmd.arg.commit")],
        build: Some(|p| Ok(Command::GitDiff(p.arg(0).map(|s| s.to_string())))),
    },
    Entry {
        name: "git-diff-report",
        aliases: &[],
        help: "cmd.commands.git-diff-report",
        needs: &[],
        params: &[Param::Free("cmd.arg.commit")],
        build: Some(|p| Ok(Command::GitDiffReport(p.arg(0).map(|s| s.to_string())))),
    },
    Entry {
        name: "ruby",
        aliases: &[],
        help: "cmd.commands.ruby",
        needs: &[],
        // **注音 is something you *do* to a word**, and that reading of the
        // name wins the whole name (with `:table`): the three
        // levels went to `:ruby-render`, so this one is only the verb.
        params: &[],
        build: Some(|_| Ok(Command::Ruby)),
    },
    Entry {
        name: "ruby-render",
        aliases: &[],
        help: "cmd.commands.ruby-render",
        needs: &[],
        params: &[Param::Words {
            of: RUBY_LEVELS,
            default: None,
        }],
        build: Some(|p| {
            // The bare word reports, for the reason bare `:render` reports.
            Ok(match p.arg(0) {
                None => Command::ReportRubyLevel,
                Some("off") => Command::SetRubyLevel(crate::editor::Render::Off),
                Some("basic") => Command::SetRubyLevel(crate::editor::Render::Basic),
                _ => Command::SetRubyLevel(crate::editor::Render::Full),
            })
        }),
    },
    Entry {
        name: "ruby-auto",
        aliases: &[],
        help: "cmd.ruby.auto",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::AutoRuby { rare: false })),
    },
    Entry {
        name: "ruby-auto-rare",
        aliases: &[],
        help: "cmd.ruby.auto.rare",
        needs: &[],
        params: &[],
        build: Some(|_| Ok(Command::AutoRuby { rare: true })),
    },
    Entry {
        name: "ruby-html",
        aliases: &[],
        help: "cmd.ruby.html",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| {
            Ok(Command::RenderRuby {
                dialect: Dialect::Html,
                on: switched(p),
            })
        }),
    },
    Entry {
        name: "ruby-typst",
        aliases: &[],
        help: "cmd.ruby.typst",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| {
            Ok(Command::RenderRuby {
                dialect: Dialect::Typst,
                on: switched(p),
            })
        }),
    },
    Entry {
        name: "ruby-markdown",
        aliases: &[],
        help: "cmd.ruby.markdown",
        needs: &[],
        params: &[Param::Words {
            of: SWITCH,
            default: None,
        }],
        build: Some(|p| {
            Ok(Command::RenderRuby {
                dialect: Dialect::Markdown,
                on: switched(p),
            })
        }),
    },
    Entry {
        name: "ruby-format",
        aliases: &[],
        help: "cmd.ruby.format",
        needs: &[],
        params: &[Param::Words {
            of: DIALECTS,
            default: None,
        }],
        build: Some(|p| {
            let name = p.need(0)?;
            let dialect = Dialect::parse_name(name).ok_or(CommandError::InvalidArgument {
                command: "ruby-format",
                value: name.to_string(),
            })?;
            Ok(Command::FormatRuby(dialect))
        }),
    },
    Entry {
        name: "s/pat/rep/",
        aliases: &[],
        help: "cmd.commands.substitute",
        needs: &[],
        params: &[],
        build: None,
    },
];

/// The seven commands the fold **renamed**, and where they went (§5.2.3 ④).
///
/// Only seven, and only because these seven could not be computed. A command
/// that merely moved under a parent kept its spelling, so [`moved_to`] finds
/// it by looking — and goes on finding it if it moves again. `:conflicts` did
/// not keep its spelling: it became `:check-merge`, because the subject is a
/// merge and `:check` is the verb, and no amount of looking turns one string
/// into the other. Aliases are listed beside their names for the same reason
/// the names are: `:bc` was a real thing to type and stopped being one.
/// A short spelling, and the whole line it stands for (#363).
///
/// **The rule**: a full command is folded and says what it does
/// — `:buffer-close`, `:write-quit` — and a shorthand is **its initials**,
/// nothing else. So `:bc` yes, `:bclose` no: a half-short, half-long spelling
/// is neither one thing nor the other, and it is the shape the fold of §5.2.4
/// went to the trouble of removing.
///
/// Kept as an expansion rather than as six more arms in `parse`, so a
/// shorthand cannot drift from the command it is short for: there is one
/// definition of what `:bc` does, and it is `:buffer-close`. The bang comes
/// along for free (`:bc!` is `:buffer-close!`), and so does anything the long
/// form ever grows.
///
/// **Only the ones that name a *line*.** A short spelling of a one-word
/// command is what `Entry::aliases` is for — `:wq` is `write-quit`'s alias
/// and shown in its brackets like every other alias. This table is for
/// the ones that stand for two words, which no alias can express.
///
/// **`bc` and `wa` are aliases**, though the fold retired `bclose` and `wall`
/// on the rule that a leaf keeps its name and the tree says the rest. That is
/// right for the twenty commands a reader meets once; it is wrong for the four
/// typed all day, whose short spellings are in every vi user's fingers. The long spellings still work and still say what they do
/// — these are a second way in, not a rename back.
// Warning: `search` is not here: #419 gave the name to a live command, and a
// signpost may only point *away* from a word nobody can type.
const RENAMED: &[(&str, &str)] = &[
    ("appearance", "theme"),
    // **The short vi spellings**. None of them shares a segment
    // with the name it became, so the search below cannot find them — and
    // `:cy` was worse than unfound: the prefix pass matched `cyanotype` in the
    // theme list and sent a vi hand that wanted the clipboard to the theme
    // switcher. A wrong signpost is worse than none.
    ("buffers", "buffer"),
    ("cf", "yume-annotation"),
    ("conflicts", "check-merge"),
    ("cp", "clipboard-paste"),
    ("cy", "clipboard-yank"),
    // Two answers to one question it did not name; four answers now.
    ("dense", "view-margin"),
    ("di", "clipboard"),
    ("display", "clipboard"),
    ("layout", "vertical"),
    ("horizontal", "vertical"),
    ("ls", "buffer"),
    // **The three that were values of one thing** — the fold they came out of
    // is `:render off|basic|full`, so the thing is what the signpost names.
    ("markup", "render"),
    ("note", "view-punct"),
    ("nowrap", "view-wrap"),
    ("view-wrap-vertical", "view-wrap-height"),
    // **The four that said which side**. Where a panel lives is
    // yumete's to decide now, so `:panel-left` has nothing to point at but
    // the command that opens the thing.
    ("panel-left", "sidebar-explorer sidebar-info"),
    ("panel-right", "sidebar-explorer sidebar-info"),
    ("registers", "clipboard"),
    ("row", "table-jump"),
    ("sidebar", "sidebar-explorer sidebar-info"),
    ("sidebar-left", "sidebar-explorer sidebar-info"),
    ("sidebar-right", "sidebar-explorer sidebar-info"),
    // One command a panel; `:toc` is the outline's.
    ("toc", "sidebar-outline"),
    ("wiki-panel", "sidebar-info"),
    ("sav", "write-as"),
    ("saveas", "write-as"),
    ("source", "render"),
    // **vim's tab walk is the buffer walk here**: a tab is a file. Without
    // these `:tabn` would say it knows no such command. A new tab is a new
    // buffer, `:new`; `:open` takes the file by name.
    ("tabe", "new"),
    ("tabedit", "new"),
    ("tabn", "buffer-next"),
    ("tabne", "buffer-next"),
    ("tabnew", "new"),
    ("tabnext", "buffer-next"),
    ("tabp", "buffer-previous"),
    ("tabprevious", "buffer-previous"),
    // **vim's commands that are yumete's under another name**, in vim's
    // spellings the search would answer with a command that only shares
    // their letters, or with two.
    ("as", "character-info"),
    ("asc", "character-info"),
    ("asci", "character-info"),
    ("ascii", "character-info"),
    ("clos", "quit-window"),
    ("dis", "clipboard"),
    ("displ", "clipboard"),
    ("displa", "clipboard"),
    ("ed", "open"),
    ("edi", "open"),
    ("fil", "info"),
    ("file", "info"),
    ("fol", "view-fold"),
    ("fold", "view-fold"),
    ("hid", "quit-window"),
    ("hide", "quit-window"),
    ("nex", "buffer-next"),
    ("next", "buffer-next"),
    ("previo", "buffer-previous"),
    ("previou", "buffer-previous"),
    ("previous", "buffer-previous"),
    ("ve", "version"),
    ("vis", "open"),
    ("visu", "open"),
    ("visua", "open"),
    ("visual", "open"),
    ("ya", "clipboard-yank"),
    ("view-dense", "view-margin"),
    ("view-preview", "preview"),
    ("wall", "write-all"),
    // One choice now, `off` among the ways.
    ("word-show", "word-mark"),
    ("wysiwyg", "render"),
];

/// **vim's own ex words that no signpost answers.** Each is a vim command (or
/// a spelling of one) that no yumete command does the work of, and whose
/// letters the search in [`moved_to`] would match to something else: `:j` is
/// vim's join, not `:table-jump`; `:marks` lists marks, not the scrollbar's;
/// `:t` copies lines, it does not convert to traditional characters. A vi
/// hand typing one of these meant vim's command, so the answer is the plain
/// 「no such command」: a wrong signpost is worse than none. A vim command
/// that yumete has under another name is in [`RENAMED`] instead (`:fold`,
/// `:next`, `:ed`, `:clos`, `:file`).
const NO_SIGNPOST: &[&str] = &[
    "an",
    "ap",
    "app",
    "appe",
    "appen",
    "append",
    "autoc",
    "bl",
    "bla",
    "br",
    "bre",
    "brea",
    "break",
    "bro",
    "brow",
    "brows",
    "browse",
    "c",
    "ce",
    "cen",
    "cent",
    "chan",
    "chang",
    "change",
    "changes",
    "che",
    "chec",
    "check",
    "cle",
    "clea",
    "com",
    "comm",
    "con",
    "cop",
    "copy",
    "do",
    "fin",
    "find",
    "g",
    "gl",
    "glo",
    "glob",
    "globa",
    "global",
    "hor",
    "hori",
    "horiz",
    "horizo",
    "horizon",
    "horizont",
    "horizonta",
    "if",
    "in",
    "j",
    "jo",
    "joi",
    "join",
    "ju",
    "jum",
    "jump",
    "k",
    "la",
    "lab",
    "lis",
    "list",
    "loc",
    "lock",
    "marks",
    "me",
    "men",
    "menu",
    "mo",
    "mod",
    "mode",
    "python",
    "restart",
    "ret",
    "ru",
    "scr",
    "sl",
    "spe",
    "spel",
    "spell",
    "spelli",
    "spellin",
    "st",
    "sto",
    "stop",
    "swa",
    "swap",
    "t",
    "to",
    "top",
    "v",
    "vim",
    "win",
    "wind",
    "windo",
    "z",
];

/// Where a word that is not a command went, if it went anywhere (#283).
///
/// **The point of folding a table into a tree is that the leaves keep their
/// names**, so most of this is a search rather than a record: `bands` is still
/// spelled `bands`, one level down, and the way to find that out is to look
/// for it. What cannot be looked up is a rename, and those are in [`RENAMED`].
///
/// A prefix is tried only when nothing matches whole — `:prog` was a real
/// spelling of a real command until the fold, and answering it with
/// `:count-progress` is the difference between a signpost and a shrug. Three
/// answers at most: past that the word is too vague to be pointing anywhere.
fn moved_to(word: &str) -> Option<String> {
    if NO_SIGNPOST.contains(&word) {
        return None;
    }
    if let Some((_, to)) = RENAMED.iter().find(|(from, _)| *from == word) {
        // **A name may have become two.** `:layout` was one command with a
        // direction for an argument, and the two directions are each a thing
        // now, so the signpost names both rather than picking one.
        let each: Vec<String> = to
            .split_whitespace()
            .map(|one| format!("`:{one}`"))
            .collect();
        return Some(each.join(" "));
    }
    let under = |matches: fn(&str, &str) -> bool| -> Vec<String> {
        let mut found = Vec::new();
        for entry in COMMANDS {
            // **A name's own segments are looked in too** (#368). `dense` is
            // not a word after a command any more, it is half of one —
            // `:view-dense` — and 「where did `:dense` go」 is the same
            // question it always was.
            if entry
                .name
                .split('-')
                .skip(1)
                .any(|part| matches(part, word))
            {
                found.push(format!("`:{}`", entry.name));
                continue;
            }
            for param in entry.params {
                for w in param.words().unwrap_or_default() {
                    if matches(w.name, word) {
                        found.push(format!("`:{} {}`", entry.name, w.name));
                    }
                }
            }
        }
        found
    };
    let names_only = |matches: fn(&str, &str) -> bool| -> Vec<String> {
        COMMANDS
            .iter()
            .filter(|entry| {
                entry
                    .name
                    .split('-')
                    .skip(1)
                    .any(|part| matches(part, word))
            })
            .map(|entry| format!("`:{}`", entry.name))
            .collect()
    };
    let under_names_only = names_only;
    let mut found = under(|name, word| name == word);
    if found.is_empty() {
        // **Only a name's own segments are matched by prefix**.
        // An exact hit on a *value* is a real answer — 「where did `:cyanotype`
        // go」 is `:theme cyanotype` — but a prefix hit on one is a
        // coincidence: `:cy` must not come back 「你要的是 `:theme cyanotype`」
        // when it was `:clipboard-yank`. Two letters will prefix something
        // in a long enough word list every time, and a signpost pointing the
        // wrong way is worse than a shrug.
        found = under_names_only(|name, word| name.starts_with(word));
    }
    // Warning: **同一個去處只說一遍**：`:s` 不許答「你要的是 `:convert s`
    // `:convert s`」。`:convert` 的兩個位置參數用的是
    // 同一張詞表（`SIDES`，「從哪一種轉到哪一種」），於是 `s` 在同一條命令上命中
    // 兩次。Warning: **去重要在數數之前**：底下那個「超過三個就別猜了」數的是**幾個去
    // 處**，不是幾次命中。
    found.dedup();
    // **A family's head stands for the family**: `preview` is a
    // segment of `:preview-window` and its two siblings too, and naming
    // `:preview` says where all four are.
    let heads = found.clone();
    found.retain(|one| {
        !heads
            .iter()
            .any(|head| head != one && one.starts_with(&format!("{}-", head.trim_end_matches('`'))))
    });
    if found.is_empty() || found.len() > 3 {
        return None;
    }
    Some(found.join(" "))
}

/// The commands whose name or alias starts with what has been typed.
///
/// An empty prefix lists everything, which is what makes `:` on its own a menu
/// rather than a guess. A prefix that is already a whole command still lists it,
/// so the help stays visible while the arguments are typed.
/// One row of the top level, however it was reached.
fn one_row(e: &'static Entry) -> Choice {
    Choice {
        name: e.name,
        family: None,
        needs: e.needs,
        alias: (!e.aliases.is_empty()).then(|| e.aliases.join(" ")),
        // **Among the aliases too.** `:table-jump` has no alias of its own and
        // no other *name* starts with `ro`, so the shortest walk over names
        // alone would offer `(ro)` — while `ro` is `:readonly`'s declared alias,
        // and an exact alias beats a prefix in `resolve`. The menu must not
        // promise a spelling that does something else.
        short: shortest(
            e.name,
            COMMANDS
                .iter()
                .filter(|c| c.name != e.name)
                .flat_map(|c| std::iter::once(c.name).chain(c.aliases.iter().copied())),
        ),
        help: e.help,
        leading: ":",
        under: String::new(),
        note: None,
    }
}

/// The commands whose name carries the typed word as **a later part of its
/// own name** — `panel` finds `yume-panel`.
///
/// A command's name is a path of hyphen-separated words, which is already how
/// the menu derives its families, and a reader who types one of those words
/// means that word wherever it stands. [`complete`] answers the prefix, which
/// is the question 「I am typing this name」; this answers 「there is a `panel`
/// in there somewhere」, and the caller puts these after the prefix rows so
/// they are drawn as the guesses they are.
///
/// Searching `:panel` has to find `:yume-panel`. The guess layer below this
/// one is scored, and `panel` is a low-information word in this table — it
/// stands in `panel-left`, `panel-right` and both of their explanations — so
/// `yume-panel` would never clear [`crate::lookfor::SURE_ENOUGH`]. A word in a name is not a thing to
/// score: it is there or it is not.
///
/// The first part is skipped: that one is [`complete`]'s, and offering it here
/// would list every prefix match twice.
pub fn by_segment(line: &str) -> Vec<Choice> {
    let typed = line.strip_prefix(':').unwrap_or(line);
    // Only while a bare name is being typed — a line with a space on it is
    // asking about an argument, and the walk below answers that.
    if typed.is_empty() || typed.contains(' ') {
        return Vec::new();
    }
    COMMANDS
        .iter()
        .filter(|e| {
            e.name
                .split('-')
                .skip(1)
                .any(|part| part.starts_with(typed))
        })
        .map(one_row)
        .collect()
}

/// **Where the terminal's part of a shell line starts**, or `None`
/// when the line is not one. The verbs are `!` and the five words that hand a
/// line to the terminal: `!ls` gives 1, `pipe sort` gives 5. A word still
/// being typed (`pipe` with no space after it) is not a verb yet.
pub fn shell_start(line: &str) -> Option<usize> {
    const VERBS: &[&str] = &[
        "run-shell-in-buffer",
        "pipe",
        "pipe-before",
        "pipe-after",
        "pipe-to",
    ];
    let lead = line.len() - line.trim_start().len();
    let body = &line[lead..];
    if body.starts_with('!') {
        return Some(lead + 1);
    }
    let (word, _) = body.split_once(char::is_whitespace)?;
    // By the parser's rule: `:pip sort` runs `:pipe`,
    // so it is a shell line too.
    let named = entry_named(word)?.name;
    VERBS.contains(&named).then(|| lead + word.len() + 1)
}

/// **vim's `!` in a `:!` line** (`:help :!`): every `!` stands for
/// the previous shell command, and `\!` is a `!` of its own. `None` when there
/// is a `!` to replace and no previous command to replace it with.
pub fn expand_bang(line: &str, previous: Option<&str>) -> Option<String> {
    let mut out = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'!') => {
                chars.next();
                out.push('!');
            }
            '!' => out.push_str(previous?),
            c => out.push(c),
        }
    }
    Some(out)
}

/// **The commands a writer types every day**: the menu lists them first, then
/// every other, each group in alphabetical order. A family's head stands for
/// its family (`recent-`, and `write` for `write-all` and the rest).
pub const COMMON: &[&str] = &[
    "buffer",
    "count",
    "exit",
    "export",
    "goto",
    "help",
    "open",
    "preview",
    "quit",
    "recent-",
    "replace",
    "search",
    "settings",
    "sidebar-outline",
    "theme",
    "vertical",
    "write",
];

/// Whether `name` is one of [`COMMON`] or of a common family.
///
/// **Only a one-word name heads a family**, as in the menu's fold: `write`
/// stands for `write-all`, while `sidebar-outline` is one member of the
/// `sidebar-` family and stands for nothing under it.
pub fn is_common(name: &str) -> bool {
    COMMON.iter().any(|head| match head.strip_suffix('-') {
        Some(stem) => name.starts_with(stem) && name[stem.len()..].starts_with('-'),
        None => {
            name == *head
                || (!head.contains('-')
                    && name
                        .strip_prefix(head)
                        .is_some_and(|rest| rest.starts_with('-')))
        }
    })
}

/// **The order of the menu's top level**: the command whose name or short
/// name is exactly what was typed first (`:e` is `:open`, so the grey guess
/// never reads `:exit`), then the common commands, then the rest, each
/// alphabetical by name (`!command` as `command`).
fn in_menu_order(typed: &str, found: &mut [&Entry]) {
    found.sort_by_cached_key(|e| {
        let named = !typed.is_empty() && (e.name == typed || e.aliases.contains(&typed));
        (
            !named,
            !is_common(e.name),
            e.name.trim_start_matches('!').to_lowercase(),
        )
    });
}

pub fn complete(prefix: &str) -> Vec<Choice> {
    complete_at(prefix).1
}

/// The same, and where in the line the offered word would go.
///
/// The offset is what lets a completion replace **the word being typed** rather
/// than the whole line: `:yume sch` has to become `:yume-scheme`, not `scheme`.
pub fn complete_at(line: &str) -> (usize, Vec<Choice>) {
    complete_within(line, true)
}

/// The same, saying whether the families are folded (#369).
///
/// **The menu folds and the search does not.** `::` looks for a word anywhere
/// in the list, and a list that had hidden eleven of twelve `view-…` behind
/// their head would answer 「没有『密排』這種東西」 about a command that is
/// three keystrokes away.
/// [`complete_within_stripped`], with the start counted in the caller's own
/// line: the range and the `:` it strips are put back, or a
/// caller slicing its line at the answer cut into `:12s#漢` mid-character and
/// panicked on every frame.
fn complete_within(line: &str, folding: bool) -> (usize, Vec<Choice>) {
    let colon = usize::from(line.starts_with(':'));
    let range = rows_before_a_substitution(&line[colon..]).unwrap_or(0);
    let (start, choices) = complete_within_stripped(line, folding);
    (start + colon + range, choices)
}

fn complete_within_stripped(line: &str, folding: bool) -> (usize, Vec<Choice>) {
    let line = line.strip_prefix(':').unwrap_or(line);
    // **範圍不算名字的一部分**：`:%s/` 和 `:s/` 一樣畫得出那一行。
    //
    // 替換那一條在表上叫 `s/pat/rep/`，而選單是拿打出來的那個詞去比前綴的——
    // 不去掉範圍的話，`%s/` 比不上 `s/pat/rep/`，整扇面板空着。範圍是 `:%s`、`:1-40s`、
    // `:1,40s` 這幾種寫法，它們說的是「改哪幾行」，不是命令叫什麼。
    //
    // Warning: **只在前綴真的是一個範圍的時候剝**：`:set` 的 `s` 後面没有分隔符，
    // 被 [`parse_substitution`] 擋在外面，這裏同理只認「範圍 ＋ `s` ＋ 分隔符」。
    let line = match rows_before_a_substitution(line) {
        Some(at) => &line[at..],
        None => line,
    };
    // **替換打到一半仍舊是替換**。表上那一條叫 `s/pat/rep/`，而選單比的是前綴：
    // `s/` 比得上，`s/xa` 比不上——打到第三個字符，整扇面板就空了，再往下猜還猜出
    // 個 `:syntax` 來。斜杠一出現，名字就定了。
    let line = match line.starts_with("s/") {
        true => "s/",
        false => line,
    };
    // Where each word starts, and the word itself. A line ending in a space is
    // asking about a *new* word, not still about the last one.
    let mut words: Vec<(usize, &str)> = Vec::new();
    let mut at = 0;
    for part in line.split(' ') {
        if !part.is_empty() {
            words.push((at, part));
        }
        at += part.len() + 1;
    }
    let starting_new = line.is_empty() || line.ends_with(' ');
    let (mut start, mut typed) = if starting_new {
        (line.len(), "")
    } else {
        words.pop().unwrap_or((0, ""))
    };
    // **A setting's name is the whole of the rest**, as `:settings` reads it:
    // the panel's name for it may hold spaces (`first-line indent`), and a
    // space typed inside it is not the start of another argument.
    if let Some(&(_, head)) = words.first() {
        if entry_named(head).is_some_and(|e| matches!(e.params, [Param::Settings]))
            && (words.len() > 1 || !typed.is_empty())
        {
            if let Some(&(at, _)) = words.get(1) {
                (start, typed) = (at, &line[at..]);
            }
            words.truncate(1);
        }
    }

    // Fold each family into its head until something has narrowed it (#369).
    //
    // **Derived, never declared.** A command's name says which family it is
    // in — `view-dense` is under `view` because that is how it is spelled —
    // so the menu reads the levels off the names and there is still exactly
    // one place a command says what it is called. Typing as far as a family's
    // head opens it; `:view-dense` typed straight through never sees a fold
    // at all, because nothing about parsing changes.
    fn fold(typed: &str, mut choices: Vec<Choice>) -> Vec<Choice> {
        fn head_of(name: &str) -> &str {
            name.split('-').next().unwrap_or(name)
        }
        fn child_of(head: &str, name: &str) -> bool {
            name.len() > head.len() + 1
                && name.starts_with(head)
                && name.as_bytes()[head.len()] == b'-'
        }
        // **Only the names at the top level.** What the deep fallback finds
        // is a *word* under some command — `:vert` reaches `vertical`
        // and `help vertical`, two different things that happen to share a
        // spelling — and folding those together would answer one question
        // with the other.
        //
        // **Nor what was found by a shortcut**. `:x` reaches
        // `write-quit-all` through its `xa`, and counted as a `write-` match
        // it would fold into a bare `write-` row that sorts above `:exit` — so
        // `:x` and Tab would write `:write-`. A row reached by its shortcut is
        // not reached through its family, and stands as itself.
        //
        // **Nor a common command inside a family**: `sidebar-outline` is
        // typed every day, so it stands with the other common ones and the
        // `sidebar-` row counts the rest.
        let common_member = |c: &Choice| c.name.contains('-') && COMMON.contains(&c.name);
        let by_name =
            |c: &Choice| c.under.is_empty() && c.name.starts_with(typed) && !common_member(c);
        let mut counted: Vec<(&str, usize)> = Vec::new();
        for c in choices.iter().filter(|c| by_name(c)) {
            let head = head_of(c.name);
            match counted.iter_mut().find(|(h, _)| *h == head) {
                Some((_, n)) => *n += 1,
                None => counted.push((head, 1)),
            }
        }
        // **A fold is for choosing between families.** Once what is typed
        // has narrowed the list to one of them there is nothing left to
        // choose, so `:b` opens `buffer-…` rather than making a reader type
        // the other five letters to see what they already know is there.
        //
        // **A stem with one command under it is still a stem**: `markdown-`
        // will have more. It names a
        // group whether or not it has grown one yet, and a list that spelled
        // it out today would change shape the day it does.
        let a_family = |head: &str, n: usize| {
            // **A family member is `head-…`, not merely a name that begins
            // the same way**: `shot` starts with `sh` and is no relation.
            n > 1 || COMMANDS.iter().any(|e| child_of(head, e.name))
        };
        let folded: Vec<&str> = counted
            .iter()
            .filter(|(head, n)| {
                a_family(head, *n) && counted.len() > 1 && !typed.starts_with(*head)
            })
            .map(|(head, _)| *head)
            .collect();
        if folded.is_empty() {
            return choices;
        }
        // Which families have a head that is a command in its own right —
        // asked before the walk, because it decides how the row is spelled.
        let heads: Vec<&str> = choices
            .iter()
            .filter(|c| {
                c.under.is_empty() && folded.contains(&head_of(c.name)) && c.name == head_of(c.name)
            })
            .map(|c| c.name)
            .collect();
        let mut out: Vec<Choice> = Vec::with_capacity(choices.len());
        let mut standing: Vec<&str> = Vec::new();
        for c in choices.drain(..) {
            let head = head_of(c.name);
            if !by_name(&c) || !folded.contains(&head) {
                out.push(c);
                continue;
            }
            if standing.contains(&head) {
                continue;
            }
            let under = counted
                .iter()
                .find(|(h, _)| *h == head)
                .map_or(0, |(_, n)| *n);
            // **A family whose head is a command of its own stands as itself**:
            // `:table` is a command, and a row saying 「and twelve more」 beside
            // it is more use than one that says only 「twelve」. A head that is
            // merely a prefix keeps its hyphen, because `view` alone is not
            // something anybody can type.
            let its_own = heads.contains(&head);
            match c.name == head {
                true => {
                    standing.push(head);
                    out.push(Choice {
                        // Warning: **「還有零個」不是一句話**。`under`
                        // 數的是**篩過之後**還剩幾條，所以打到只剩它自己的時候
                        // （`:w` 只配得中 `:count`）這一格是 0，而那一行畫出來是
                        // 「:count (wc) +0」。没有別的了就別說。
                        family: (under > 1).then(|| under - 1),
                        ..c
                    });
                }
                false if its_own => out.push(c),
                false => {
                    standing.push(head);
                    out.push(Choice {
                        name: &c.name[..head.len() + 1],
                        family: Some(under),
                        // **A stem is nobody's name**, so it carries nobody's
                        // spellings: `view-w` is `view-wrap`'s shortest, and
                        // printing it beside `view-` would offer it for the
                        // twelve.
                        alias: None,
                        short: None,
                        ..c
                    });
                }
            }
        }
        // **A shortcut is not a line of its own**: `sb` `sw` `sp` `rb` `rw` `rp`
        // show as aliases in their commands' brackets, since lines of their own
        // would push the menu past what the first page holds. A shortcut is
        // still found: typing it matches
        // its command, which then stands as its full row with it in brackets.
        out
    }

    // The first word names a command; every word after it walks down what that
    // command says may follow — which is the same walk whether those words are
    // arguments or subcommands, because they are the same thing.
    // One row of the top level, however it was reached.
    let row = one_row;
    let mut choices: Vec<Choice> = match words.first() {
        None => {
            let mut found: Vec<&Entry> = COMMANDS
                .iter()
                .filter(|e| {
                    e.name.starts_with(typed) || e.aliases.iter().any(|a| a.starts_with(typed))
                })
                .collect();
            in_menu_order(typed, &mut found);
            found.into_iter().map(row).collect()
        }
        // **The same walk the parser walks** (§5.2.2 fault 1): `walk` resolves
        // the head by prefix and picks each word below it the same way, so the
        // menu answers `:tab ` exactly as it answers `:table `.
        //
        // And a miss is an empty list rather than a `return`, because the
        // fallback below is what answers a word this level does not know — the
        // early return took `:vert` and #223's deep search out with it.
        Some(_) => match walk(&words) {
            None => Vec::new(),
            Some(param) => match param.words() {
                Some(list) => list
                    .iter()
                    // **The note is searched too** (#291): the tag is what gets
                    // written, and 「冰雪」 is what the reader knows. Typing it
                    // needs 中文 on the command line, which a Shift tap gives.
                    .filter(|w| {
                        (w.name.starts_with(typed)
                            || note_for(param, w).is_some_and(|n| n.contains(typed)))
                            && word_fits(&words, w)
                    })
                    .map(|w| Choice {
                        name: w.name,
                        family: None,
                        needs: w.needs,
                        alias: None,
                        short: shortest(w.name, list.iter().map(|o| o.name)),
                        help: w.help,
                        leading: "",
                        under: String::new(),
                        note: note_for(param, w),
                    })
                    .collect(),
                // A path or free text is the caller's business; there is
                // nothing here to offer but the placeholder, which is help
                // rather than a completion.
                None => match param {
                    Param::Free(what) => vec![Choice {
                        name: "",
                        family: None,
                        needs: &[],
                        alias: None,
                        short: None,
                        help: what,
                        leading: "",
                        under: String::new(),
                        note: None,
                    }],
                    _ => Vec::new(),
                },
            },
        },
    };
    // Nothing at this depth knows that word — so look for it deeper (#223).
    // `:vert` is answered with `:vertical`, and `:yume ling` with
    // `scheme lingming`, because in both the reader named the leaf and not the
    // path. Guarded on an empty result rather than merged into it: a word that
    // *does* name something here has been answered already.
    if !typed.is_empty() && walk(&words).is_some_and(|p| matches!(p, Param::Settings)) {
        choices.extend(settings_by_name(typed));
    }
    let reached_for = choices.is_empty() && !typed.is_empty();
    if reached_for {
        choices = match words.first() {
            None => {
                // **A name's later segments are looked in too** (#373).
                // `discover` is not a word after a command any more, it is the
                // second half of one — `:word-discover` — and the reader who
                // typed it names the thing just as plainly. Flattening the tree
                // (#368) moved these words into names, so this fallback looks
                // there.
                let mut out: Vec<Choice> = COMMANDS
                    .iter()
                    .filter(|e| {
                        e.name
                            .split('-')
                            .skip(1)
                            .any(|part| part.starts_with(typed))
                    })
                    .map(row)
                    .collect();
                out.extend(deep_from_root(typed));
                out
            }
            // **A command's own parameters are all there is below it.** The
            // other levels are in the names, so what
            // `:vert` reaches from inside a command is that command's words
            // and nothing further down (#368).
            Some(_) => Vec::new(),
        };
    }

    // A word that is *finished* also says what may follow it. Nothing is
    // promoted for a half-typed word: `:yu` is still a question about which
    // command, and answering it with a list of the input method's verbs would
    // be answering a question nobody asked.
    if !typed.is_empty() {
        let below = match words.first() {
            None => COMMANDS
                .iter()
                .find(|e| e.name == typed || e.aliases.contains(&typed))
                .and_then(|e| e.params.first().map(|p| children(e.name, p))),
            // **A word is a value, and a value has nothing under it.** The
            // levels are in the names.
            Some(_) => None,
        };
        choices.extend(below.unwrap_or_default());
    }
    // Only the top level folds: below it the walk is already inside one
    // command, and what it offers is that command's own words.
    // **What the fallback found is not a family listing** (#373): `:punct`
    // reaches `check-punct` and `view-punct`, two particular commands that
    // happen to share a word, and folding them into `check-` and `view-` would
    // answer the question with the two families they came from.
    if folding && !reached_for && words.is_empty() {
        choices = fold(typed, choices);
    }
    // **What was typed in full comes first**, so Tab completes to it: `:x`
    // is `exit`'s whole spelling, and `write-quit-all` (`xa`) only begins with
    // it. Its own words, promoted beneath it above, stay where they are.
    if words.is_empty() && !typed.is_empty() {
        let exact = |c: &Choice| {
            c.under.is_empty()
                && COMMANDS
                    .iter()
                    .any(|e| e.name == c.name && (e.name == typed || e.aliases.contains(&typed)))
        };
        if let Some(at) = choices.iter().position(exact) {
            let row = choices.remove(at);
            choices.insert(0, row);
        }
    }
    (start, choices)
}

/// Every command and every word under it, as one flat list (#224).
///
/// `complete` answers *what starts with this*; `::` asks *what does this*, and
/// that question has no prefix to walk down — the reader typed 排序 and the
/// answer is `:table-sort`, which shares not one letter with it. So the search
/// needs the whole tree at once, each row carrying the path that has to be
/// typed to reach it, and ranks it by what it says rather than how it is
/// spelled.
///
/// The top level first, then everything below it shallowest-first, so a tie in
/// the ranking falls out as the shorter command.
pub fn all_choices() -> Vec<Choice> {
    let mut out = complete_within("", false).1;
    out.extend(deep_from_root(""));
    out
}

/// What the command on this line needs before it can do anything.
///
/// The *deepest* word that says so: `:table-rules` needs a table because
/// `rules` says it, and `:yume-annotation` needs a 碼表 because `annotation`
/// does.
/// Walked from the same table the completion walks, so a prerequisite is
/// declared once and shown, said and satisfied from the one declaration.
pub fn needs_of(line: &str) -> &'static [Need] {
    let line = line.strip_prefix(':').unwrap_or(line);
    let words: Vec<&str> = line.split_whitespace().collect();
    let Some(head) = words.first() else {
        return &[];
    };
    // The same prefix rule the parser uses, so `:h on` is answered about
    // `hanging` and not about nothing.
    let Some(entry) = entry_named(head) else {
        return &[];
    };
    let mut needs = entry.needs;
    // The **deepest** word that says so, which is now a parameter's rather
    // than a subcommand's: `:table-rules` needs a table because the command
    // says it, and a value may add one of its own.
    for (at, word) in words[1..].iter().enumerate() {
        let Some(list) = entry.params.get(at).and_then(Param::words) else {
            break;
        };
        let Some(found) = pick(word, list) else { break };
        if !found.needs.is_empty() {
            needs = found.needs;
        }
    }
    needs
}

/// What may follow the words already on the line, or `None` if they name
/// nothing.
/// **這個詞在這一行上作不作數。**
///
/// 一張靜態的詞表答的是「這一格收哪些詞」，而 `:convert` 的第二格收哪些詞
/// **取決於第一格**：opencc 裝着 `t2jp.json` 與 `jp2t.json`，**没有
/// `s2jp.json`**（opencc 1.4.2 的 config 目錄裏數過）。靜態的表會讓 `:convert s`
/// 的選單列出一個它自己會拒絕的 `jp`——§5.2.2 那條「幫助提供了一個命令不收的參數」。
///
/// 判準從 [`crate::convert::destinations`] 來，而那一支是從 `plan` 算出來的：
/// **選單與命令永遠說同一句話**，不是第二份手抄的表。
fn word_fits(words: &[(usize, &str)], w: &Word) -> bool {
    let Some((_, head)) = words.first() else {
        return true;
    };
    if entry_named(head).map(|e| e.name) != Some("convert") || words.len() != 2 {
        return true;
    }
    // Warning: **第一個詞可能是簡寫。** 選單自己印的就是簡寫（`:con h ` ＝
    // `:convert hk `），所以這裏也得照 `shortest` 那條規矩按前綴認一次，
    // 認不出唯一的一個就全放行。
    let Some((_, said)) = words.get(1) else {
        return true;
    };
    let Some(from) = Side::parse(said).or_else(|| {
        let mut hit = Side::ALL.into_iter().filter(|s| s.word().starts_with(said));
        hit.next().filter(|_| hit.next().is_none())
    }) else {
        return true;
    };
    crate::convert::destinations(from)
        .iter()
        .any(|(to, _)| to.word() == w.name)
}

fn walk(words: &[(usize, &str)]) -> Option<&'static Param> {
    let (_, head) = words.first()?;
    let entry = entry_named(head)?;
    // **A command's parameters are read by position** (#368): the words after
    // `:theme` are its first and its second, not a path down a tree, so what
    // may stand in the next slot is what the next slot declares.
    param_at(entry, words.len() - 1)
}

/// The parameter in slot `at`: by position, and past the last an `Options`
/// one again, since it takes words in any number.
fn param_at(entry: &'static Entry, at: usize) -> Option<&'static Param> {
    entry.params.get(at).or_else(|| {
        entry
            .params
            .last()
            .filter(|p| matches!(p, Param::Options(_)))
    })
}

/// Does a line the **documents** print name something the editor has?
///
/// Not `parse`: no argument is evaluated and nothing is run, so a line that is
/// merely impossible at this moment — `:w` with no file, `:table-rules` with no
/// table — still answers yes. It settles the one question a manual can get
/// wrong all by itself, 「有没有這條命令，它收不收後面這幾個字」, by walking
/// the same `resolve` / `pick` rule the parser walks.
///
/// The **first word it cannot place** comes back, so a document that has gone
/// stale names the word rather than the line. Walking stops where the words
/// stop: under a path or free text what follows is the writer's own text, not
/// this table's vocabulary.
/// **這一行打到一半，看得見嗎**。
///
/// `None` ＝ 看不見：絕大多數命令都是這一種。白名單眼下只有 `:theme <名字>`。
///
/// Warning: **只認「解析得出 `Theme{name: Some(_)}`」那一種**。`:theme` 裸着是報告，
/// `:theme dark` 是明暗（那一支還原起來是另一件事），都不預覽——寧可少預覽一
/// 條，也不要在一條回不去的命令上先跑一遍。
pub fn preview_of(line: &str) -> Option<crate::editor::Shown> {
    match parse(line) {
        Ok(Command::Theme {
            name: Some(name),
            mood: None,
        }) => Some(crate::editor::Shown::Theme(name)),
        _ => None,
    }
}

/// **還在打命令名嗎**——猜與不猜、說明說誰的事，都問這一句。
///
/// 不是的有三種，每一種都不是「名字打了一半」：
///
/// - **有空格了**：後面是參數，而參數是檔名、主題名、欄號。`:w draft` 按 ⇥
///   要留着 `draft`，當成名字去猜就成了 `:w indent-width`。
/// - **替換的那個形狀**（`s/`、`%s/`、`1-40s/`）：斜杠後面是式子。`:s/xa` 當成
///   名字去猜，配出來的是 `:syntax`——而按下 Enter 根本不會跑 syntax。
/// - **`!`、`/`、`?` 開頭**：整行交給別人，名字的事到第一個字符就結束了。
pub fn still_naming(line: &str) -> bool {
    // Warning: **右邊不許 trim**（寫的時候當場撞的）。`:ruby ` 末尾那一個空格正是
    // 「名字打完了，現在挑參數」的信號——剪掉它，`:ruby ` 和 `:ruby` 就成了同
    // 一回事，而那兩個時刻面板該說的話不一樣。
    let line = line.strip_prefix(':').unwrap_or(line).trim_start();
    if line.is_empty() {
        return true;
    }
    if line.starts_with(['!', '/', '?']) || line.contains(' ') {
        return false;
    }
    let head = line.split_whitespace().next().unwrap_or("");
    !(head.starts_with("s/") || rows_before_a_substitution(line).is_some())
}

/// **按下 Enter 會做什麼**，給面板上面那一段用。
///
/// 命令行上打任何東西的時候，上方那一段說明都忠實反映按下 Enter 會發生什麼，而
/// 不是**單子上第一條**的說明：那樣的話剛按下 `:` 什麼都没打，它說的是 `:cd` 的事，
/// 而按下 Enter 什麼都不會發生；打了一個不存在的命令，它照樣說着別人的事。
///
/// `Err(None)` ＝ 什麼都没打，`Err(Some(名字))` ＝ 没有這個命令。
pub fn about_the_line(line: &str) -> Result<Described, Option<String>> {
    let line = line.strip_prefix(':').unwrap_or(line).trim();
    if line.is_empty() {
        return Err(None);
    }
    // 這兩種在名字拆分之前就被攔下來，所以也要在這裏自己答一次。
    if line.starts_with('!') {
        return Ok(Described {
            help: "cmd.commands.shell",
            word: None,
            wrong: None,
            spelt: None,
            needs: &[],
        });
    }
    let head = line.split_whitespace().next().unwrap_or("");
    let shaped =
        rows_before_a_substitution(line).is_some() || head == "s" || head.starts_with("s/");
    if shaped {
        // **旗標逐個寫出來，自成一行**。`word` 這一格的本意
        // 正是「命令的說明之外再加一行」，而替換没有參數詞表可挑，這一行就歸它。
        // 說明那一句（範圍與分隔符都在裏面）一個字不動。
        return Ok(Described {
            help: "cmd.commands.substitute",
            word: Some("cmd.substitute.flags"),
            wrong: None,
            spelt: None,
            needs: &[],
        });
    }
    let Some(e) = entry_named(head) else {
        return Err(Some(head.to_string()));
    };
    let mut said = Described {
        help: e.help,
        word: None,
        wrong: None,
        spelt: match e.aliases.is_empty() {
            true => None,
            false => Some(e.aliases.join(" ")),
        },
        needs: e.needs,
    };
    // **參數打全了就說那個詞的事**。
    //
    // 打了 `:ruby` 加空格，按下回車觸發的是裸命令，不是第一個參數（off）。所以
    // 末尾那個空格**不算**挑了一個詞——`split_whitespace` 自己就不數它，於是 `:ruby ` 說的是裸 `:ruby`
    // 的事，`:ruby off` 纔說 `off` 的事。
    //
    // 參數不是一張詞表的（`:view-wrap-width 10` 那個數目）就停下來，說命令自己的事：
    // 那時候單子上一條都配不中，而那一句仍舊是按下 Enter 會發生的事。
    for (at, word) in line.split_whitespace().skip(1).enumerate() {
        let Some(param) = param_at(e, at) else { break };
        let Some(list) = param.words() else { break };
        let helix =
            || word_from_helix(e.name, word).and_then(|name| list.iter().find(|w| w.name == name));
        match pick(word.trim_end_matches('!'), list).or_else(helix) {
            // **命令的說明留着，參數的說明加在它下面**：一支函數和它的一個參數
            // 是兩句話，不是一句換掉另一句。
            Some(w) => {
                said.word = Some(w.help);
                said.needs = w.needs;
                said.spelt = None;
            }
            // Warning: **`WordsOr` 的詞表配不中不是錯**。那一種
            // 參數的全部意思就是「詞表之外還收別的」——`:view-wrap-width 40` 的 40、
            // `:indent 4` 的 4、`:theme 某個名字`——配不中就落到命令自己的解析器上。
            // 上面那一段的本意寫着「參數不是一張詞表的就停下來」，可 `Param::words()`
            // 對 `Words` 和 `WordsOr` 都交得出一張表，不在這裏停的話，面板上寫着
            // 「view-wrap：不認得『40』」，而按下 Enter 是「寫到 40 欄寬」。
            // **說的和做的不是一回事，而這一行存在的理由就是提前說出做的那件事。**
            None if param.takes_others() => break,
            // 這張表不認得這個詞——按下 Enter 報的就是這一句，提前說出來。
            None => {
                said.wrong = Some(refusal(e.name, word, Some(Wants::WordsOf(at))));
                said.word = None;
                break;
            }
        }
    }
    Ok(said)
}

/// What [`about_the_line`] found: enough to describe it, and nothing else.
///
/// **一條命令像一支函數**：`help` 是它的說明，`word` 是
/// 挑中那個參數的說明，`wrong` 是打錯了的時候的診斷。面板上面那一段就是這三樣
/// 疊起來——說明、參數、哪裏不對。
pub struct Described {
    /// The message tag for its one-line description.
    pub help: &'static str,
    /// **挑中那個參數自己的說明**，命令的說明之外再加一行。
    ///
    /// 兩樣都說：`:ruby` 的說明是「函數」的，`off` 的說明是「參數」的。
    pub word: Option<&'static str>,
    /// **打了一個這條命令不認得的詞**——按下 Enter 會報的正是這一句。
    ///
    /// 不說的話，說明就和按下 Enter 的真實行為對不上。
    pub wrong: Option<String>,
    /// Its other spellings, joined — `bc bclose`.
    pub spelt: Option<String>,
    /// What it cannot run without.
    pub needs: &'static [Need],
}

pub fn names_something(line: &str) -> Result<(), String> {
    let line = line.strip_prefix(':').unwrap_or(line);
    let mut words = line.split_whitespace();
    let Some(head) = words.next() else {
        return Err(String::from(":"));
    };
    // The two the parser reaches **before** the name split, and so the two the
    // table cannot hold under a word: `:!make` takes the whole rest of the line,
    // and the substitution's entry is named for its shape, `s/pat/rep/`. The
    // documents call the second one `:s`, which is what a reader types.
    if head == "s" || head.starts_with("s/") || head.starts_with('!') {
        return Ok(());
    }
    let Some(entry) = entry_named(head) else {
        return Err(head.to_string());
    };
    // **A subcommand written with a space is not a spelling either.** The same
    // rule the command line keeps, so that a document cannot teach `:wiki
    // panel` and be told it names something.
    let after = line.trim_start().strip_prefix(head).unwrap_or("");
    if let Some(CommandError::MeansTheHyphenatedOne { word, .. }) =
        means_the_hyphenated_one(entry, after)
    {
        return Err(format!("{} {word}", entry.name));
    }
    for (at, word) in words.enumerate() {
        // **A command that declares nothing takes nothing.** The parser says
        // so already (`CommandError::TakesNoArgument`), and this walk has to
        // say the same, or a document can print `:table off` — a spelling the
        // editor refuses — and be told it names something (when
        // the three levels left `:table` for `:table-render`).
        if entry.params.is_empty() {
            return Err(format!("{} {word}", entry.name));
        }
        let Some(list) = param_at(entry, at).and_then(Param::words) else {
            return Ok(());
        };
        // A bang ends a **line**, not a word, so it is looked for where the
        // line is spelled out: `:buffer-close!` is in `FORCEABLE` and
        // `:buffer!` is not.
        let (word, banged) = match word.strip_suffix('!') {
            Some(stem) => (stem, true),
            None => (word, false),
        };
        if pick(word, list).is_none() {
            // A parameter that also takes anything lets its own text through:
            // `:theme 墨香` names a theme this table has never heard of, and
            // the front end is the one holding the colours.
            return match param_at(entry, at).is_some_and(Param::takes_others) {
                true => Ok(()),
                false => Err(word.to_string()),
            };
        }
        if banged && !FORCEABLE.contains(&format!("{}!", entry.name).as_str()) {
            return Err(format!("{word}!"));
        }
    }
    Ok(())
}

/// Which way a search runs.
///
/// A page is read across a line and then down to the next, and `/` searches it
/// that way. A **table** has a second way of being read that a document does
/// not: down one column, then down the next. Asking 「誰用了卵」 of a 拆分表 is
/// asking about one column at a time, and the answers want to arrive in that
/// order — so it is not a different feature, it is the same verb on the other
/// axis. `Enter` in a table is its shortcut, as `/` is row's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    /// Across a line, then the next — what `/` does, in a table or not.
    Row,
    /// Down a column, then the next. Only a table has these.
    Column,
}

/// Which lines a `:s` touches.
///
/// **`,` joins the two ends of a span**, as vim's ranges do, and so does
/// `-`: `1,40` and `1-40` are the same forty lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rows {
    /// No range written: the lines the **selection** covers.
    Selection,
    /// `%` — every line.
    All,
    /// `1,40`, `1-40`, `.,$`, and a bare `5` — the two ends and everything
    /// between.
    Span(Bound, Bound),
}

/// **A line as vim's bare range names one** (`:h :range`): a number, `.`
/// or `$`, then any `+N` and `-N`, where a bare `+` or `-` counts one and a
/// number right after `.` or `$` adds; the address alone is `.`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineAddress {
    /// Where it counts from: [`Bound::Line`], [`Bound::Cursor`] or [`Bound::Last`].
    pub from: Bound,
    pub offset: isize,
    /// As typed, for the keymap that does not read it.
    pub typed: String,
}

/// [`LineAddress`] from the whole of `input`, when that is all it is and
/// not a bare number ([`Command::GotoLine`]).
fn parse_line_address(input: &str) -> Option<LineAddress> {
    let digits = |s: &str| s.chars().take_while(char::is_ascii_digit).count();
    let (from, mut rest, mut offset) = match input.chars().next()? {
        '.' | '$' => {
            let from = if input.starts_with('.') {
                Bound::Cursor
            } else {
                Bound::Last
            };
            let n = digits(&input[1..]);
            let offset = match n {
                0 => 0,
                n => input[1..1 + n].parse::<isize>().ok()?,
            };
            (from, &input[1 + n..], offset)
        }
        '+' | '-' => (Bound::Cursor, input, 0),
        c if c.is_ascii_digit() => {
            let n = digits(input);
            (Bound::Line(input[..n].parse().ok()?), &input[n..], 0)
        }
        _ => return None,
    };
    if matches!(from, Bound::Line(_)) && rest.is_empty() {
        return None;
    }
    while let Some(sign) = rest.chars().next() {
        let sign = match sign {
            '+' => 1,
            '-' => -1,
            _ => return None,
        };
        let n = digits(&rest[1..]);
        let step = match n {
            0 => 1,
            n => rest[1..1 + n].parse::<isize>().ok()?,
        };
        offset = offset.checked_add(sign * step)?;
        rest = &rest[1 + n..];
    }
    Some(LineAddress {
        from,
        offset,
        typed: input.to_string(),
    })
}

/// [`Command::RangeThen`] from `input`: one or two addresses, a `|`, and
/// what follows it, or two addresses alone. An address is a line number,
/// `.`, `$` or a mark (`'a`, `'<`), with any `+N` and `-N`; `%` is the first
/// line to the last.
fn parse_range_then(input: &str) -> Option<Command> {
    let (head, then) = match input.find('|') {
        Some(bar) => (
            input[..bar].trim_end(),
            Some(input[bar + 1..].trim_start().to_string()),
        ),
        None => (input, None),
    };
    let address = |part: &str| -> Option<LineAddress> {
        let part = part.trim();
        if let Some(named) = part.strip_prefix('\'') {
            let name = named
                .chars()
                .next()
                .filter(|c| c.is_ascii_alphabetic() || matches!(c, '<' | '>'))?;
            let tail = &named[name.len_utf8()..];
            let offset = match tail.is_empty() {
                true => 0,
                false => parse_line_address(&format!(".{tail}"))?.offset,
            };
            return Some(LineAddress {
                from: Bound::Mark(name),
                offset,
                typed: part.to_string(),
            });
        }
        match !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()) {
            true => Some(LineAddress {
                from: Bound::Line(part.parse().ok()?),
                offset: 0,
                typed: part.to_string(),
            }),
            // An end left out is the cursor's line (vim's `:3,` and `:,3`).
            false if part.is_empty() => Some(LineAddress {
                from: Bound::Cursor,
                offset: 0,
                typed: String::new(),
            }),
            false => parse_line_address(part),
        }
    };
    if head.trim() == "%" {
        let whole = |from| LineAddress {
            from,
            offset: 0,
            typed: "%".to_string(),
        };
        return Some(Command::RangeThen {
            first: Some(whole(Bound::Line(1))),
            line: whole(Bound::Last),
            then: Some(then?),
            typed: input.to_string(),
        });
    }
    let parts: Vec<&str> = head.split(',').collect();
    // One address alone is a line ([`Command::GotoAddress`]), but for a
    // mark, which only a range knows; of more than two, the last two count,
    // as in vim.
    let a_mark_alone = parts.len() == 1 && parts[0].trim_start().starts_with('\'');
    if (then.is_none() && parts.len() < 2 && !a_mark_alone)
        || parts.iter().any(|part| address(part).is_none())
    {
        return None;
    }
    let parts = &parts[parts.len().saturating_sub(2)..];
    Some(Command::RangeThen {
        first: match parts.len() {
            2 => Some(address(parts[0])?),
            _ => None,
        },
        line: address(parts[parts.len() - 1])?,
        then,
        typed: input.to_string(),
    })
}

/// One end of a `:s` range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bound {
    /// A line number, counting from 1.
    Line(usize),
    /// `.` — the line the cursor is on.
    Cursor,
    /// `$` — the last line.
    Last,
    /// vim's `'<` and `'>`: the first and last line of the last Visual
    /// selection, or of the selection up when the line was given from Visual
    /// mode.
    Mark(char),
    /// An address with `+N` after it, `N` lines below the line it names
    /// (`.+2`, `'a+1`, `$+0`; a bare `+2` is `.+2`). A number's own is
    /// added as it is read: `3+1` is [`Bound::Line`] 4.
    Below(Anchor, usize),
}

/// What a [`Bound::Below`] counts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    Cursor,
    Last,
    Mark(char),
}

impl Bound {
    /// The line it names, counted from 1 and not held within the file: the
    /// cursor's line is `cursor`, the last line `last`, and `mark` answers
    /// for a mark.
    pub fn number<E>(
        self,
        cursor: usize,
        last: usize,
        mark: impl Fn(char) -> Result<usize, E>,
    ) -> Result<usize, E> {
        let from = |anchor: Anchor| match anchor {
            Anchor::Cursor => Ok(cursor),
            Anchor::Last => Ok(last),
            Anchor::Mark(name) => mark(name),
        };
        match self {
            Bound::Line(n) => Ok(n),
            Bound::Cursor => from(Anchor::Cursor),
            Bound::Last => from(Anchor::Last),
            Bound::Mark(name) => from(Anchor::Mark(name)),
            Bound::Below(anchor, n) => Ok(from(anchor)?.saturating_add(n)),
        }
    }
}

/// Read one end of a range, and say how much of `input` it took: an
/// address and any `+N` after it, where a bare `+` counts one; a `+` with
/// nothing before it counts from the cursor's line, as vim's `:+2` does.
fn parse_bound(input: &str) -> Option<(Bound, usize)> {
    let (bound, mut took) = match input.starts_with('+') {
        true => (Bound::Cursor, 0),
        false => parse_address(input)?,
    };
    let mut below = 0usize;
    while let Some(after) = input[took..].strip_prefix('+') {
        let n = after
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(after.len());
        below = below.checked_add(match n {
            0 => 1,
            n => after[..n].parse().ok()?,
        })?;
        took += 1 + n;
    }
    let bound = match (bound, below) {
        (bound, 0) => bound,
        (Bound::Line(n), below) => Bound::Line(n.checked_add(below)?),
        (Bound::Cursor, below) => Bound::Below(Anchor::Cursor, below),
        (Bound::Last, below) => Bound::Below(Anchor::Last, below),
        (Bound::Mark(name), below) => Bound::Below(Anchor::Mark(name), below),
        (Bound::Below(..), _) => return None,
    };
    Some((bound, took))
}

/// One address of a range without its offsets: a number, `.`, `$` or a mark.
fn parse_address(input: &str) -> Option<(Bound, usize)> {
    let mut chars = input.char_indices();
    match chars.next()? {
        (_, '.') => Some((Bound::Cursor, 1)),
        (_, '$') => Some((Bound::Last, 1)),
        (_, '\'') => match chars.next()? {
            (_, c) if c.is_ascii_alphabetic() || matches!(c, '<' | '>') => {
                Some((Bound::Mark(c), 2))
            }
            _ => None,
        },
        (_, c) if c.is_ascii_digit() => {
            let end = input
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(input.len());
            input[..end].parse().ok().map(|n| (Bound::Line(n), end))
        }
        _ => None,
    }
}

/// **打到一半的 `:%s/` 裏，範圍佔了幾個字節**。
///
/// `None` ＝ 前面那一段不是範圍，或者後面接的不是一個替換。只給選單用：真正
/// 執行走的是 [`parse_substitution`]，它自己會再剝一次。
fn rows_before_a_substitution(line: &str) -> Option<usize> {
    let (_, rest) = parse_rows(line);
    if std::ptr::eq(rest, line) || rest.len() == line.len() {
        return None;
    }
    // 剝完之後要真的是一個替換：`s` 加一個不是字母數字空白的分隔符。
    let after = rest.strip_prefix('s')?;
    let delim = after.chars().next()?;
    match delim.is_alphanumeric() || delim.is_whitespace() || delim == '\\' {
        true => None,
        false => Some(line.len() - rest.len()),
    }
}

/// Whether a command follows a range that counts back with `-N` where
/// [`parse_rows`] reads no end (`:-3,2d`, `:%-2d`, `:.-1,.s`, `:$-1d`,
/// `:'a-2d`): what it leaves of the line starts with `-` and a digit. A bare
/// address or range alone has been read by then.
fn counts_back_in_a_range(input: &str) -> bool {
    let rest = match parse_rows(input) {
        (Rows::Selection, _) => input,
        (_, rest) => rest,
    };
    let mut chars = rest.chars();
    chars.next() == Some('-') && chars.next().is_some_and(|c| c.is_ascii_digit())
}

fn parse_rows(input: &str) -> (Rows, &str) {
    if let Some(rest) = input.strip_prefix('%') {
        return (Rows::All, rest.trim_start());
    }
    // **A range is read as vim reads it**: `'a` and `'<` are marks, blanks
    // may stand around a `,`, an end left out of one is the cursor's line
    // (`:,3`, `:2,`), and of more than two ends the last two count
    // (`:1,5,9s` is `:5,9s`).
    let (first, took) = match parse_bound(input) {
        Some(found) => found,
        None if input.starts_with(',') => (Bound::Cursor, 0),
        None => return (Rows::Selection, input),
    };
    let mut bounds = vec![first];
    let mut rest = &input[took..];
    loop {
        // Every `-` that is followed by another bound belongs to the range;
        // the first one that is not ends it (`:1s-a-b-` — a `-` delimiter).
        // After `.`, `$` or a mark a `-` and a number is vim's count back
        // (`:.-1,.s`), which a dash would read as line 1: it ends the range
        // there, and [`counts_back_in_a_range`] refuses the line.
        let counts_back = !matches!(bounds.last(), Some(Bound::Line(_)))
            && rest
                .strip_prefix('-')
                .is_some_and(|after| after.starts_with(|c: char| c.is_ascii_digit()));
        if let Some((bound, n)) = rest
            .strip_prefix('-')
            .filter(|_| !counts_back)
            .and_then(parse_bound)
        {
            bounds.push(bound);
            rest = &rest[1 + n..];
            continue;
        }
        let Some(after) = rest.trim_start().strip_prefix(',') else {
            break;
        };
        let after = after.trim_start();
        match parse_bound(after) {
            Some((bound, n)) => {
                bounds.push(bound);
                rest = &after[n..];
            }
            None => {
                bounds.push(Bound::Cursor);
                rest = after;
            }
        }
    }
    let rows = match bounds[..] {
        // A bare number is one line, the way `:40s` reads in vi.
        [one] => Rows::Span(one, one),
        [.., a, b] => Rows::Span(a, b),
        [] => Rows::Selection,
    };
    (rows, rest.trim_start())
}

/// Split `body` on unescaped `delim`.
/// **Which part of `:s/找/換/g` a character belongs to** — for drawing it.
///
/// The command row paints a substitution in three colours so that a hand can
/// see at a glance which half is the pattern and which half is what goes in
/// its place. This is the only place that knows where the fields are, and it
/// sits next to `parse_substitution` so the shapes they read stay together.
///
/// Warning: **It is deliberately looser than that parser**: not everything that
/// parser refuses goes uncoloured. A line with four fields or an unknown flag is painted and
/// then refused when Enter is pressed. Painting is about reading, not about
/// running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubstPart {
    /// The range, the `s`, and every delimiter — the scaffolding.
    Mark,
    /// What is looked for.
    Find,
    /// What goes in its place.
    Replace,
    /// The flags after the last delimiter.
    Flags,
}

/// The parts of `line`, in order, as `(text, part)` — `None` when the line is
/// not a substitution at all.
///
/// Warning: **It must say yes to a half-typed line**, because it runs on every
/// keystroke while the line is being written: `s/a` has a `Find` and nothing
/// else, and `s/a/b` has no trailing delimiter yet. The parser proper refuses
/// both of those, which is right for running them and wrong for drawing them.
pub fn substitution_parts(line: &str) -> Option<Vec<(String, SubstPart)>> {
    let (_, rest) = parse_rows(line);
    let head = line.len() - rest.len();
    let body = rest.strip_prefix('s')?;
    let delim = body.chars().next()?;
    if delim.is_alphanumeric() || delim.is_whitespace() || delim == '\\' {
        return None;
    }
    let fields = split_escaped(&body[delim.len_utf8()..], delim);
    if fields.len() > 4 {
        return None;
    }
    let mut out = vec![(format!("{}s{delim}", &line[..head]), SubstPart::Mark)];
    // The delimiter that *introduces* each field after the first is drawn with
    // the scaffolding, so the fields themselves are exactly what was typed.
    let kinds = [SubstPart::Find, SubstPart::Replace, SubstPart::Flags];
    for (n, field) in fields.iter().enumerate() {
        if n > 0 {
            out.push((delim.to_string(), SubstPart::Mark));
        }
        let kind = kinds.get(n).copied().unwrap_or(SubstPart::Flags);
        if !field.is_empty() {
            // `split_escaped` unescapes `\<delim>`; the row draws what was
            // typed, so the escape goes back on.
            let shown = field.replace(delim, &format!("\\{delim}"));
            out.push((shown, kind));
        }
    }
    Some(out)
}

fn split_escaped(body: &str, delim: char) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut escaped = false;
    for c in body.chars() {
        if escaped {
            // `\/` is the delimiter itself; every other escape is the regex's
            // or the replacement's own and is passed through untouched.
            if c != delim {
                out.last_mut().unwrap().push('\\');
            }
            out.last_mut().unwrap().push(c);
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == delim {
            out.push(String::new());
        } else {
            out.last_mut().unwrap().push(c);
        }
    }
    if escaped {
        out.last_mut().unwrap().push('\\');
    }
    out
}

/// Where in a substitution's `body` (what follows the first delimiter) the
/// `|` stands that ends it: the first one past the second delimiter that is
/// not escaped.
fn bar_after_the_flags(body: &str, delim: char) -> Option<usize> {
    let (mut delims, mut escaped) = (0, false);
    for (at, c) in body.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '|' if delims >= 2 => return Some(at),
            c if c == delim => delims += 1,
            _ => {}
        }
    }
    None
}

/// **vim's `:&`, `:&&` and `:s` alone** ([`Command::SubstituteAgain`]), a
/// range and flags allowed: `:%&&`, `:&g`.
fn parse_substitute_again(input: &str) -> Option<Result<Command, CommandError>> {
    let (rows, rest) = parse_rows(input);
    let rows = (rest.len() != input.len()).then_some(rows);
    let (bare, after) = match rest.strip_prefix('&') {
        Some(after) => (false, after),
        None if rest == "s" => (true, ""),
        None => return None,
    };
    let (keep_flags, flags) = match after.strip_prefix('&') {
        Some(flags) => (true, flags.trim()),
        None => (false, after.trim()),
    };
    if let Some(bad) = flags.chars().find(|c| !"ginctfyj".contains(*c)) {
        return Some(Err(CommandError::Wants {
            command: "substitute",
            value: bad.to_string(),
            wants: Wants::Said("cmd.takes.substitute-flags"),
        }));
    }
    Some(Ok(Command::SubstituteAgain {
        keep_flags,
        flags: flags.to_string(),
        rows,
        bare,
    }))
}

/// Try to parse a substitution command.
///
/// Returns `None` when the input is not a substitution, or `Some(Err(..))` when
/// it looks like one but is malformed.
///
/// **The delimiter is whatever follows the `s`**, as it is in vi and sed: a
/// pattern holding a `/` — a date, a path, a URL — is unreachable otherwise,
/// and `:s` must not answer 「substitute requires an argument」 to one.
fn parse_substitution(input: &str) -> Option<Result<Command, CommandError>> {
    let (rows, rest) = parse_rows(input);
    let rest = rest.strip_prefix('s')?;
    let delim = rest.chars().next()?;
    // Not a letter, a digit or a space: those are other commands (`:set`, and
    // `:s` on its own), and a backslash is an escape wherever it appears.
    if delim.is_alphanumeric() || delim.is_whitespace() || delim == '\\' {
        return None;
    }
    let body = &rest[delim.len_utf8()..];
    // **A `|` after the flags ends the command**, and the rest is the next
    // one, as in vim (`:s/a/b/g | s/c/d/`): the two run as one line. In the
    // pattern and the replacement a `|` is the text's own.
    if let Some(bar) = bar_after_the_flags(body, delim) {
        let (head, then) = input.split_at(input.len() - body.len() + bar);
        return Some(Ok(Command::Then(
            head.trim_end().to_string(),
            then[1..].trim_start().to_string(),
        )));
    }
    let fields = split_escaped(body, delim);
    if fields.len() < 2 || fields.len() > 3 {
        return Some(Err(CommandError::MissingArgument("substitute")));
    }
    let flags = fields.get(2).cloned().unwrap_or_default();
    // Saying so beats doing the substitution the flag was meant to hold back:
    // `n` in vi means "count, change nothing", and must not *substitute*.
    if let Some(bad) = flags.chars().find(|c| !"ginctfyj".contains(*c)) {
        return Some(Err(CommandError::Wants {
            command: "substitute",
            value: bad.to_string(),
            wants: Wants::Said("cmd.takes.substitute-flags"),
        }));
    }
    Some(Ok(Command::Substitute {
        pattern: fields[0].clone(),
        replacement: fields[1].clone(),
        global: flags.contains('g'),
        ignore_case: flags.contains('i'),
        literal: flags.contains('f'),
        confirm: flags.contains('c'),
        count_only: flags.contains('n'),
        reshape: flags.contains('t'),
        // **`y` 讀音、`j` 繁簡**（音、簡）。兩個各自管
        // 各自，疊得起來，也疊得到正則之上——`/` 那一行只有一個鍵所以兩樣一起
        // 翻，而這裏有旗標，分得開就分開。
        pinyin: flags.contains('y'),
        glyphs: flags.contains('j'),
        rows,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The typing trainer's switches and goal: `on`/`off` or bare, a number
    /// or `off`, and a criterion is a command of its own.
    #[test]
    fn the_typing_trainers_switches_and_goal_parse() {
        use crate::genda::Ask;
        let genda = |line: &str| match parse(line) {
            Ok(Command::Genda(ask)) => Some(ask),
            _ => None,
        };
        assert_eq!(genda(":genda-hint"), Some(Ask::Hint(Switch::Flip)));
        assert_eq!(genda(":genda-auto off"), Some(Ask::Auto(Switch::To(false))));
        assert_eq!(genda(":genda-goal-speed 120"), Some(Ask::GoalSpeed(12_000)));
        assert_eq!(genda(":genda-goal-kps 6.5"), Some(Ask::GoalKps(650)));
        assert_eq!(
            genda(":genda-goal-accuracy off"),
            Some(Ask::GoalAccuracy(0))
        );
        assert_eq!(
            genda(":genda-goal-clean on"),
            Some(Ask::GoalClean(Switch::To(true)))
        );
        assert_eq!(genda(":genda-goal"), Some(Ask::GoalShow));
        assert_eq!(genda(":genda-goal off"), Some(Ask::GoalOff));
        assert_eq!(genda(":genda-retry-wrong"), Some(Ask::RetryWrong));
        assert_eq!(genda(":genda-retry-slow"), Some(Ask::RetrySlow));
        assert!(parse(":genda-goal-speed fast").is_err());
        assert!(parse(":genda-goal speed 120").is_err());
    }

    /// **`:genda-top-chars` takes `N` or `M-N`** of Yume's list; a rank of
    /// 0, M past N, or anything else is refused here, before the page.
    #[test]
    fn genda_top_chars_takes_n_or_m_to_n() {
        use crate::genda::Ask;
        let genda = |line: &str| match parse(line) {
            Ok(Command::Genda(ask)) => Some(ask),
            _ => None,
        };
        assert_eq!(
            genda(":genda-top-chars"),
            Some(Ask::TopChars(1, crate::genda::DEFAULT_TOP))
        );
        assert_eq!(genda(":genda-top-chars 800"), Some(Ask::TopChars(1, 800)));
        assert_eq!(genda(":gtc 501-1000"), Some(Ask::TopChars(501, 1000)));
        assert_eq!(genda(":gtc 7-7"), Some(Ask::TopChars(7, 7)));
        for refused in [
            ":gtc 0",
            ":gtc 0-5",
            ":gtc 9-3",
            ":gtc many",
            ":gtc 3-",
            ":gtc -3",
        ] {
            match parse(refused) {
                Err(err) => assert!(
                    err.to_string().contains(&say!("cmd.takes.ranks")),
                    "{refused}: {err}"
                ),
                Ok(other) => panic!("{refused}: {other:?}"),
            }
        }
        assert!(parse(":genda-article buffer").is_err(), "`:genda` is that");
    }

    #[test]
    fn parses_open_and_aliases() {
        for cmd in [":open a.md", "open a.md", ":o a.md", ":edit a.md", "e a.md"] {
            assert_eq!(parse(cmd), Ok(Command::Open("a.md".into())), "{cmd}");
        }
    }

    /// `:open` with nothing to open is the picker, not an error.
    ///
    /// The command line takes no 中文 anywhere on it, and a chapter is called
    /// 「第三章.md」, so the path has to be named somewhere that composes. Every
    /// alias gets it, because they are the same command.
    #[test]
    fn open_with_no_path_is_the_picker() {
        for cmd in [":open", ":o", ":e", ":edit", "open", "e"] {
            assert_eq!(parse(cmd), Ok(Command::OpenPicker), "{cmd}");
        }
    }

    #[test]
    fn keeps_paths_with_spaces() {
        assert_eq!(
            parse(":open my novel.md"),
            Ok(Command::Open("my novel.md".into()))
        );
    }

    #[test]
    fn parses_new_buffer() {
        assert_eq!(parse(":new"), Ok(Command::NewBuffer));
        assert_eq!(parse("enew"), Ok(Command::NewBuffer));
    }

    #[test]
    fn parses_write_with_optional_path() {
        assert_eq!(parse(":w"), Ok(Command::Write(None)));
        assert_eq!(parse(":write"), Ok(Command::Write(None)));
        assert_eq!(
            parse(":w draft.md"),
            Ok(Command::Write(Some("draft.md".into())))
        );
    }

    #[test]
    fn parses_quit_and_force_quit() {
        assert_eq!(parse(":q"), Ok(Command::Quit { force: false }));
        assert_eq!(parse("quit"), Ok(Command::Quit { force: false }));
        assert_eq!(parse(":q!"), Ok(Command::Quit { force: true }));
        assert_eq!(parse(":quit!"), Ok(Command::Quit { force: true }));
    }

    /// helix's `:cquit [code]` and `:cquit!`, and vim's `:cq`: one command
    /// in the quit family, and `:rla` beside `:reload`.
    #[test]
    fn parses_quit_error_and_reload_all() {
        for line in [":cq", ":cquit", ":quit-error"] {
            assert_eq!(
                parse(line),
                Ok(Command::QuitError {
                    code: 1,
                    force: false
                }),
                "{line}"
            );
        }
        assert_eq!(
            parse(":cq 0"),
            Ok(Command::QuitError {
                code: 0,
                force: false
            })
        );
        assert_eq!(
            parse(":cquit! 7"),
            Ok(Command::QuitError {
                code: 7,
                force: true
            })
        );
        assert_eq!(
            parse(":quit-error!"),
            Ok(Command::QuitError {
                code: 1,
                force: true
            })
        );
        assert!(matches!(parse(":cq 256"), Err(CommandError::Wants { .. })));
        assert!(matches!(parse(":cq -1"), Err(CommandError::Wants { .. })));
        for (line, force) in [
            (":rla", false),
            (":reload-all", false),
            (":rla!", true),
            (":reload-all!", true),
        ] {
            assert_eq!(parse(line), Ok(Command::ReloadAll { force }), "{line}");
        }
    }

    /// §5.2.2 fault 6: a bang has to survive every prefix that resolves
    /// without one.
    ///
    /// `:rec` is `recover`, so `:rec!` must not be 「没有『rec』這個命令」.
    /// There is one list; this walks it so a tenth forceable
    /// command cannot arrive half-registered.
    #[test]
    fn a_forceable_command_takes_its_bang_on_every_prefix() {
        for banged in FORCEABLE {
            let name = banged.strip_suffix('!').expect("spelled with its bang");
            for cut in 1..=name.len() {
                let stem = &name[..cut];
                // Only where the short spelling is this command's to begin
                // with: `:q` is `quit`'s, `:qu` is not `quitall`'s.
                if resolve(stem) != name {
                    continue;
                }
                assert_eq!(
                    resolve(&format!("{stem}!")),
                    *banged,
                    "`:{stem}` is `{name}` but `:{stem}!` is not `{banged}`"
                );
            }
        }
        assert_eq!(parse(":recover"), Ok(Command::Recover));
        // 没有 `:recover!`：刪草稿要走面板那一格。
        assert!(parse(":recover!").is_err());

        // …and the other direction, which is the one that actually failed:
        // `parse` reads `recover!` by its whole name whatever `FORCEABLE`
        // says, so a command can accept a bang and never be registered as
        // taking one. Spelled in full, a command that takes no bang is the
        // only one that comes back 「不認得」.
        for entry in COMMANDS {
            // Two entries are spelled as the line they match rather than as a
            // word — `!<命令>` hands the rest to a shell and `s/pat/rep/` is
            // its own syntax — so a `!` glued to the end of them lands in an
            // argument, not on the command.
            if !entry.name.chars().all(|c| c.is_ascii_alphabetic()) {
                continue;
            }
            let takes_one = !matches!(
                parse(&format!(":{}!", entry.name)),
                Err(CommandError::Unknown(_))
            );
            assert_eq!(
                takes_one,
                forceable(entry.name).is_some(),
                "`:{}!` parses={takes_one} but FORCEABLE says otherwise",
                entry.name
            );
        }
    }

    /// §5.2.2 fault 1: the menu answers the abbreviation it printed itself.
    ///
    /// `:table ` draws twelve words with their shortest spellings — `off
    /// (of)`, `rules (r)` — and `:tab rules` **runs**, because `resolve`
    /// expands the prefix. The menu asks `resolve` too: looking the head up by
    /// exact name or alias, and each word below it the same way, the shortest
    /// spelling it had just printed would draw a blank panel.
    ///
    /// Asked of every command at once, and of every word under it, because
    /// `shortest` is what the menu prints — so the two can only disagree here
    /// if they disagree in front of a reader.
    #[test]
    fn the_menu_answers_the_abbreviation_it_printed() {
        let every = || {
            COMMANDS
                .iter()
                .flat_map(|c| std::iter::once(c.name).chain(c.aliases.iter().copied()))
        };
        let names = |line: &str| -> Vec<&'static str> {
            complete_at(line).1.iter().map(|c| c.name).collect()
        };
        let mut asked = 0;
        for entry in COMMANDS {
            let Some(short) = shortest(entry.name, every()) else {
                continue;
            };
            let full = names(&format!("{} ", entry.name));
            if full.is_empty() {
                continue;
            }
            assert_eq!(
                names(&format!("{short} ")),
                full,
                "`:{short} ` is the spelling the menu prints for `:{}`",
                entry.name
            );
            asked += 1;

            // …and one level down, where the same rule has to hold.
            let Some(list) = entry.params.first().and_then(Param::words) else {
                continue;
            };
            for word in list {
                let Some(inner) = shortest(word.name, list.iter().map(|o| o.name)) else {
                    continue;
                };
                let deep = names(&format!("{} {} ", entry.name, word.name));
                if deep.is_empty() {
                    continue;
                }
                assert_eq!(
                    names(&format!("{short} {inner} ")),
                    deep,
                    "`:{short} {inner} ` is `:{} {}`",
                    entry.name,
                    word.name
                );
                asked += 1;
            }
        }
        assert!(asked > 20, "the walk found almost nothing: {asked}");
    }

    /// Every place the menu prints 「on｜off」, asked whether the parser reads
    /// it back (§5.2.2 fault 2).
    ///
    /// The declaration and the arm that answers it sit two thousand lines
    /// apart, so nothing but a walk of the table can tell they disagree.
    /// `:view-hanging off` must not turn hanging punctuation **on** — `COMMANDS`
    /// declaring the two words, the hint printing them, and `parse` never
    /// reading `rest`. `every_listed_command_parses` cannot see it — `:hanging
    /// off` *parses* — so the question has to be whether the two answers
    /// differ.
    #[test]
    fn a_command_that_offers_on_and_off_reads_them_back() {
        /// The list is 「on｜off」 — asked by what it holds rather than by
        /// which constant it is, so a second, hand-rolled pair is caught too.
        fn is_a_switch(param: &Param) -> bool {
            matches!(param.words(), Some(list)
                if list.len() >= 2 && list[0].name == "on" && list[1].name == "off")
        }
        let mut paths = Vec::new();
        for entry in COMMANDS {
            if entry.params.first().is_some_and(is_a_switch) {
                paths.push(entry.name.to_string());
            }
        }
        assert!(!paths.is_empty(), "the walk found nothing");

        for path in &paths {
            let on = parse(&format!(":{path} on"));
            let off = parse(&format!(":{path} off"));
            assert!(on.is_ok(), "`:{path} on` is offered and refused: {on:?}");
            assert!(off.is_ok(), "`:{path} off` is offered and refused: {off:?}");
            assert_ne!(
                on, off,
                "`:{path} on` and `:{path} off` are the same command — the \
                 menu offers a switch the parser never reads"
            );
            // …and the abbreviation the menu shows is the one that parses.
            // `pick` is the rule everywhere else; an equality test here would
            // make `:view-hanging of` an error under a menu that prints `of`.
            assert_eq!(parse(&format!(":{path} of")), off, "`:{path} of`");
        }
    }

    #[test]
    fn parses_undo_and_redo() {
        assert_eq!(parse(":undo"), Ok(Command::Undo));
        assert_eq!(parse(":u"), Ok(Command::Undo));
        assert_eq!(parse(":redo"), Ok(Command::Redo));
    }

    #[test]
    fn parses_segment_toggle() {
        // 分詞邊界 is one subject and one command now.
        assert_eq!(parse(":word"), Ok(Command::Word(WordCommand::Report)));
        assert_eq!(
            parse(":word-mark"),
            Ok(Command::Word(WordCommand::MarkReport))
        );
        assert_eq!(
            parse(":word-mark off"),
            Ok(Command::Word(WordCommand::Unmark))
        );
        assert_eq!(
            parse(":word-mark line"),
            Ok(Command::Word(WordCommand::Mark(yumete_cjk::WordMark::Line)))
        );
        assert!(
            parse(":word-mark on").is_err(),
            "`on` is gone: name the way"
        );
        assert_eq!(parse(":word-list"), Ok(Command::Word(WordCommand::List)));
        assert_eq!(
            parse(":word-list-reload"),
            Ok(Command::Word(WordCommand::Reload))
        );
        assert_eq!(
            parse(":word-level strict"),
            Ok(Command::Word(WordCommand::Level(Some(
                yumete_cjk::WordLevel::Strict
            ))))
        );
        // 認詞 reads **this file** unless told otherwise, and the three wider
        // spellings are the ones `:search` already taught (#452).
        use crate::search_panel::Where;
        for (line, want) in [
            (":word-discover", Where::Buffer),
            (":word-discover-working", Where::Working),
            (":word-discover-project", Where::Project),
        ] {
            assert_eq!(
                parse(line),
                Ok(Command::Word(WordCommand::Discover(want))),
                "{line}"
            );
        }
        assert_eq!(parse(":word-habit"), Ok(Command::Word(WordCommand::Habit)));
        // A level nobody defined is refused by name, not silently taken.
        assert!(parse(":word-level 中等").is_err());
        // `:segment` and `:words` are not commands — 口頭禪 is `:word-habit`,
        // one subject and one command.
        assert!(parse(":segment").is_err());
        assert!(parse(":words").is_err());
    }

    /// **Two letters per scope**: the verb's initial and the
    /// scope's, for both panels; a bang still reshapes on the replace side.
    #[test]
    fn the_scoped_panels_have_two_letter_names() {
        use crate::search_panel::Where;
        for (line, want) in [
            (":sb", Where::Buffers),
            (":sw", Where::Working),
            (":sp", Where::Project),
        ] {
            assert_eq!(parse(line), Ok(Command::OpenSearch(want)), "{line}");
        }
        for (line, scope) in [
            (":rb", Where::Buffers),
            (":rw", Where::Working),
            (":rp", Where::Project),
        ] {
            assert_eq!(
                parse(line),
                Ok(Command::OpenReplace {
                    scope,
                    reshape: false
                }),
                "{line}"
            );
        }
        assert_eq!(
            parse(":rp!"),
            Ok(Command::OpenReplace {
                scope: Where::Project,
                reshape: true
            })
        );
    }

    #[test]
    fn write_quit_all_answers_to_vim_and_helix_spellings() {
        for line in [":write-quit-all", ":wqa", ":xa"] {
            assert_eq!(
                parse(line),
                Ok(Command::WriteQuitAll { force: false }),
                "{line}"
            );
        }
        for line in [":write-quit-all!", ":wqa!", ":xa!"] {
            assert_eq!(
                parse(line),
                Ok(Command::WriteQuitAll { force: true }),
                "{line}"
            );
        }
        // A spelling of `write-quit` with a bang is `:wq!` (helix's
        // `write-quit!`), never `:wqa!`; one that names no single command is
        // nothing.
        for line in [":write-q!", ":write-qui!", ":wq!"] {
            assert!(
                !matches!(parse(line), Ok(Command::WriteQuitAll { .. })),
                "{line}: {:?}",
                parse(line)
            );
        }
        assert_eq!(
            parse(":wq!"),
            Ok(Command::WriteQuit {
                path: None,
                force: true
            })
        );
        assert!(matches!(parse(":write-!"), Err(CommandError::Unknown(_))));
        // `:x` is `exit`'s whole spelling, so it heads the menu and Tab takes
        // it; `write-quit-all`, reached by `xa`, stands as itself.
        let rows: Vec<String> = complete("x").iter().map(Choice::written).collect();
        assert_eq!(rows.first().map(String::as_str), Some("exit"));
        assert!(
            rows.contains(&"write-quit-all".to_string()) && !rows.contains(&"write-".to_string()),
            "{rows:?}"
        );
    }

    #[test]
    fn a_shortcut_shows_in_brackets_and_not_on_a_line_of_its_own() {
        // The root menu lists commands; a shortcut rides beside its command.
        for choice in complete("") {
            assert!(
                choice.name.ends_with('-') || COMMANDS.iter().any(|e| e.name == choice.name),
                "`:{}` is a line of its own in the root menu",
                choice.name
            );
        }
        // And typing one finds its command's whole line, with it in brackets,
        // so `:sb` still says what it opens.
        for e in COMMANDS {
            for &alias in e.aliases {
                let rows = complete(alias);
                let row = rows.iter().find(|c| c.name == e.name && c.under.is_empty());
                assert!(
                    row.is_some(),
                    "`:{alias}` does not show `:{}`: {:?}",
                    e.name,
                    rows.iter().map(Choice::shown).collect::<Vec<_>>()
                );
            }
        }
        let rows: Vec<String> = complete("sb").iter().map(Choice::shown).collect();
        assert_eq!(rows, ["search-buffers (sb)"]);
    }

    #[test]
    fn parses_layout_commands() {
        // **一件事一種說法**：方向是 `:vertical` 這一個開關。`vertical` 是命令，
        // 所以不會被當成 `:vertical-keys` 的前綴。
        assert_eq!(
            parse(":vertical on"),
            Ok(Command::SetLayout(Some(Layout::Vertical)))
        );
        assert!(parse(":horizontal").is_err());
        // **`:layout` 整條没了**，連同它那個不帶參數的互換。
        assert!(parse(":layout").is_err());
        assert!(parse(":layout vertical").is_err());
        assert!(parse(":lay").is_err());
        // 而 `:vertical-keys` 是另一條，一個字都没被搶走。
        assert_eq!(parse(":vertical-keys"), Ok(Command::SetVerticalKeys(None)));
    }

    /// 單字派: yume's three words, and bare is the step ⌃⇧D takes — the
    /// front end knows which copy is in force, so the parser says only that.
    #[test]
    fn single_char_takes_yumes_three_words() {
        assert_eq!(
            parse(":yume-single-char"),
            Ok(Command::YumeSingleChar(None))
        );
        for word in ["both", "primary", "strict"] {
            assert_eq!(
                parse(&format!(":yume-single-char {word}")),
                Ok(Command::YumeSingleChar(Some(word.into())))
            );
        }
        assert!(parse(":yume-single-char words").is_err());
    }

    #[test]
    fn the_input_method_lives_under_one_word() {
        assert_eq!(parse(":yume-annotation"), Ok(Command::YumeAnnotation(None)));
        assert_eq!(
            parse(":yume-annotation double"),
            Ok(Command::YumeAnnotation(Some("double".into())))
        );
        // A mode the config adds is a name the table does not know.
        assert_eq!(
            parse(":yume-annotation mine"),
            Ok(Command::YumeAnnotation(Some("mine".into())))
        );
        assert_eq!(
            parse(":yume-scheme lingming"),
            Ok(Command::SetScheme("lingming".into()))
        );
        // The flat spellings are gone: `:chaifen` said nothing about which of
        // the editor's many parts it belonged to, and `:scheme` even less.
        assert_eq!(
            parse(":chaifen"),
            Err(CommandError::Unknown("chaifen".into()))
        );
        assert_eq!(
            parse(":scheme x"),
            Err(CommandError::Unknown("scheme".into()))
        );
        // **A switch**: bare turns it round, `on` and `off`
        // name the state; ABC is the lone Shift's, not a word here.
        assert_eq!(parse(":yume"), Ok(Command::Yume(Switch::Flip)));
        assert_eq!(parse(":yume on"), Ok(Command::Yume(Switch::To(true))));
        assert_eq!(parse(":yume off"), Ok(Command::Yume(Switch::To(false))));
        assert_eq!(parse(":yume-which"), Ok(Command::YumeStatus));
        assert!(parse(":yume abc").is_err());
        assert_eq!(parse(":yume-installed"), Ok(Command::InstalledScheme));
        assert_eq!(parse(":yume-builtin"), Ok(Command::BuiltinScheme));
        assert_eq!(parse(":yume-b"), Ok(Command::BuiltinScheme));
        // 上屏方式 (Feature #209): the three are yume's own tags, `auto` is
        // 唯一 under the name the habit uses, and no argument is the question.
        assert_eq!(parse(":yume-commit"), Ok(Command::YumeCommit(None)));
        assert_eq!(
            parse(":encoding big5"),
            Ok(Command::Encoding(Some("big5".into())))
        );
        assert_eq!(parse(":yume-charset"), Ok(Command::YumeCharset(None)));
        assert_eq!(
            parse(":yume-charset tonggui"),
            Ok(Command::YumeCharset(Some("tonggui".into())))
        );
        assert_eq!(
            parse(":yume-charset-sort original"),
            Ok(Command::YumeCharsetSort(Some("original".into())))
        );
        assert_eq!(
            parse(":yume-lanes tongfan"),
            Ok(Command::YumeLanes(Some("tongfan".into())))
        );
        assert_eq!(
            parse(":yume-commit delayed"),
            Ok(Command::YumeCommit(Some("delayed".into())))
        );
        assert_eq!(
            parse(":yume-commit u"),
            Ok(Command::YumeCommit(Some("unique".into())))
        );
        assert_eq!(
            parse(":yume-commit auto"),
            Ok(Command::YumeCommit(Some("unique".into())))
        );
        assert_eq!(
            parse(":yume-commit fluency"),
            Ok(Command::YumeCommit(Some("fluency".into())))
        );
        // #211: 候選面板 is the other axis, and it parses by prefix too.
        assert_eq!(parse(":yume-panel"), Ok(Command::YumePanel(None)));
        assert_eq!(
            parse(":yume-panel box"),
            Ok(Command::YumePanel(Some("box".into())))
        );
        // `:yume-p` 是 `yume-panel` 一個人的：正在打的那一段寫在哪，叫
        // `yume-inline-preedit`。
        // Warning: `box` 與 `bottom` 同一個頭，所以參數那一頭最短是 `box` 和 `bot`。
        assert_eq!(
            parse(":yume-p bot"),
            Ok(Command::YumePanel(Some("bottom".into())))
        );
        assert_eq!(
            parse(":yume-p i"),
            Ok(Command::YumePanel(Some("inline".into())))
        );
        // 面板畫不畫，和正在打的那一段寫在哪，兩件事。
        assert_eq!(
            parse(":yume-inline-preedit"),
            Ok(Command::YumeInlinePreedit(None))
        );
        // `:yume-in` 還撞着 `yume-installed`，`:yume-inl` 纔是它一個人的。
        assert_eq!(
            parse(":yume-inl p"),
            Ok(Command::YumeInlinePreedit(Some("preview".into())))
        );
        assert!(matches!(
            parse(":yume-inline-preedit inline"),
            Err(CommandError::InvalidArgument {
                command: "yume-inline-preedit",
                ..
            })
        ));
        assert!(matches!(
            parse(":yume-panel invisible"),
            Err(CommandError::InvalidArgument {
                command: "yume-panel",
                ..
            })
        ));
        // Not silently the first of the three.
        assert!(matches!(
            parse(":yume-commit slow"),
            Err(CommandError::InvalidArgument { .. })
        ));
    }

    #[test]
    fn parses_substitution() {
        let plain = |pattern: &str, replacement: &str| Command::Substitute {
            pattern: pattern.into(),
            replacement: replacement.into(),
            global: false,
            ignore_case: false,
            literal: false,
            confirm: false,
            count_only: false,
            reshape: false,
            pinyin: false,
            glyphs: false,
            rows: Rows::Selection,
        };
        assert_eq!(parse(":s/foo/bar/"), Ok(plain("foo", "bar")));
        assert_eq!(
            parse(":%s/foo/bar/g"),
            Ok(Command::Substitute {
                pattern: "foo".into(),
                replacement: "bar".into(),
                global: true,
                ignore_case: false,
                literal: false,
                confirm: false,
                count_only: false,
                reshape: false,
                pinyin: false,
                glyphs: false,
                rows: Rows::All,
            })
        );
        // Empty replacement (a deletion) is allowed.
        assert_eq!(parse(":s/foo//"), Ok(plain("foo", "")));
        // An empty pattern is the last one searched for, the editor's to fill.
        assert_eq!(parse(":s//bar/"), Ok(plain("", "bar")));
    }

    #[test]
    fn the_delimiter_is_whatever_follows_the_s() {
        // A pattern holding a `/` — a date, a path, a URL — is reachable, and
        // `:s` must not answer 「substitute requires an argument」 to one.
        let want = Command::Substitute {
            pattern: "2024/01".into(),
            replacement: "2025/02".into(),
            global: false,
            ignore_case: false,
            literal: false,
            confirm: false,
            count_only: false,
            reshape: false,
            pinyin: false,
            glyphs: false,
            rows: Rows::Selection,
        };
        assert_eq!(parse(":s#2024/01#2025/02#"), Ok(want.clone()));
        assert_eq!(parse(":s,2024/01,2025/02,"), Ok(want.clone()));
        // …and the vi spelling still works.
        assert_eq!(parse(r":s/2024\/01/2025\/02/"), Ok(want));
        // A letter after `s` is another command, not a delimiter — whatever
        // `:set` turns out to mean, it is not a substitution.
        assert!(!matches!(parse(":set"), Ok(Command::Substitute { .. })));
    }

    #[test]
    fn substitution_flags_are_read_rather_than_swallowed() {
        assert_eq!(
            parse(":%s/a/b/gi"),
            Ok(Command::Substitute {
                pattern: "a".into(),
                replacement: "b".into(),
                global: true,
                ignore_case: true,
                literal: false,
                confirm: false,
                count_only: false,
                reshape: false,
                pinyin: false,
                glyphs: false,
                rows: Rows::All,
            })
        );
        // `n` in vi means "count, change nothing" — and must not substitute.
        assert!(matches!(
            parse(":%s/a/b/n"),
            Ok(Command::Substitute {
                count_only: true,
                reshape: false,
                pinyin: false,
                glyphs: false,
                ..
            })
        ));
        // `f` — 照字面, the pattern is characters and not a regex.
        assert!(matches!(
            parse(":%s/a.b/c/f"),
            Ok(Command::Substitute { literal: true, .. })
        ));
        assert!(matches!(
            parse(":%s/a.b/c/g"),
            Ok(Command::Substitute { literal: false, .. })
        ));
        // `c` — 逐處確認, ask before each one.
        assert!(matches!(
            parse(":%s/a/b/c"),
            Ok(Command::Substitute { confirm: true, .. })
        ));
        // A flag that is not implemented says so rather than being dropped.
        assert!(parse(":%s/a/b/z").is_err());
    }

    /// **`,` is a span, as in vim, and `-` spells one too**: `:1,40s` is
    /// forty lines.
    #[test]
    fn a_substitution_takes_a_line_range() {
        assert!(matches!(
            parse(":1-40s/a/b/"),
            Ok(Command::Substitute {
                rows: Rows::Span(Bound::Line(1), Bound::Line(40)),
                ..
            })
        ));
        assert!(matches!(
            parse(":.-$s/a/b/"),
            Ok(Command::Substitute {
                rows: Rows::Span(Bound::Cursor, Bound::Last),
                ..
            })
        ));
        // A bare number is one line, the way `:40s` reads in vi.
        assert!(matches!(
            parse(":40s/a/b/"),
            Ok(Command::Substitute {
                rows: Rows::Span(Bound::Line(40), Bound::Line(40)),
                ..
            })
        ));
        let span = |input: &str| match parse(input) {
            Ok(Command::Substitute {
                rows: Rows::Span(a, b),
                ..
            }) => (a, b),
            other => panic!("{input} is not a span: {other:?}"),
        };
        assert_eq!(span(":1,40s/a/b/"), (Bound::Line(1), Bound::Line(40)));
        assert_eq!(span(":.,$s/a/b/"), (Bound::Cursor, Bound::Last));
        assert_eq!(
            span(":9,3s/a/b/"),
            (Bound::Line(9), Bound::Line(3)),
            "the question is the editor's"
        );
        // More than two ends: the last two, as in vim.
        assert_eq!(span(":1,5,9s/a/b/"), (Bound::Line(5), Bound::Line(9)));
        assert_eq!(span(":1-5,9s/a/b/"), (Bound::Line(5), Bound::Line(9)));
        assert_eq!(span(":9,1,2s/a/b/"), (Bound::Line(1), Bound::Line(2)));
        // Marks, blanks around a `,`, and an end left out, as vim reads them.
        assert_eq!(span(":'a,'bs/a/b/"), (Bound::Mark('a'), Bound::Mark('b')));
        assert_eq!(span(":1 , 2 s/a/b/"), (Bound::Line(1), Bound::Line(2)));
        assert_eq!(span(":2,s/a/b/"), (Bound::Line(2), Bound::Cursor));
        assert_eq!(span(":,3s/a/b/"), (Bound::Cursor, Bound::Line(3)));
        assert!(matches!(
            parse(":'a,'bsort"),
            Ok(Command::Sort {
                rows: Some(Rows::Span(Bound::Mark('a'), Bound::Mark('b'))),
                ..
            })
        ));
    }

    /// 主題與深淺是兩條命令，不是一條命令的兩個位置（#449）。
    ///
    /// `:theme light` and `:theme moxiang dark` would make 「主題」 name two
    /// things on one line, so dark, light and system are `:theme-mode`'s.
    #[test]
    fn a_theme_and_a_mood_are_two_questions() {
        use Mood::*;
        assert_eq!(
            parse(":theme heibai"),
            Ok(Command::Theme {
                name: Some("heibai".into()),
                mood: None
            })
        );
        assert_eq!(
            parse(":theme-mode light"),
            Ok(Command::Theme {
                name: None,
                mood: Some(Light)
            })
        );
        // **The mood is not a theme's name.** `light` is a word
        // `:theme` hands on to the front end as a theme nobody has,
        // which is the right answer: there is no theme called 「淺」.
        assert_eq!(
            parse(":theme light"),
            Ok(Command::Theme {
                name: Some("light".into()),
                mood: None
            })
        );
        // …and a line that asks both is a line that asks one too many.
        assert!(matches!(
            parse(":theme moxiang dark"),
            Err(CommandError::TakesNoArgument {
                command: "theme",
                ..
            })
        ));

        // The menu lists the themes under one and the moods under the other.
        let themes: Vec<String> = complete("theme ").iter().map(Choice::written).collect();
        assert_eq!(
            themes,
            [
                "ink",
                "one-dark",
                "github",
                "monokai",
                "dracula",
                "tokyo-night",
                "catppuccin",
                "gruvbox",
                "bw",
                "morandi"
            ],
            "the menu lists what can be typed — ASCII, with the pinyin as an alias"
        );
        let moods: Vec<String> = complete("theme-mode ")
            .iter()
            .map(Choice::written)
            .collect();
        assert_eq!(moods, ["system", "dark", "light"]);
        // The shortest spelling the menu offers has to work.
        let short = shortest("theme", COMMANDS.iter().map(|c| c.name));
        assert!(parse(&format!(":{} dracula", short.unwrap_or("theme"))).is_ok());
        // And the name it lost is a signpost now, not a silence.
        assert_eq!(
            CommandError::Unknown("appearance".into()).to_string(),
            crate::say!("cmd.no-such-command-but", "appearance", "`:theme`")
        );
    }

    #[test]
    fn every_short_form_the_menu_offers_actually_parses() {
        // The menu prints `check (ch)` next to every word it offers, and that
        // parenthesis is a promise: type those two letters and you get this.
        // The arms of `parse` match whole words, so for a year most of those
        // promises were broken — `:table ch`, `:render f`, `:buffer n`,
        // `:clipboard y` — and nothing said so, because the abbreviation is
        // worked out from the word list while the parser is written by hand.
        //
        // Now `spell_out` writes the words out before the arms see them, and
        // this walks every list to hold it to account: the short spelling has
        // to parse to **the same command** the whole word does. Only words
        // that need no argument can be asked outright; a word that takes one
        // is walked into instead, so `:table ru li` is covered as well.
        fn check(prefix: &str, list: &'static [Word]) {
            for word in list {
                let short = shortest(word.name, list.iter().map(|o| o.name));
                let full = format!("{prefix} {}", word.name);
                if let Some(short) = short {
                    let abbreviated = format!("{prefix} {short}");
                    assert_eq!(
                        parse(&abbreviated),
                        parse(&full),
                        "the menu offers `{short}` for `{}`",
                        word.name
                    );
                }
            }
        }
        for entry in COMMANDS {
            // Every parameter, at the position it stands in: the words of the
            // second slot are reached by writing something in the first.
            for (at, param) in entry.params.iter().enumerate() {
                let Some(list) = param.words() else { continue };
                let ahead: String = entry.params[..at]
                    .iter()
                    .map(|p| match p.words().and_then(|l| l.first()) {
                        Some(w) => format!(" {}", w.name),
                        None => " x".to_string(),
                    })
                    .collect();
                check(&format!(":{}{ahead}", entry.name), list);
            }
        }
    }

    #[test]
    fn a_shot_says_which_picture_and_the_menu_can_say_it_for_you() {
        let shot = |line: &str| match parse(line) {
            Ok(Command::Screenshot { shot, .. }) => shot,
            other => panic!("{line}: {other:?}"),
        };
        // Bare is the clipboard, and `screen` is the same thing said aloud.
        assert_eq!(shot(":shot"), Shot::Screen);
        assert_eq!(shot(":shot screen"), Shot::Screen);
        assert_eq!(
            shot(":shot!"),
            Shot::Screen,
            "the bang is the editor's to refuse"
        );
        let file = |how, path: Option<&str>| Shot::File {
            how,
            path: path.map(str::to_string),
        };
        assert_eq!(shot(":shot png"), file(ShotFormat::Png, None));
        assert_eq!(shot(":shot html"), file(ShotFormat::Html, None));
        assert_eq!(shot(":shot txt"), file(ShotFormat::Text, None));
        // A name may hold spaces, so the split is once and not by whitespace.
        assert_eq!(
            shot(":shot html 給編輯 二稿.html"),
            file(ShotFormat::Html, Some("給編輯 二稿.html"))
        );
        // A prefix is the word it starts, the way every other word list works.
        assert_eq!(shot(":shot p"), file(ShotFormat::Png, None));
        assert_eq!(shot(":shot h"), file(ShotFormat::Html, None));
        // A name the clipboard cannot keep is refused, not dropped — and the
        // refusal does not pretend the name was the problem.
        assert!(matches!(
            parse(":shot screen 圖.png"),
            Err(CommandError::TakesNoArgument { value, .. }) if value == "圖.png"
        ));
        // …and a word that is no picture at all names itself in the refusal.
        assert!(matches!(
            parse(":shot jpeg"),
            Err(CommandError::InvalidArgument { value, .. }) if value == "jpeg"
        ));
        // The panel the writer opens on `:shot ` — not empty, because the
        // argument is not a free string.
        let words: Vec<String> = complete("shot ").iter().map(Choice::written).collect();
        assert_eq!(words, ["screen", "png", "html", "txt"]);
    }

    /// **A subcommand written with a space is refused, not swallowed.**
    ///
    /// This tree spells its subcommands with a hyphen. Text left over after a
    /// command has read every parameter it declared is not dropped in silence,
    /// where it would look exactly like success: `:word show off` would print
    /// the report with the tinting still on, and `:buffer next` open the picker
    /// having eaten `next`.
    ///
    /// Warning: `:write all` would write a file. `:write` takes a path, so `all`
    /// is a legal one: a copy of the manuscript would appear in the working
    /// directory called `all`, the status line say 「抄了一份到 all」, and every
    /// other modified buffer stay unsaved.
    ///
    /// Warning: **the guard under a parameter that eats the line is the later half**.
    /// The leftover rule above sees only what no parameter took,
    /// and a `Path` or a `Free` takes everything — so `:wiki panel on` would
    /// look up an entry named 「panel on」 and say 「這本書還没有百科」, and
    /// `:search project` search a path of that name. Nine commands have the
    /// hole, and one rule covers them.
    #[test]
    fn a_subcommand_written_with_a_space_says_the_spelling() {
        for (line, name, word) in [
            (":word mark off", "word", "mark"),
            (":buffer next", "buffer", "next"),
            (":write all", "write", "all"),
            (":write as", "write", "as"),
            // The nine whose first parameter would otherwise have swallowed it.
            (":wiki reload", "wiki", "reload"),
            (":wiki edit", "wiki", "edit"),
            (":search project", "search", "project"),
            (":replace buffers", "replace", "buffers"),
            (":table check", "table", "check"),
            (":theme mode", "theme", "mode"),
            (":indent tab", "indent", "tab"),
            (":pipe to wc -l", "pipe", "to"),
            (":view-wrap width 40", "view-wrap", "width"),
        ] {
            match parse(line) {
                Err(CommandError::MeansTheHyphenatedOne { command, word: got }) => {
                    assert_eq!((command, got.as_str()), (name, word), "{line}");
                }
                other => panic!("{line} should name the spelling, got {other:?}"),
            }
        }
        // A leftover that is not a subcommand still says it is extra.
        assert!(matches!(
            parse(":word zzz"),
            Err(CommandError::TakesNoArgument { value, .. }) if value == "zzz"
        ));
        // …and the hyphenated spellings themselves go through.
        assert!(parse(":word-mark off").is_ok());
        assert!(parse(":buffer-next").is_ok());
        // A file really called `all` is still writable, spelled as a path.
        assert!(matches!(parse(":write ./all"), Ok(Command::Write(Some(p))) if p == "./all"));
        // **And what the parameter itself takes is still its own.** Only a
        // word that names a command of this family is read as the hyphenated
        // one, and a word the parameter declares wins even then.
        assert!(
            parse(":wiki 百科").is_ok(),
            "an entry whose name is not a subcommand"
        );
        assert!(parse(":search src/main.rs").is_ok());
        assert!(parse(":theme 墨香").is_ok());
        assert!(parse(":indent basic").is_ok(), "a level `:indent` declares");
        assert!(parse(":view-wrap-width 24").is_ok());
        assert!(parse(":view-wrap-height 0").is_ok());
        assert!(parse(":table 3x4").is_ok());
    }

    #[test]
    fn a_table_says_how_its_columns_are_told_apart() {
        use crate::table::{Rules, Stroke};
        let rules = |line: &str| match parse(line) {
            Ok(Command::SetTableRules(r)) => r,
            other => panic!("{line}: {other:?}"),
        };
        assert_eq!(rules(":table-rules"), None, "bare, it only reports");
        assert_eq!(rules(":table-rules off"), Some(Rules::Off));
        assert_eq!(rules(":table-rules color"), Some(Rules::Colour));
        assert_eq!(rules(":table-rules colour"), Some(Rules::Colour));
        for line in [":table-rules line", ":table-rules line solid"] {
            assert_eq!(rules(line), Some(Rules::Line(Stroke::Solid)), "{line}");
        }
        assert_eq!(
            rules(":table-rules line dash"),
            Some(Rules::Line(Stroke::Dash))
        );
        assert_eq!(
            rules(":table-rules line double"),
            Some(Rules::Line(Stroke::Double))
        );
        assert!(parse(":table-rules squiggly").is_err());
        // …and the menu lists them, the way a finished word does.
        let words: Vec<String> = complete("table-rules ")
            .iter()
            .map(Choice::written)
            .collect();
        assert_eq!(words, ["off", "color", "line"]);
    }

    /// Either command on its own is 「哪一套/哪個深淺」, asked rather than set.
    #[test]
    fn a_theme_is_two_questions_and_either_may_be_left_out() {
        use Mood::*;
        let theme = |line: &str| parse(line).unwrap();
        // Neither half: the way to *ask* where things stand.
        assert_eq!(
            theme(":theme"),
            Command::Theme {
                name: None,
                mood: None
            }
        );
        assert_eq!(
            theme(":theme-mode"),
            Command::Theme {
                name: None,
                mood: None
            }
        );
        // A name the words know is canonicalised; anything else is passed on
        // as typed, because which themes exist is the front end's business.
        for line in [":theme ink", ":theme in"] {
            assert_eq!(
                theme(line),
                Command::Theme {
                    name: Some("ink".into()),
                    mood: None
                },
                "{line}"
            );
        }
        // A name is ASCII — a command line is typed with the IME off — and the
        // pinyin answers for the hand that thinks in Chinese.
        assert_eq!(
            theme(":theme moxiang"),
            Command::Theme {
                name: Some("moxiang".into()),
                mood: None
            }
        );
        assert_eq!(
            theme(":theme heibai"),
            Command::Theme {
                name: Some("heibai".into()),
                mood: None
            }
        );
        for (line, want) in [
            (":theme-mode light", Light),
            (":theme-mode system", System),
            (":theme-mode l", Light),
        ] {
            assert_eq!(
                theme(line),
                Command::Theme {
                    name: None,
                    mood: Some(want)
                },
                "{line}"
            );
        }
        // An unknown name is not a *syntax* error: it is answered where the
        // colours are.
        assert_eq!(
            theme(":theme solarized"),
            Command::Theme {
                name: Some("solarized".into()),
                mood: None
            }
        );
        // And the ground behind 品色 is its own switch, off by default.
        assert_eq!(parse(":theme-fill"), Ok(Command::ThemeFill(Switch::Flip)));
        assert_eq!(
            parse(":theme-fill on"),
            Ok(Command::ThemeFill(Switch::To(true)))
        );
    }

    /// What a menu row says, and what it leaves out.
    ///
    /// Three rules, and every one of them is about what a reader could not
    /// have worked out for themselves. A column of `(rec)` `(rel)` `(red)`
    /// `(lay)` `(sho)` says only 「the first three letters work」, which the
    /// prefix rule already says about every command in the list.
    #[test]
    fn a_row_prints_the_spellings_a_reader_could_not_have_guessed() {
        let row = |typed: &str, name: &str| -> String {
            complete(typed)
                .into_iter()
                .find(|c| c.name == name)
                .map(|c| format!("{}{}", c.leading, c.shown()))
                .unwrap_or_else(|| panic!("`{name}` is not in the list for `{typed}`"))
        };

        // A head, its declared short spelling, and how many stand behind it —
        // the count last, where it reads as a remark about the row rather than
        // part of the name.
        assert_eq!(row("", "write"), ":write (w) +6");
        // A family with no head of its own keeps the hyphen, which is what
        // says it is a family and not a command, and nothing else: `view-w` is
        // `view-wrap`'s spelling, not the thirteen's.
        assert_eq!(row("", "view-"), ":view- +26");
        assert_eq!(row("", "check-"), ":check- +8");
        // …and a stem is a stem however many are under it.
        assert_eq!(row("", "markdown-"), ":markdown- +2");
        // …while a name that merely begins the same way is no relation:
        // `shot` starts with `sh` and belongs to nobody.
        assert_eq!(row("", "shot"), ":shot");
        // **A clipped name longer than two is left out**, declared or not:
        // `red` is `:redo`'s own alias and says nothing `:re` did not.
        assert_eq!(row("", "redo"), ":redo");
        assert_eq!(row("", "recover"), ":recover");
        // …and two characters is worth knowing however it was arrived at.
        // `:theme` grew two children — `-mode` and `-fill`.
        assert_eq!(row("", "theme"), ":theme (th) +2");
        assert_eq!(row("", "quit"), ":quit (q) +4");
        // A **different word** is worth knowing at any length: none of these
        // could be read off the name.
        assert_eq!(row("", "open"), ":open (o e edit)");
        assert_eq!(row("", "count"), ":count (wc) +2");
        assert_eq!(row("", "format"), ":format (fmt)");
        // A folded command's shortcut is not a row of its own:
        // typing it opens the command's whole row, the shortcut in brackets.
        let listed: Vec<&str> = complete("").iter().map(|c| c.name).collect();
        assert!(!listed.contains(&"wq") && !listed.contains(&"bc"));
        assert_eq!(row("wq", "write-quit"), ":write-quit (wq)");
        assert_eq!(row("bc", "buffer-close"), ":buffer-close (bc)");
        assert_eq!(row("wqa", "write-quit-all"), ":write-quit-all (wqa xa)");
        // `:x` is **not** `:wq` — it is `:exit`, which writes only what changed.
        assert_eq!(row("", "exit"), ":exit (x xit)");
    }

    /// **Half a name still finds the command** (#373). A reader who remembers
    /// 「discover」 and not 「word」 has named the thing, and the menu owes them
    /// the thing — the same debt #223 paid when `discover` was a word under
    /// `:word` rather than the second half of `:word-discover`.
    ///
    /// Only when nothing matched at the top level, which is what keeps `:d`
    /// about `:diff` rather than about every command with a `d` in it.
    #[test]
    fn half_a_name_finds_the_command_it_is_half_of() {
        let found =
            |typed: &str| -> Vec<String> { complete(typed).iter().map(|c| c.written()).collect() };
        // …and a word shared by a whole family answers with the family (#452).
        assert_eq!(
            found("discover"),
            [
                "word-discover",
                "word-discover-working",
                "word-discover-project"
            ]
        );
        // `close` is vim's `:close` now, its own alias.
        assert_eq!(found("close"), ["quit-window"]);
        assert_eq!(
            found("footnote"),
            ["markdown-footnote", "markdown-footnote-inline"]
        );
        // Two commands can share a word, and then both are the answer —
        // **not** the two families they came from, which is what a fold would
        // have made of them.
        assert_eq!(found("punct"), ["check-punct", "view-punct"]);
        // **`vert` 是兩條真命令的前綴**：`:vertical` 和 `:vertical-keys` 都在頂層，
        // 答的就是它們兩個，不往下挖參數——而深搜本來就是「頂層找不着纔往下挖」。
        assert_eq!(found("vert"), ["vertical", "vertical-keys"]);
        // …and a prefix that names something at the top level is answered
        // with the commands it begins, nothing dredged up from below them
        // (no `:git-diff`).
        assert_eq!(
            found("diff"),
            [
                "diff",
                "diff-align",
                "diff-fold",
                "diff-get",
                "diff-mark",
                "diff-marked",
                "diff-put",
                "diff-report",
                "diff-swap"
            ]
        );
    }

    /// Print the menu the way it is drawn, for looking at.
    #[test]
    #[ignore = "a listing, not a test"]
    fn the_menu_as_it_is_drawn() {
        for c in complete("") {
            println!("{}{}", c.leading, c.shown());
        }
    }

    #[test]
    fn completion_narrows_as_the_command_is_typed() {
        // **Every command, and every spelling that is one** (#363). An alias
        // that names a whole line is in the list beside the names, because an
        // alias is another name for the command and not a shortcut to it.
        // **Folded into families** (#369). `:` alone is glanced at rather
        // than read, so the twelve `view-…` stand as one row until something
        // narrows them — and the whole list is still there for `::` to search.
        assert!(
            complete("").len() < COMMANDS.len(),
            "`:` alone folds the families: {}",
            complete("").len()
        );
        assert!(
            complete("view").len() >= 12,
            "typing the head opens the family: {}",
            complete("view").len()
        );
        assert_eq!(
            all_choices()
                .iter()
                .filter(|c| c.under.is_empty() && c.family.is_none())
                .count(),
            COMMANDS.len(),
            "and every one of them is still findable"
        );
        // One name, one thing: a setting must not wear the verb's name (#283).
        // `:ruby` is the verb alone, and 排多少 is `:ruby-render`'s, which says
        // its own three words.
        let ruby: Vec<String> = complete("ruby").iter().map(Choice::written).collect();
        assert_eq!(
            ruby,
            [
                "ruby",
                "ruby-auto",
                "ruby-auto-rare",
                "ruby-format",
                "ruby-html",
                "ruby-markdown",
                "ruby-render",
                "ruby-typst"
            ]
        );
        let render: Vec<String> = complete("ruby-render")
            .iter()
            .map(Choice::written)
            .collect();
        assert_eq!(
            render,
            [
                "ruby-render",
                "ruby-render off",
                "ruby-render basic",
                "ruby-render full"
            ]
        );
        // Half a word narrows to the one family, and a family with nothing
        // to choose against opens (#369).
        let rub: Vec<String> = complete("rub").iter().map(Choice::written).collect();
        assert_eq!(
            rub,
            [
                "ruby",
                "ruby-auto",
                "ruby-auto-rare",
                "ruby-format",
                "ruby-html",
                "ruby-markdown",
                "ruby-render",
                "ruby-typst"
            ]
        );
        // The words a finished command takes, under the command itself.
        let format: Vec<String> = complete("ruby-format")
            .iter()
            .map(Choice::written)
            .collect();
        assert_eq!(
            format,
            [
                "ruby-format",
                "ruby-format html",
                "ruby-format typst",
                "ruby-format markdown"
            ]
        );
        // **An alias is another name, not a shortcut** (#363) — and once a
        // command's name is one word, that is all a short spelling has to be
        // (#368): `bc` is `buffer-close`'s declared alias, exactly as `wq` is
        // `write-quit`'s, with no separate table of two-word lines.
        // `wqa` starts with `wq` too, so `:write-quit-all` is offered beside it;
        // `:wq` itself is still `write-quit`, an exact alias beating a prefix.
        assert_eq!(
            complete("wq").iter().map(|e| e.name).collect::<Vec<_>>(),
            ["write-quit", "write-quit-all"]
        );
        assert_eq!(
            parse(":wq"),
            Ok(Command::WriteQuit {
                path: None,
                force: false
            })
        );
        assert_eq!(
            parse(":wq!"),
            Ok(Command::WriteQuit {
                path: None,
                force: true
            })
        );
        assert_eq!(
            complete("bc").iter().map(|e| e.name).collect::<Vec<_>>(),
            ["buffer-close", "buffer-close-all", "buffer-close-others"]
        );
        assert_eq!(parse(":bc"), Ok(Command::CloseBuffer { force: false }));
        // …and `:b` keeps the family together.
        let under_b: Vec<&str> = complete("b").iter().map(|e| e.name).collect();
        for want in ["buffer", "buffer-close", "buffer-next", "buffer-previous"] {
            assert!(
                want == "buffer" || under_b.contains(&want),
                "{want} missing from {under_b:?}"
            );
        }
        assert!(complete("zzz").is_empty());
    }

    /// helix's typable commands, by helix's names and short spellings; `:sort`
    /// by helix's flags and vim's.
    #[test]
    fn helix_buffer_commands_and_sort_parse() {
        assert_eq!(
            parse(":bco"),
            Ok(Command::CloseOtherBuffers { force: false })
        );
        assert_eq!(
            parse(":buffer-close-others!"),
            Ok(Command::CloseOtherBuffers { force: true })
        );
        assert_eq!(parse(":bca"), Ok(Command::CloseAllBuffers { force: false }));
        assert_eq!(parse(":bca!"), Ok(Command::CloseAllBuffers { force: true }));
        assert_eq!(
            parse(":bcloseother"),
            Ok(Command::CloseOtherBuffers { force: false })
        );
        assert_eq!(
            parse(":bcloseother!"),
            Ok(Command::CloseOtherBuffers { force: true })
        );
        assert_eq!(
            parse(":bcloseall"),
            Ok(Command::CloseAllBuffers { force: false })
        );
        assert_eq!(
            parse(":bcloseall!"),
            Ok(Command::CloseAllBuffers { force: true })
        );
        assert_eq!(
            parse(":wbc"),
            Ok(Command::WriteBufferClose {
                path: None,
                force: false
            })
        );
        assert_eq!(
            parse(":wbc! 二.md"),
            Ok(Command::WriteBufferClose {
                path: Some("二.md".into()),
                force: true
            })
        );
        let sort = |reverse, insensitive| {
            Ok(Command::Sort {
                how: SortHow {
                    reverse,
                    insensitive,
                    ..SortHow::default()
                },
                rows: None,
            })
        };
        assert_eq!(parse(":sort"), sort(false, false));
        assert_eq!(parse(":sort!"), sort(true, false));
        assert_eq!(parse(":sort -r"), sort(true, false));
        assert_eq!(parse(":sort --reverse --insensitive"), sort(true, true));
        assert_eq!(parse(":sort -i"), sort(false, true));
        assert_eq!(parse(":sort! i"), sort(true, true));
        assert_eq!(
            parse(":sort r"),
            Err(CommandError::Wants {
                command: "sort",
                value: "r".into(),
                wants: Wants::Said("cmd.takes.sort")
            }),
            "vim's `r` sorts on a match, so it is refused rather than read as reverse"
        );
        let how = |numeric, unique| SortHow {
            numeric,
            unique,
            ..SortHow::default()
        };
        assert_eq!(
            parse(":sort nu"),
            Ok(Command::Sort {
                how: how(true, true),
                rows: None
            })
        );
        assert_eq!(
            parse(":sort n u"),
            Ok(Command::Sort {
                how: how(true, true),
                rows: None
            })
        );
        assert_eq!(
            parse(":%sort n"),
            Ok(Command::Sort {
                how: how(true, false),
                rows: Some(Rows::All)
            })
        );
        assert_eq!(
            parse(":2,3sort"),
            Ok(Command::Sort {
                how: how(false, false),
                rows: Some(Rows::Span(Bound::Line(2), Bound::Line(3)))
            })
        );
        assert_eq!(
            parse(":.-$sort!"),
            Ok(Command::Sort {
                how: SortHow {
                    reverse: true,
                    ..SortHow::default()
                },
                rows: Some(Rows::Span(Bound::Cursor, Bound::Last))
            })
        );
        assert!(matches!(
            parse(":%sort x"),
            Err(CommandError::Wants {
                command: "sort",
                ..
            })
        ));
    }

    /// **`:read !cmd` and a line in front** (vim's `:r !cmd`, `:0r`,
    /// `:$r`); the shell line keeps its quotes and backslashes.
    #[test]
    fn read_takes_a_shell_command_and_a_line() {
        let shell = |what: &str, after| {
            Ok(Command::Read {
                what: what.into(),
                shell: true,
                after,
            })
        };
        assert_eq!(
            parse(":read !printf 'a\\nb'"),
            shell("printf 'a\\nb'", None)
        );
        assert_eq!(parse(":read! ls -l"), shell("ls -l", None));
        assert_eq!(parse(":read!ls"), shell("ls", None));
        assert_eq!(
            parse(":0read !date"),
            shell("date", Some(Rows::Span(Bound::Line(0), Bound::Line(0))))
        );
        assert_eq!(
            parse(":$read notes.md"),
            Ok(Command::Read {
                what: "notes.md".into(),
                shell: false,
                after: Some(Rows::Span(Bound::Last, Bound::Last))
            })
        );
        assert_eq!(
            parse(":read notes.md"),
            Ok(Command::Read {
                what: "notes.md".into(),
                shell: false,
                after: None
            })
        );
        assert_eq!(parse(":read !"), Err(CommandError::MissingArgument("read")));
        assert!(
            !matches!(parse(":r !ls"), Ok(Command::Read { .. })),
            "`:r` stays `:replace`"
        );
    }

    /// **helix's spellings of the buffer walk and `:reload`**.
    #[test]
    fn helixs_buffer_and_reload_spellings() {
        assert_eq!(parse(":bnext"), Ok(Command::NextBuffer));
        assert_eq!(parse(":bprev"), Ok(Command::PreviousBuffer));
        assert_eq!(parse(":rl"), Ok(Command::Reload { force: false }));
        assert_eq!(parse(":rl!"), Ok(Command::Reload { force: true }));
    }

    #[test]
    fn the_short_form_the_menu_shows_is_one_that_works() {
        // The menu prints `:yume (y)`. That has to be true, or it is teaching
        // a spelling that fails — so the same prefix rule resolves the first
        // word of a command line, not only the words after it. And with the
        // family flattened, `y` still reaches the head rather than being torn
        // between it and the eight `yume-…` beside it (#368).
        assert_eq!(parse(":y"), Ok(Command::Yume(Switch::Flip)));
        // Warning: **`:yu` does not work**: `:yuhao` makes that prefix touch two
        // commands. `:y` reaches this one because it is a *declared* alias, and
        // an alias beats a prefix.
        assert_eq!(parse(":yum"), Ok(Command::Yume(Switch::Flip)));
        // `:ta` again: `:target` took the two-letter prefix away when it
        // arrived, and gave it back when the fold put it under `:count`
        // (§5.2.3 ③). Ten abbreviations got shorter that way.
        // The bare name makes a table now, and its default is 3×4's smaller
        // cousin: three rows, three columns.
        assert_eq!(
            parse(":tab"),
            Ok(Command::NewTable {
                rows: 3,
                columns: 3
            })
        );
        assert_eq!(
            parse(":ta"),
            Ok(Command::NewTable {
                rows: 3,
                columns: 3
            })
        );

        // A declared alias beats the prefix rule, so the short spellings
        // people already know keep their meanings: `w` begins `write`, `wq`,
        // `word` and `wheel`, and it is still `write`.
        assert_eq!(parse(":w"), Ok(Command::Write(None)));
        assert_eq!(parse(":e a.md"), Ok(Command::Open("a.md".into())));

        // An ambiguous prefix names nothing rather than guessing.
        assert_eq!(parse(":re"), Err(CommandError::Unknown("re".into())));
        // Warning: **`s` 從歧義變成了一個聲明過的簡寫**：光禿禿的
        // `:s` 開高級搜索那扇面板。`s` 本來夾在 `search`/`set`/`shot`… 中間，
        // 哪個都不算——而聲明出來的簡寫壓過前綴規則，同 `w` 之於 `write`。
        // Under helix it still does; under vim it is `:&` ([`Command::SubstituteAgain`]).
        assert_eq!(
            parse(":s"),
            Ok(Command::SubstituteAgain {
                keep_flags: false,
                flags: String::new(),
                rows: None,
                bare: true
            })
        );
        assert_eq!(
            parse(":r"),
            Ok(Command::OpenReplace {
                scope: crate::search_panel::Where::Buffer,
                reshape: false
            })
        );
        // 帶分隔符的那一種還是 vi 的一次性替換，兩條路分得清。
        assert!(matches!(parse(":s/天/X/"), Ok(Command::Substitute { .. })));

        // And what the menu shows is worked out from the table it is showing,
        // so a new command that collides lengthens it in the same edit.
        //
        // Worked out over the **names and the aliases** together, because both
        // are things `resolve` matches: `ro` names no other command and would
        // have been offered for `:table-jump`, while `ro` is `:readonly`'s declared
        // alias and an alias beats a prefix.
        let short = |name: &'static str| {
            shortest(
                name,
                COMMANDS
                    .iter()
                    .filter(|c| c.name != name)
                    .flat_map(|c| std::iter::once(c.name).chain(c.aliases.iter().copied())),
            )
        };
        // `yuhao` holds `y` and `yu` as prefixes, so the shortest *prefix* is
        // `yum`; the menu prints `(y)` anyway, because that is a declared
        // alias and the menu lists those first.
        assert_eq!(short("yume"), Some("yum"));
        assert_eq!(
            short("render"),
            Some("ren"),
            "recover and redo are in the way"
        );
        assert_eq!(short("cd"), None, "nothing shorter than the whole word");
        // `r` and `ro` are both taken — the second by `:readonly`'s alias —
        // so `:table-jump` is offered with no short form at all, the way `:cd` is.
        assert_eq!(short("row"), None, "`ro` is `:readonly`'s");
        // Over what `complete` actually hands the menu, not over a second
        // derivation of it — the menu prints `Choice::short`, so that is the
        // string this has to hold to account.
        for choice in complete("") {
            // A folded family is not an entry and has no spelling of its own
            // (#369) — it stands for the twelve behind it.
            if choice.name.ends_with('-') {
                continue;
            }
            let entry = COMMANDS
                .iter()
                .find(|e| e.name == choice.name)
                .unwrap_or_else(|| panic!("`{}` is in the list and is not a command", choice.name));
            assert_eq!(choice.short, short(entry.name), "one rule, not two");
            if let Some(short) = choice.short {
                // It resolves, **and it resolves to this one**. Checking only
                // that it parsed let `:row (ro)` onto the menu for a year:
                // `:ro` parses, as `:readonly`.
                // Listed under the shape it is typed in rather than as a word:
                // `:!` is never a word on its own, it is the mark the shell
                // command follows.
                let named = resolve(short);
                assert!(
                    entry.name == "!command"
                        || named == entry.name
                        || entry.aliases.contains(&named),
                    "the menu offers `:{short}` for `:{}`, and it names `:{named}`",
                    entry.name
                );
                assert!(
                    parse(&format!(":{short}")).is_ok()
                        || matches!(
                            parse(&format!(":{short}")),
                            Err(CommandError::MissingArgument(_))
                        ),
                    "the menu offers `:{short}` for `:{}`, which does not resolve",
                    entry.name
                );
            }
        }
    }

    #[test]
    fn an_unambiguous_prefix_is_the_word_it_starts() {
        // `:yume-s l` is the whole of starting to type — `yume-s` names only
        // `yume-scheme`, and `l` only 靈明.
        assert_eq!(
            parse(":yume-s l"),
            Ok(Command::SetScheme("lingming".into()))
        );
        assert_eq!(
            parse(":yume-scheme ling"),
            Ok(Command::SetScheme("lingming".into()))
        );
        // `annotation` and `autocompletion` both start with `a`, so `yume-a`
        // alone names neither — the menu shows both, which is the answer.
        assert_eq!(parse(":yume-an"), Ok(Command::YumeAnnotation(None)));
        assert!(matches!(parse(":yume-a"), Err(CommandError::Unknown(_))));
        // No name at all means the one the config asked for.
        assert_eq!(parse(":yume-s"), Ok(Command::SetScheme(String::new())));
        // A prefix that names two words names neither, loudly, rather than
        // quietly meaning whichever was written first.
        assert!(matches!(parse(":yume-x"), Err(CommandError::Unknown(_))));
    }

    /// **The menu lists the common commands first, then the rest**, each
    /// group alphabetical, folded into their families; a name typed whole
    /// (`:e` is `:open`'s) comes before either.
    /// **helix's long names reach yumete's own**, and mean the same thing.
    #[test]
    fn helixs_long_names_are_spellings_of_yumetes_own() {
        for (helix, ours) in [
            (":change-current-directory 稿", ":cd 稿"),
            (":show-directory", ":pwd"),
            (":set-language markdown", ":syntax markdown"),
            (":set-option", ":settings"),
            (":run-shell-command date", ":run-shell-in-buffer date"),
            (":clipboard-paste-after", ":clipboard-paste"),
            (":clipboard-yank-join", ":clipboard-yank"),
        ] {
            assert!(parse(ours).is_ok(), "{ours}");
            assert_eq!(parse(helix), parse(ours), "{helix}");
        }
        // `:lang` stays the interface language, not helix's `set-language`.
        assert_ne!(parse(":lang en"), parse(":syntax en"));
    }

    /// `:x!` and `:wa!`, helix's `exit!` and `write-all!`: the bang forces
    /// the write, as `:wq!` and `:w!` do.
    #[test]
    fn exit_and_write_all_take_a_bang() {
        for line in [":x!", ":xit!", ":exit!"] {
            assert_eq!(
                parse(line),
                Ok(Command::Exit {
                    path: None,
                    force: true
                }),
                "{line}"
            );
        }
        assert_eq!(
            parse(":x"),
            Ok(Command::Exit {
                path: None,
                force: false
            })
        );
        assert_eq!(
            parse(":x! 稿.md"),
            Ok(Command::Exit {
                path: Some("稿.md".into()),
                force: true
            })
        );
        for line in [":wa!", ":write-all!"] {
            assert_eq!(parse(line), Ok(Command::WriteAll { force: true }), "{line}");
        }
        assert_eq!(parse(":wa"), Ok(Command::WriteAll { force: false }));
    }

    /// `:char` is helix's character info, and yumete's: never a signpost
    /// to 單字派.
    #[test]
    fn char_is_the_character_info() {
        assert_eq!(parse(":char"), Ok(Command::CharacterInfo));
        assert_eq!(parse(":character-info"), Ok(Command::CharacterInfo));
    }

    /// **`:redraw` is vim's and helix's name**; `:preview-redraw` is a
    /// second spelling of it and `:redr` vim's short one.
    #[test]
    fn redraw_parses_under_its_spellings() {
        for spelling in [":redraw", ":preview-redraw", ":redr"] {
            assert!(matches!(parse(spelling), Ok(Command::Redraw)), "{spelling}");
        }
        assert!(
            !matches!(parse(":red"), Ok(Command::Redraw)),
            "`:red` stays vim's `:redo`"
        );
    }

    #[test]
    fn a_quiet_spelling_parses_and_is_not_printed() {
        for quiet in QUIET {
            let entry = COMMANDS
                .iter()
                .find(|e| e.aliases.contains(quiet))
                .unwrap_or_else(|| panic!("`{quiet}` is no command's spelling"));
            // Reaching the command is the point: `:run-shell-command` alone
            // asks for the command to run, as `:sh` does.
            assert!(
                !matches!(parse(&format!(":{quiet}")), Err(CommandError::Unknown(_))),
                "{quiet}"
            );
            // The bracketed spellings, word by word: `outline` is a quiet
            // spelling of `sidebar-outline` and also a part of its name.
            let row = complete(entry.name)
                .into_iter()
                .find(|c| c.name == entry.name);
            let spelt = row.as_ref().map(|c| c.spelt().unwrap_or_default());
            assert!(
                spelt
                    .as_ref()
                    .is_some_and(|s| !s.split(' ').any(|w| w == *quiet)),
                "{quiet} is printed: {:?}",
                row.map(|c| c.shown())
            );
        }
    }

    #[test]
    fn vims_names_are_spellings_of_yumetes_own() {
        use crate::window::Split;
        // The full name is yumete's; vim's and helix's words reach it.
        for word in [":vsplit-new", ":vnew", ":vne"] {
            assert_eq!(parse(word), Ok(Command::NewWindow(Split::Beside)), "{word}");
        }
        for word in [":hsplit-new", ":hnew"] {
            assert_eq!(parse(word), Ok(Command::NewWindow(Split::Below)), "{word}");
        }
        for word in [":write-if-changed", ":update", ":up"] {
            assert_eq!(parse(word), Ok(Command::Update), "{word}");
        }
        // A buffer with no name is `:new`; a file by its name is `:open`'s.
        // vim's tab pages have no counterpart, and no spelling here.
        for word in [":new", ":enew", ":ene"] {
            assert_eq!(parse(word), Ok(Command::NewBuffer), "{word}");
        }
        assert!(matches!(
            parse(":enew a.md"),
            Err(CommandError::TakesNoArgument {
                command: "enew",
                ..
            })
        ));
        for word in [":tabnew", ":tabe", ":tabedit"] {
            assert!(parse(word).is_err(), "{word}");
        }
        // `:view-diagnostics` takes helix's five levels as the config does,
        // and names its own three when it refuses.
        for (word, level) in [
            ("off", "off"),
            ("disable", "off"),
            ("error", "basic"),
            ("warning", "basic"),
            ("info", "full"),
            ("hint", "full"),
            ("ba", "basic"),
        ] {
            assert_eq!(
                parse(&format!(":view-diagnostics {word}")),
                Ok(Command::SetEolDiagnostics(Some(level.into()))),
                "{word}"
            );
        }
        let refused = parse(":view-diagnostics loud").unwrap_err().to_string();
        assert!(
            refused.contains("off") && !refused.contains("warning"),
            "{refused}"
        );
        assert!(about_the_line(":view-diagnostics warning").is_ok_and(|said| said.wrong.is_none()));
        // `:settings` takes vim's option words beside a setting's name.
        for word in [":settings ts=4 et", ":set ts=4 et", ":se ts=4 et"] {
            assert_eq!(parse(word), Ok(Command::VimSet("ts=4 et".into())), "{word}");
        }
        assert_eq!(parse(":set tw?"), Ok(Command::VimSet("tw?".into())));
        assert_eq!(parse(":set"), Ok(Command::Settings(None)));
        assert_eq!(
            parse(":settings editor.indent"),
            Ok(Command::Settings(Some("editor.indent".into())))
        );
        assert_eq!(parse(":setl ts=2"), Ok(Command::VimSet("ts=2".into())));
        assert_eq!(
            parse(":setf rust"),
            Ok(Command::SetSyntax(Some("rust".into())))
        );
        // `:sh`'s line is still a shell line under its new name.
        assert_eq!(shell_start("sh ls"), Some(3));
        assert_eq!(shell_start("run-shell-in-buffer ls"), Some(20));
    }

    #[test]
    fn the_menu_lists_the_common_commands_first_each_group_alphabetical() {
        let names = |typed: &str| {
            complete(typed)
                .iter()
                .map(|c| c.name.to_string())
                .collect::<Vec<_>>()
        };
        let all = names("");
        let common: Vec<String> = all.iter().take_while(|n| is_common(n)).cloned().collect();
        assert_eq!(common.len(), COMMON.len(), "{all:?}");
        let key = |n: &String| n.trim_start_matches('!').to_lowercase();
        for group in [&all[..common.len()], &all[common.len()..]] {
            assert!(
                group.windows(2).all(|w| key(&w[0]) <= key(&w[1])),
                "{group:?}"
            );
        }
        assert!(all[common.len()..].iter().all(|n| !is_common(n)));
        // Every common name is a command or a family's head.
        for head in COMMON {
            assert!(
                COMMANDS
                    .iter()
                    .any(|e| e.name == *head || e.name.starts_with(head)),
                "{head}"
            );
        }
        assert_eq!(names("e").first().map(String::as_str), Some("open"));
        assert_eq!(names("w").first().map(String::as_str), Some("write"));
        assert_eq!(names("ru"), ["ruby", "rulers", "run"]);
    }

    /// **`:view-heading-path` is a switch**: bare it flips, and it takes
    /// `on` and `off`.
    #[test]
    fn the_heading_path_is_a_switch() {
        assert_eq!(
            parse(":view-heading-path"),
            Ok(Command::SetHeadingPath(Switch::Flip))
        );
        assert_eq!(
            parse(":view-heading-path on"),
            Ok(Command::SetHeadingPath(Switch::To(true)))
        );
        assert_eq!(
            parse(":view-heading-path off"),
            Ok(Command::SetHeadingPath(Switch::To(false)))
        );
        assert!(parse(":view-heading-path sometimes").is_err());
    }

    /// **`:view-scrollbar-marks` turns one kind at a time**: the kind and
    /// the switch, the kind alone flipping it, and bare it only asks.
    #[test]
    fn scrollbar_marks_take_a_kind_and_a_switch() {
        let marks = |kind: &str, on| Ok(Command::SetScrollbarMarks(Some((kind.to_string(), on))));
        assert_eq!(
            parse(":view-scrollbar-marks changes on"),
            marks("changes", Switch::To(true))
        );
        assert_eq!(
            parse(":view-scrollbar-marks search off"),
            marks("search", Switch::To(false))
        );
        assert_eq!(
            parse(":view-scrollbar-marks problems"),
            marks("problems", Switch::Flip)
        );
        assert_eq!(
            parse(":view-scrollbar-marks selections off"),
            marks("selections", Switch::To(false))
        );
        assert_eq!(
            parse(":view-scrollbar-marks"),
            Ok(Command::SetScrollbarMarks(None))
        );
        assert!(
            parse(":view-scrollbar-marks colours").is_err(),
            "no such kind"
        );
        let words: Vec<&str> = SCROLLBAR_MARKS.iter().map(|w| w.name).collect();
        assert_eq!(
            words,
            crate::editor::ScrollbarMarks::WORDS,
            "one list of kinds"
        );
    }

    /// **`:rulers` sets the columns for the session**: bare, 80 and 100;
    /// `off`, `none` or `0`, none; each column 1 to 400 as the setting holds
    /// it, and a word that is not one refused. `:rules` is not a command.
    #[test]
    fn rulers_take_columns_from_1_to_400_or_off() {
        assert_eq!(parse(":rulers"), Ok(Command::Rulers(vec![80, 100])));
        assert_eq!(parse(":rulers 72 120"), Ok(Command::Rulers(vec![72, 120])));
        assert_eq!(parse(":rulers 1 400"), Ok(Command::Rulers(vec![1, 400])));
        for off in [":rulers off", ":rulers none", ":rulers 0"] {
            assert_eq!(parse(off), Ok(Command::Rulers(Vec::new())), "{off}");
        }
        for bad in [":rulers 401", ":rulers 80 0", ":rulers 80 x"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        assert!(parse(":rules 80").is_err(), "no old name");
    }

    /// **`:outline` opens and closes the outline**, as a writer expects of the
    /// word; how deep it lists is a second command beside it.
    #[test]
    fn outline_is_the_outline_sidebars_switch() {
        use crate::sidebar::Panel;
        for word in [":sidebar-outline", ":outline", ":out", ":ou"] {
            assert_eq!(
                parse(word),
                Ok(Command::Sidebar(Panel::Outline, Switch::Flip)),
                "{word}"
            );
        }
        assert_eq!(
            parse(":outline off"),
            Ok(Command::Sidebar(Panel::Outline, Switch::To(false)))
        );
        assert_eq!(
            parse(":sidebar-outline-level 2"),
            Ok(Command::Outline(Some(2)))
        );
        assert_eq!(
            parse(":sidebar-outline-level 0"),
            Ok(Command::Outline(Some(0)))
        );
        assert_eq!(parse(":sidebar-outline-level"), Ok(Command::Outline(None)));
        assert!(parse(":outline 2").is_err(), "a level is not the switch's");
        // The row names the one short spelling; the longer ones are quiet.
        // It stands with the common commands, outside the folded `sidebar-`.
        let all = complete("");
        let row = all
            .iter()
            .find(|c| c.name == "sidebar-outline")
            .map(|c| c.shown());
        assert_eq!(row.as_deref(), Some("sidebar-outline (ou)"));
        let family = all
            .iter()
            .find(|c| c.name == "sidebar-")
            .and_then(|c| c.family);
        let members = COMMANDS
            .iter()
            .filter(|e| e.name.starts_with("sidebar-"))
            .count();
        assert_eq!(
            family,
            Some(members - 1),
            "the `sidebar-` row counts all but the outline"
        );
    }

    #[test]
    fn a_space_offers_what_may_follow_the_command() {
        // The point of the whole arrangement: nobody has to remember an
        // argument, only a verb. `:view-margin ` says what may come next.
        let words = |line: &str| -> Vec<&str> { complete(line).iter().map(|c| c.name).collect() };
        assert_eq!(words("view-margin "), ["never", "dense", "loose", "always"]);
        assert_eq!(words("view-margin l"), ["loose"]);
        // **這張表就是 `:syntax` 收得了什麼**。少寫一行不是少一條補全，是少一個答案：
        // C 和 Java 不在表上的話，`c` 唯一命中 `css`、`java` 唯一命中 `javascript`，
        // 兩種語言一個都選不到。
        assert_eq!(
            words("syntax "),
            [
                "markdown",
                "typst",
                "text",
                "python",
                "javascript",
                "json",
                "yaml",
                "toml",
                "html",
                "css",
                "ada",
                "c",
                "gas",
                "go",
                "java",
                "nasm",
                "pascal",
                "r",
                "rust"
            ]
        );
        // 補全照舊列出每一個以它開頭的，而**全名解析得到自己**——`c` 和 `java`
        // 不解析成 `css` 和 `javascript`。
        assert_eq!(words("syntax c"), ["css", "c"]);
        assert_eq!(words("syntax java"), ["javascript", "java"]);
        assert_eq!(
            crate::syntax::Syntax::parse("c"),
            Some(crate::syntax::Syntax::Code(crate::code::Language::C))
        );
        assert_eq!(
            crate::syntax::Syntax::parse("java"),
            Some(crate::syntax::Syntax::Code(crate::code::Language::Java))
        );
        // `:layout` 不收參數，兩個方向各自是一條命令。
        assert!(words("layout ").is_empty());

        // A parent command is not a mechanism of its own — its subcommands are
        // simply the words it takes, and they go as deep as they like.
        assert_eq!(words("ruby-render "), ["off", "basic", "full"]);
        assert_eq!(
            words("ruby-html "),
            ["on", "off"],
            "a switch takes its two words"
        );
        // `:view-pages-*` take a count and no words.
        assert!(!words("view-pages-vertical ").contains(&"on"));

        // Where the word being completed starts, so a completion replaces it
        // and not the whole line.
        assert_eq!(complete_at("ruby ht").0, 5);
        assert_eq!(complete_at("preview-fit p").0, 12);
        // One word now, so the completion replaces the whole of it (#368).
        assert_eq!(complete_at("view-margin").0, 0);

        // A command that takes free text says what it wants rather than
        // offering a list it does not have.
        let free = complete("goto ");
        assert_eq!(free.len(), 1);
        assert_eq!(free[0].name, "", "nothing to complete");
        assert_eq!(free[0].help, "cmd.arg.line", "but it says what to type");
        assert!(
            placeholder(free[0].help).contains("行號"),
            "in the reader's language"
        );

        // A path is the caller's business, and a word nothing accepts is
        // nothing rather than the whole list again.
        assert!(complete("write draft.md ").is_empty());
        // …and `:quit` takes nothing at all now: 「全部關掉」 is a command of
        // its own (#368), so what `:quit` offers is the family beside it.
        assert!(complete("quit ").is_empty());
        assert_eq!(
            complete("quit").iter().map(|e| e.name).collect::<Vec<_>>(),
            [
                "quit",
                "quit-all",
                "quit-error",
                "quit-others",
                "quit-window"
            ]
        );
        // **`:qa` is in the list as itself** (#363): an alias is another name
        // for the command, not a shortcut to it, so it narrows like a name.
        assert_eq!(
            complete("qa").iter().map(|e| e.name).collect::<Vec<_>>(),
            ["quit-all"]
        );
        // …and `:q` keeps the family together — `qa` being `quit-all`'s
        // declared alias rather than a line of its own (#368).
        let under_q: Vec<&str> = complete("q").iter().map(|e| e.name).collect();
        assert!(under_q.contains(&"quit"), "{under_q:?}");
        assert!(under_q.contains(&"quit-all"), "{under_q:?}");
    }

    /// A word that names nothing at the depth it was typed at is looked for
    /// **deeper** (#223).
    ///
    /// The reader who types `:vert` has not made a mistake; they have named
    /// the leaf and left out the path. Before this, the answer was nothing at
    /// all — `complete_at` looked the first word up in `COMMANDS`, missed, and
    /// returned an empty list.
    #[test]
    fn a_word_that_names_no_command_is_looked_for_deeper() {
        let written =
            |line: &str| -> Vec<String> { complete(line).iter().map(|c| c.written()).collect() };

        // The case that started it. The whole path is what Tab writes, so the
        // line ends up sayable rather than clever.
        //
        // **`vert` 不往下挖**：`:vertical` 和 `:vertical-keys` 都是頂層的真命令，
        // 而深搜的前提是「頂層一條都找不着」。`horiz` 頂層没有，往下挖到兩處。
        assert_eq!(written("vert"), ["vertical", "vertical-keys"]);
        assert_eq!(
            written("horiz"),
            ["view-pages-horizontal", "export horizontal"]
        );

        // And the fallback reaches past the first level: a scheme's name is
        // two words below `:yume`.
        assert!(
            written("lingming").contains(&"yume-scheme lingming".to_string()),
            "a leaf three deep is still reachable by its own name"
        );

        // What Tab replaces is the word that was typed, and the word starts at
        // the top of the line — so `:vert` becomes `:vertical` and not
        // `:vertvertical`.
        assert_eq!(complete_at("vert").0, 0);

        // **Only when nothing matched at this depth.** `:t` names commands, so
        // it is answered about those and not buried under every grandchild of
        // the tree that happens to start with a `t`.
        let shallow = written("t");
        assert!(
            shallow.iter().all(|w| !w
                .trim_end_matches(|c: char| !c.is_whitespace())
                .contains(' ')
                || w.contains('…')),
            "{shallow:?}"
        );
        assert!(shallow.len() > 1, "several commands start with t");

        // Deeper down it works the same way: `:yume` knows no word `ling`, so
        // the offer comes from below it — and carries only the part still
        // missing, because `yume ` is already on the line.
        let under_yume: Vec<String> = complete("yume-scheme ling")
            .iter()
            .map(|c| c.written())
            .collect();
        assert!(
            under_yume.contains(&"lingming".to_string()),
            "{under_yume:?}"
        );

        // An empty prefix is not a question, and must never dump the tree.
        assert!(complete("nosuchcommandanywhere ").is_empty());
    }

    /// `::` searches the whole tree, so the whole tree has to be in the list
    /// (#224): every command, and every word under every command, each one
    /// carrying the path a reader would have to type to reach it.
    #[test]
    fn the_flat_list_holds_the_whole_tree() {
        let all = all_choices();
        let written: Vec<String> = all.iter().map(|c| c.written()).collect();
        for one in [
            "table",
            "table-sort",
            "table-render window",
            "view-wrap",
            "vertical",
            "yume-scheme lingming",
            "theme dracula",
        ] {
            assert!(
                written.iter().any(|w| w == one),
                "`:{one}` is not in the flat list, so `::` cannot find it:\n{written:#?}"
            );
        }
        // Nothing is listed twice: a duplicate is two rows saying the same
        // thing, which in a ranked list reads as two different answers.
        let mut seen = std::collections::BTreeSet::new();
        let twice: Vec<&String> = written.iter().filter(|w| !seen.insert(*w)).collect();
        assert!(twice.is_empty(), "listed twice: {twice:?}");
        // Every row can say what it does — the ranking has nothing to read
        // otherwise, and the menu would draw a blank line.
        for choice in &all {
            assert!(
                !choice.help.is_empty() || choice.name.is_empty(),
                "`{}` has no help, so it cannot be found by what it does",
                choice.written()
            );
        }
    }

    /// The other direction of `every_listed_command_parses`: a command that
    /// works but is not in the table is invisible, and the menu is the only way
    /// most of these are ever found. The table cannot be derived from `parse`,
    /// which is a `match` on literals — so this is the thing that notices when
    /// the two drift apart.
    #[test]
    fn every_command_worth_finding_is_listed() {
        for name in [
            "open",
            "write",
            "quit",
            "goto",
            "count",
            "check-usage",
            "search",
            "diff",
            "sidebar-outline-level",
            "export",
            "ruby",
            "yume",
            "buffer",
            "clipboard-yank",
            // 没有 `:layout`；方向是 `:vertical` 這一個開關。
            "vertical",
            "view-wrap",
            "wheel",
            "table",
        ] {
            assert!(
                COMMANDS.iter().any(|e| e.name == name),
                "`:{name}` works but is not in the command list, so nothing shows it"
            );
        }
    }

    /// Every name in the list must actually parse, or the menu would offer
    /// commands that do not exist.
    #[test]
    fn every_listed_command_parses() {
        /// Build a well-formed line by walking what the command says it takes.
        ///
        /// Derived rather than listed, so a command added to the table is
        /// checked without anybody remembering to add it here too — and so a
        /// subcommand that the parser does not actually accept is caught the
        /// moment it is offered by completion.
        fn sample(name: &str, params: &[Param]) -> String {
            let mut line = format!(":{name}");
            for param in params {
                let word = match param {
                    _ if param.words().is_some_and(|l| !l.is_empty()) => {
                        let list = param.words().unwrap_or_default();
                        // `screen` refuses a file name on purpose, so the
                        // sample takes the one that wants one.
                        match name == "shot" {
                            true => "png".to_string(),
                            false => list[0].name.to_string(),
                        }
                    }
                    Param::Path => "a.md".to_string(),
                    Param::Schemes => "lingming".to_string(),
                    Param::Settings => String::new(),
                    // A word only this command knows the shape of.
                    Param::Free(_) => match name {
                        "grep" | "run" | "pipe" | "run-shell-in-buffer" | "replace" => "x",
                        "table-new" => "3x4",
                        "sort" | "sort-sections" => "-r",
                        _ => "1",
                    }
                    .to_string(),
                    Param::Words { .. } | Param::WordsOr { .. } | Param::Options(_) => {
                        String::new()
                    }
                };
                if word.is_empty() {
                    break;
                }
                line.push(' ');
                line.push_str(&word);
            }
            line
        }

        for entry in COMMANDS {
            let line = match entry.name {
                "s/pat/rep/" => ":s/a/b/".to_string(),
                // Listed under the shape it is typed in, not as a word.
                "!command" => ":!echo hi".to_string(),
                name => sample(name, entry.params),
            };
            assert!(parse(&line).is_ok(), "{line} does not parse");
            // Every *word* a command offers has to parse too, not only the
            // first — completion offering a word the parser rejects is the
            // exact drift this table exists to catch.
            for word in entry
                .params
                .first()
                .and_then(Param::words)
                .unwrap_or_default()
            {
                // **Either shape, because a value may have rules of its own.**
                // `:table-find row` is a search with nothing to search for and
                // `:shot screen a.md` is a picture the clipboard has nowhere to
                // put — each is refused, and each has a sibling spelling that
                // is not. What this holds the table to is that every word it
                // offers stands in *some* line the parser accepts.
                let filled = sample(entry.name, &entry.params[1..]);
                let tail = filled
                    .strip_prefix(&format!(":{}", entry.name))
                    .unwrap_or("");
                let bare = format!(":{} {}", entry.name, word.name);
                let whole = format!("{bare}{tail}");
                assert!(
                    parse(&bare).is_ok() || parse(&whole).is_ok(),
                    "neither `{bare}` nor `{whole}` parses"
                );
            }
            // Every spelling the table declares, not just the first: a table
            // that says `:e` opens a file and a parser that exports one is
            // exactly the drift this test exists to catch.
            for alias in entry.aliases {
                let line = match *alias {
                    "o" | "e" | "edit" | "mv" => format!(":{alias} a.md"),
                    "gr" => ":gr x".to_string(),
                    "ex" => ":ex html".to_string(),
                    "md" => ":md footnote".to_string(),
                    "insert-output" | "append-output" | "sh" | "run-shell-command" => {
                        format!(":{alias} date")
                    }
                    "norm" => ":norm x".to_string(),
                    "dm" => ":dm 1+1".to_string(),
                    alias => format!(":{alias}"),
                };
                assert!(parse(&line).is_ok(), "alias {alias} does not parse");
            }
        }
    }

    #[test]
    fn reports_errors() {
        assert_eq!(parse(":"), Err(CommandError::Empty));
        // Warning: **`:open` is not in this list any more**: with no
        // path it is the picker, not a missing argument. `:write-as` stands in
        // for the shape — a command that really does need one.
        assert_eq!(
            parse(":write-as"),
            Err(CommandError::MissingArgument("write-as"))
        );
        assert_eq!(parse(":bogus"), Err(CommandError::Unknown("bogus".into())));
    }
    /// §5.2.3 ④: the signpost tells the truth on both sides.
    ///
    /// `RENAMED` is the one part of `moved_to` that is written down rather
    /// than computed — nothing in the tree remembers that `note` is now
    /// `punct` — so it is the one part that can go stale. Both halves are
    /// checked: the name it disowns must really be gone, and the line it
    /// sends the reader to must really run.
    #[test]
    fn the_signpost_names_a_command_that_exists_and_one_that_does_not() {
        for (was, is) in RENAMED {
            assert!(
                matches!(parse(&format!(":{was}")), Err(CommandError::Unknown(_))),
                "`:{was}` still parses, so the signpost is pointing away from a live command"
            );
            // **A name may have become two** (`:layout` → `:vertical`
            // `:horizontal`), and then both have to exist: half a signpost is
            // the shape this test was written to catch.
            let targets: Vec<&str> = is.split_whitespace().collect();
            assert!(!targets.is_empty(), "`:{was}` points at nothing");
            for one in &targets {
                assert!(
                    names_something(one).is_ok(),
                    "the signpost sends `:{was}` to `:{one}`, which is not a command"
                );
            }
            let said = targets
                .iter()
                .map(|one| format!("`:{one}`"))
                .collect::<Vec<_>>();
            assert_eq!(
                moved_to(was).as_deref(),
                Some(said.join(" ").as_str()),
                "`{was}` should be answered from RENAMED, not by the walk"
            );
        }
    }

    /// **`:vertical` is one switch**: alone it turns the page round, `on` and
    /// `off` name the way, and `:horizontal` says where it went.
    #[test]
    fn vertical_is_one_switch() {
        assert_eq!(parse(":vertical"), Ok(Command::SetLayout(None)));
        assert_eq!(
            parse(":vertical on"),
            Ok(Command::SetLayout(Some(Layout::Vertical)))
        );
        assert_eq!(
            parse(":vertical off"),
            Ok(Command::SetLayout(Some(Layout::Horizontal)))
        );
        assert_eq!(moved_to("horizontal").as_deref(), Some("`:vertical`"));
    }

    /// **`:preview` is the preview's own group**, and `:view-preview` says
    /// where it went, as every renamed command does.
    #[test]
    fn the_preview_answers_to_its_old_name() {
        assert!(matches!(parse(":preview on"), Ok(Command::Preview(_))));
        assert!(matches!(
            parse(":preview-vertical off"),
            Ok(Command::PreviewVertical(_))
        ));
        assert_eq!(moved_to("view-preview").as_deref(), Some("`:preview`"));
    }

    /// The other half of the signpost, the half that cannot go stale.
    ///
    /// Every word the fold moved is reachable by its own name from the parent
    /// it moved under, so a reader who types the old top-level spelling is
    /// told where it went without anyone having written it down.
    #[test]
    fn a_word_that_moved_under_a_parent_says_where_it_went() {
        for (word, sent_to) in [
            // Two owners: `:export` takes it for one page.
            ("hanging", "`:view-hanging` `:export hanging`"),
            // Three owners: `preview` is also the word that puts the first
            // candidate in the text, and `:export-as-preview` ends in it.
            // `:preview` itself is a command, so it is not among them.
            (
                "preview",
                "`:yume-inline-preedit preview` `:export-as-preview`",
            ),
            ("progress", "`:count-progress`"),
            ("merge", "`:check-merge`"),
        ] {
            assert_eq!(moved_to(word).as_deref(), Some(sent_to));
        }
        // Two parents, two answers — ④'s rule, said out loud.
        assert_eq!(
            moved_to("punct").as_deref(),
            Some("`:check-punct` `:view-punct`")
        );
        // A word nothing owns is not answered at all: a wrong signpost is
        // worse than none.
        assert_eq!(moved_to("zzz"), None);
    }

    /// **vim's ex words are answered as vim's** (`NO_SIGNPOST`): `:j`,
    /// `:marks`, `:t` and the rest are vim commands yumete does not have, so
    /// each gets the plain 「no such command」 rather than a pointer to a
    /// command its letters happen to begin. Each must stay unknown, or the
    /// list would be hiding a live command.
    #[test]
    fn vims_ex_words_get_no_wrong_signpost() {
        for word in NO_SIGNPOST {
            assert!(
                matches!(parse(&format!(":{word}")), Err(CommandError::Unknown(_))),
                "`:{word}` parses, so it does not belong in NO_SIGNPOST"
            );
            assert_eq!(moved_to(word), None, "`:{word}`");
        }
        for word in ["j", "ju", "marks", "t", "k", "g", "v", "ret", "ce"] {
            assert_eq!(
                CommandError::Unknown(word.into()).to_string(),
                crate::say!("cmd.no-such-command", word),
                "`:{word}`"
            );
        }
        // A vim command yumete has under another name points to it.
        for (word, now) in [
            ("fold", "`:view-fold`"),
            ("fol", "`:view-fold`"),
            ("next", "`:buffer-next`"),
            ("nex", "`:buffer-next`"),
            ("previous", "`:buffer-previous`"),
            ("previo", "`:buffer-previous`"),
            ("previou", "`:buffer-previous`"),
            ("ed", "`:open`"),
            ("edi", "`:open`"),
            ("clos", "`:quit-window`"),
            ("ya", "`:clipboard-yank`"),
            ("yank", "`:clipboard-yank`"),
            ("file", "`:info`"),
            ("ve", "`:version`"),
            ("asc", "`:character-info`"),
            ("asci", "`:character-info`"),
            ("ascii", "`:character-info`"),
            ("displ", "`:clipboard`"),
            ("displa", "`:clipboard`"),
            ("display", "`:clipboard`"),
            ("vis", "`:open`"),
            ("visu", "`:open`"),
            ("visua", "`:open`"),
        ] {
            assert_eq!(
                CommandError::Unknown(word.into()).to_string(),
                crate::say!("cmd.no-such-command-but", word, now),
                "`:{word}`"
            );
        }
    }

    /// **`:s/找/換/g` 畫成三色，靠的是這一支**。
    ///
    /// 它在每一次按鍵上跑，所以寫到一半的那幾種形狀也得認得。
    #[test]
    fn a_substitution_says_which_part_is_which() {
        use SubstPart::{Find, Flags, Mark, Replace};
        let parts = substitution_parts;
        assert_eq!(
            parts("s/a/b/g"),
            Some(vec![
                ("s/".into(), Mark),
                ("a".into(), Find),
                ("/".into(), Mark),
                ("b".into(), Replace),
                ("/".into(), Mark),
                ("g".into(), Flags),
            ])
        );
        // 範圍跟着 `s` 一起當支架。
        assert_eq!(
            parts("%s/甲/乙/"),
            Some(vec![
                ("%s/".into(), Mark),
                ("甲".into(), Find),
                ("/".into(), Mark),
                ("乙".into(), Replace),
                ("/".into(), Mark),
            ])
        );
        // 寫到一半的三種。
        assert_eq!(parts("s/"), Some(vec![("s/".into(), Mark)]));
        assert_eq!(
            parts("s/a"),
            Some(vec![("s/".into(), Mark), ("a".into(), Find)])
        );
        assert_eq!(
            parts("s/a/"),
            Some(vec![
                ("s/".into(), Mark),
                ("a".into(), Find),
                ("/".into(), Mark)
            ])
        );
        // 分隔符不是斜杠也認，轉義的那一個不算分隔符。
        assert_eq!(
            parts("s,a,b,"),
            Some(vec![
                ("s,".into(), Mark),
                ("a".into(), Find),
                (",".into(), Mark),
                ("b".into(), Replace),
                (",".into(), Mark),
            ])
        );
        assert_eq!(
            parts("s/a\\/b/c/"),
            Some(vec![
                ("s/".into(), Mark),
                ("a\\/b".into(), Find),
                ("/".into(), Mark),
                ("c".into(), Replace),
                ("/".into(), Mark),
            ])
        );
        // 不是替換的一概不上色。
        assert_eq!(parts("set"), None);
        assert_eq!(parts("s"), None);
        assert_eq!(parts("s abc"), None);
        assert_eq!(parts("write"), None);
    }

    /// **A quoted path arrives without its quotes**.
    ///
    /// `:w "a.txt"` must not write a file whose name has the quotes in it, nor
    /// `:w "a b.txt"` one with quotes *and* a space. The answers below are
    /// helix 25.07.1's, measured in a pty by reading which file landed on
    /// disk; the whole table is on [`unquote`].
    #[test]
    fn a_quoted_path_arrives_without_its_quotes() {
        let named = |line: &str| match parse(line) {
            Ok(Command::Write(path)) => path,
            other => panic!("{line}: {other:?}"),
        };
        assert_eq!(named(r#":w "a.txt""#).as_deref(), Some("a.txt"));
        assert_eq!(named(r#":w "a b.txt""#).as_deref(), Some("a b.txt"));
        assert_eq!(named(":w 'a.txt'").as_deref(), Some("a.txt"));
        // **A backslash escapes only where it is not a path separator.**
        // `unquote` has said so since it was written, and the assertion did
        // not: it wanted the unix answer on both platforms, so CI was red on
        // Windows alone from the day this test landed.
        let escaped = match cfg!(windows) {
            true => r"a\ b.txt",
            false => "a b.txt",
        };
        assert_eq!(named(r":w a\ b.txt").as_deref(), Some(escaped));
        // Inside quotes nothing is special, which is helix's answer too.
        assert_eq!(named(r":w 'a\ b.txt'").as_deref(), Some(r"a\ b.txt"));
        // A quote that does not open the argument is a character in a name.
        assert_eq!(named(r#":w a"b.txt"#).as_deref(), Some(r#"a"b.txt"#));
        assert_eq!(
            named(r#":w pre"fix".txt"#).as_deref(),
            Some(r#"pre"fix".txt"#)
        );
        // And the bare path is untouched, which is nearly every path there is.
        assert_eq!(named(":w 第三章.md").as_deref(), Some("第三章.md"));
    }

    /// **An unterminated quote is refused, not written**.
    ///
    /// helix writes nothing and says `'write': unterminated token a.txt`.
    /// Writing `"a.txt` instead would make a file nobody can name again
    /// without quoting it.
    #[test]
    fn an_unterminated_quote_is_refused() {
        assert!(matches!(
            parse(r#":w "a.txt"#),
            Err(CommandError::Wants {
                command: "write",
                ..
            })
        ));
        assert!(matches!(
            parse(":o 'a.txt"),
            Err(CommandError::Wants {
                command: "open",
                ..
            })
        ));
    }

    /// **The text of a `:pipe` keeps its quotes**, because a shell reads it.
    #[test]
    fn a_shell_line_is_not_unquoted() {
        assert_eq!(
            parse(r#":pipe sed 's/a/b/'"#),
            Ok(Command::Pipe(r#"sed 's/a/b/'"#.to_string()))
        );
    }

    /// **One separator list for both parsers**.
    ///
    /// `--shot=80,6` was taken and `:table 3,4` said 「不認得「3,4」」. The
    /// comma had been added to `--shot` for a reason that applies to both:
    /// it is what everyone tries first.
    #[test]
    fn a_size_is_two_numbers_however_they_are_separated() {
        for spec in ["3x4", "3X4", "3×4", "3*4", "3,4", "3 4"] {
            assert_eq!(
                parse(&format!(":table {spec}")),
                Ok(Command::NewTable {
                    rows: 3,
                    columns: 4
                }),
                "{spec}"
            );
        }
    }

    /// **The bang of `:replace!` is read**.
    ///
    /// It was in [`FORCEABLE`] and nothing looked at it, so the panel refused
    /// a replacement that reshaped a grid and told the writer to 「add the t
    /// flag」 — which cannot be typed into a panel. All four spellings take
    /// it, because the permission belongs to the panel.
    #[test]
    fn the_bang_of_replace_is_the_panels_permission() {
        use crate::search_panel::Where;
        let reshape = |line: &str| match parse(line) {
            Ok(Command::OpenReplace { reshape, .. }) => reshape,
            other => panic!("{line}: {other:?}"),
        };
        for name in [
            "replace",
            "replace-buffers",
            "replace-working",
            "replace-project",
        ] {
            assert!(!reshape(&format!(":{name}")), ":{name}");
            assert!(reshape(&format!(":{name}!")), ":{name}!");
        }
        assert_eq!(
            parse(":replace! 稿"),
            Ok(Command::OpenReplace {
                scope: Where::Named("稿".into()),
                reshape: true,
            })
        );
    }

    /// All digits is a line number, however many of them there are.
    #[test]
    fn a_number_too_big_for_a_line_is_still_a_number() {
        // `usize::MAX` itself parses, and the editor clamps it to the last line.
        assert_eq!(
            parse(":18446744073709551615"),
            Ok(Command::GotoLine(usize::MAX))
        );
        // One more digit is a line too big, not a command that does not exist.
        let too_big = parse(":18446744073709551616");
        assert_eq!(
            too_big,
            Err(CommandError::LineTooBig("18446744073709551616".into()))
        );
        let said = too_big.unwrap_err().to_string();
        assert!(
            !said.contains("命令") && !said.contains("command"),
            "{said}"
        );
    }

    /// A shell verb is named by the parser's prefix rule, as it runs.
    #[test]
    fn a_shell_verb_by_its_prefix_is_still_a_shell_line() {
        assert_eq!(shell_start("!ls"), Some(1));
        assert_eq!(shell_start("pipe sort"), Some(5));
        assert_eq!(shell_start("pip sort"), Some(4));
        assert_eq!(parse("pip sort"), Ok(Command::Pipe("sort".into())));
        assert_eq!(shell_start("pipe-a cat"), Some(7));
        assert_eq!(shell_start("pip"), None, "a word still being typed");
        assert_eq!(shell_start("write a.md"), None);
    }
}

#[cfg(test)]
mod which_commands_are_overloaded {
    /// **裸命令做的事，和帶參數做的事，是不是同一件事**。
    ///
    /// 一支命令重載成兩種用途會讓人困惑：不帶參數的命令最好默認成其中一支。
    ///
    /// 這一支列出**第一個參數是一張詞表、而那張表没有默認值**的命令：那些就是
    /// 「不給參數」没有自動答案的，裸着按下去要麼報錯，要麼另做一件事。
    #[test]
    #[ignore = "量數用的，不是斷言"]
    fn list_them() {
        let mut loose = Vec::new();
        for e in super::COMMANDS {
            let Some(first) = e.params.first() else {
                continue;
            };
            let Some(words) = first.words() else { continue };
            if first.default().is_some() {
                continue;
            }
            let runs_bare = super::parse(e.name).is_ok();
            loose.push((e.name, words.len(), runs_bare));
        }
        println!("{} 條：第一個參數是詞表而没有默認值", loose.len());
        for (name, n, bare) in &loose {
            let mark = match bare {
                true => "⚠ 裸着也跑",
                false => "  裸着報錯",
            };
            println!("  {mark}  :{name}  （{n} 個詞）");
        }
    }
}
