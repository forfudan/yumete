//! A [`Buffer`]: a single editable document — its text plus the file it is
//! associated with. This is the heart of Feature #1 (open file / new buffer).

use std::fs;
use std::io;
use std::io::Write as _;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use ropey::Rope;

use crate::say;
use crate::text_store::TextStore;

/// A file's size and modification time, for noticing that it changed.
///
/// `None` when it cannot be read — which for `changed_underneath` means a file
/// that has been deleted, and that counts as changed: writing it back would
/// resurrect something somebody removed.
fn stamp_of(path: &Path) -> Option<(u64, std::time::SystemTime)> {
    let meta = fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

/// A hash of some text, for telling "this file moved" from "this file changed".
///
/// Not a cryptographic hash and not trying to be: nobody is attacking a save,
/// and a 64-bit digest of a chapter collides about as often as the disk lies.
/// 1.6 ms over eight megabytes, which is why this can be afforded at all.
fn digest(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// **Whether this user's `:w` would be refused by the disk**, asked when the
/// file is opened.
///
/// On unix the question is put to the kernel (`access(W_OK)`), which knows
/// the owner, the group and the ACLs: somebody else's `0644` file has a write
/// bit and is still not this user's to write. A file with no write bit at all
/// stays locked even for root, who may write anything — somebody `chmod 444`-ed
/// it so that nobody would, as vim also reads it. Elsewhere the read-only
/// attribute is the answer.
///
/// The folder that holds the file is asked as well: a save puts a new file
/// in the folder and renames it over the old one, so a folder that takes no
/// new entry refuses the save as surely as the file would.
///
/// A file that does not exist yet is not read-only: it is unwritten, and
/// whether it can be made is the save's question.
pub(crate) fn disk_refuses_writes(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if meta.permissions().readonly() {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let refuses = |path: &Path| {
            let Ok(name) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
                return false;
            };
            // SAFETY: `name` is a NUL-terminated string that outlives the call.
            unsafe { libc::access(name.as_ptr(), libc::W_OK) != 0 }
        };
        // The save follows a link to the file it names, and writes there.
        let real = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        refuses(path) || real.parent().is_some_and(refuses)
    }
    #[cfg(not(unix))]
    false
}

/// The same digest, asked of a rope **without物化它**。
///
/// Warning: **逐塊寫位元組，最後補一個 `0xff`**——那正是 `impl Hash for str` 做的事
/// （`state.write(self.as_bytes()); state.write_u8(0xff)`），所以這一支和
/// [`digest`] 對同一份正文給同一個數。逐塊各自 `hash` 會每塊補一個 `0xff`，答案就
/// 不一樣了，而這兩個數是互相比的（開檔記一個，存檔前再算一個）。
fn digest_of(rope: &Rope) -> u64 {
    digest_of_written(rope, "")
}

/// [`digest_of`] a text held as a string: the same answer the rope would
/// give, since the hasher reads its chunks as one stream.
pub(crate) fn digest_of_text(text: &str) -> u64 {
    use std::hash::Hasher;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    hasher.write(text.as_bytes());
    hasher.write_u8(0xff);
    hasher.finish()
}

/// 這一次**寫出去的那一份**的 digest —— 連補上的那個行尾一起算。
///
/// Warning: **不算它就等於替自己埋一個「被外部改過」。** 存檔之後 `read_as` 記的是
/// 「盤上那一份長什麼樣」，而 `changed_underneath` 拿它和盤上的檔逐字比。補行尾那一步
/// 只動寫出去的位元組、不動繩子，於是記下繩子的 digest 就和盤上對不上——下一個心跳
/// 當場判「文件被外部修改」，自動重載把剛刪掉的那個空行又帶回來。
fn digest_of_written(rope: &Rope, tail: &str) -> u64 {
    use std::hash::Hasher;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for chunk in rope.chunks() {
        hasher.write(chunk.as_bytes());
    }
    hasher.write(tail.as_bytes());
    hasher.write_u8(0xff);
    hasher.finish()
}

/// 存這一份的時候，末尾要補上去的那一截（補不上就是空的）—— 見 [`Buffer::save_forcing`]
/// 裏那一段，兩處要答得一樣。
fn tail_for(rope: &Rope, ending: &str, finish: bool) -> &'static str {
    let last = rope.len_chars().checked_sub(1);
    let terminated = last.is_some_and(|at| rope.char(at) == '\n');
    match finish && last.is_some() && !terminated {
        true => match ending {
            "\r\n" => "\r\n",
            _ => "\n",
        },
        false => "",
    }
}

/// **The bytes a save writes, in a form cheap to compare** — what
/// [`Buffer::is_modified`] holds the buffer up against.
///
/// A save writes `encode(text + tail, encoding)`, behind a byte-order mark
/// when the file came with one, and the tail is a function of the text and
/// the line ending ([`tail_for`]). So the text's digest plus the encoding, the
/// mark and the ending decide every byte, and two buffers with the same
/// fingerprint write the same file. The length rides along so that most edits
/// are answered without hashing anything: text of another length is other
/// text.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Fingerprint {
    /// The text's length in UTF-8 bytes, as [`Rope::len_bytes`] counts it.
    bytes: usize,
    /// [`digest_of`] the text.
    digest: u64,
    encoding: &'static crate::encoding::Encoding,
    marked: bool,
    ending: &'static str,
}

impl Default for Fingerprint {
    /// An empty UTF-8 buffer with unix line endings and no mark, as
    /// [`Buffer::new`] makes.
    fn default() -> Self {
        Fingerprint {
            bytes: 0,
            digest: digest(""),
            encoding: crate::encoding::UTF_8,
            marked: false,
            ending: "\n",
        }
    }
}

#[cfg(test)]
thread_local! {
    /// How many times [`Buffer::is_modified`] hashed the text, for the test
    /// that holds it to 「not when the lengths differ」.
    static DIGESTS_TAKEN: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// A buffer that will not be written to (Feature #213).
///
/// The whole error: there is one reason an edit is refused at this level, and
/// naming it is the point — a `bool` would have made every caller re-derive
/// what a `false` meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadOnly;

/// What an edit answers: it happened, or the buffer is locked.
pub type Edit = Result<(), ReadOnly>;

/// A single editable document.
///
/// The text is held in a [`ropey`] rope (behind [`TextStore`]); `path` records
/// the file the buffer is bound to (if any); `modified` tracks unsaved changes
/// for the future dirty-check on quit (Feature #3).
/// The clock [`Buffer::edited`] reads: one tick per edit, in any buffer.
static EDIT_CLOCK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn next_edit() -> u64 {
    EDIT_CLOCK.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
}

/// **Settings this buffer holds for itself**, over the
/// editor's: what a vim modeline in the file says, and a setting typed for
/// it. `None` is what the `.editorconfig` files say, then the editor's.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Local {
    /// `ts`: how far a TAB advances.
    pub tab_stop: Option<usize>,
    /// `sw`: how many columns `>` adds.
    pub indent_width: Option<usize>,
    /// `et` / `noet`: whether Tab types spaces.
    pub tab_spaces: Option<bool>,
    /// `tw`: the width `:hard-wrap` fills to.
    pub text_width: Option<usize>,
    /// What the modeline said, for `:info`: the options taken and the ones
    /// passed over.
    pub said: Option<String>,
}

/// **What was typed for a buffer by hand**: `:indent-width` and
/// `:indent-tab`, which set the editor's value and take this buffer's
/// layers out from over it. The `.editorconfig` files read again under a
/// new name give way to them, as a modeline's settings, which are not read
/// again then, stand; `:reload` reads the file and the `.editorconfig`
/// files afresh, and forgets them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Typed {
    /// `:indent-width`.
    pub indent_width: bool,
    /// `:indent-tab`.
    pub tab_spaces: bool,
}

/// **The indent unit a file's own lines show**: [`guess_indent`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndentUnit {
    Tab,
    Spaces(usize),
}

/// **What a file's own indentation says**, under a modeline ([`Local`]) and
/// EditorConfig, and over the editor's settings: read from the text when the file is read
/// ([`guess_indent`]). Each half goes when its setting is typed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Guessed {
    /// How many columns `>` adds; `0` is the tab stop.
    pub indent_width: Option<usize>,
    /// Whether Tab types spaces.
    pub tab_spaces: Option<bool>,
}

impl From<Option<IndentUnit>> for Guessed {
    fn from(unit: Option<IndentUnit>) -> Self {
        match unit {
            Some(IndentUnit::Tab) => Guessed {
                indent_width: Some(0),
                tab_spaces: Some(false),
            },
            Some(IndentUnit::Spaces(n)) => Guessed {
                indent_width: Some(n),
                tab_spaces: Some(true),
            },
            None => Guessed::default(),
        }
    }
}

/// **Guess a file's indent unit from its first thousand lines**, as helix
/// does on opening a file (helix-core `indent.rs`,
/// `auto_detect_indent_style`), step for step. Each line indented further
/// than the line before it adds one to a histogram: a TAB-indented line
/// to the tab column, a space-indented one to the column of the increase
/// (1 to 16 spaces). Blank lines are passed over, and a line that does not
/// start with a blank resets the count. Tabs then weigh double, one space
/// weighs half when it is seen more than once, and the most frequent unit
/// is the answer only when the next one is under 66% of it: `None`, and
/// the settings decide, in a file of mixed or no indentation — a page of
/// prose, or one with a stray indented line of each width.
pub fn guess_indent(rope: &Rope) -> Option<IndentUnit> {
    const MAX_INDENT: usize = 16;
    // helix's `char_is_whitespace` and `char_is_line_ending`.
    let blank = |c: char| {
        matches!(
            c,
            '\t' | ' '
                | '\u{a0}'
                | '\u{180e}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
                | '\u{2000}'..='\u{200b}'
        )
    };
    let ending = |c: char| {
        matches!(
            c,
            '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
        )
    };
    let mut histogram = [0usize; MAX_INDENT + 1];
    let mut prev_tabs = false;
    let mut prev_count = 0usize;
    'lines: for line in rope.lines().take(1000) {
        let mut chars = line.chars();
        let tabs = match chars.next() {
            Some('\t') => true,
            Some(' ') => false,
            Some(c) if ending(c) => continue,
            _ => {
                prev_tabs = false;
                prev_count = 0;
                continue;
            }
        };
        let mut count = 1;
        let mut done = false;
        for c in chars {
            match c {
                '\t' if tabs && !done => count += 1,
                ' ' if !tabs && !done => count += 1,
                // Other blanks end the count, and the line may still be blank.
                c if blank(c) => done = true,
                c if ending(c) => continue 'lines,
                _ => break,
            }
            if count > 256 {
                continue 'lines;
            }
        }
        if (prev_tabs == tabs || prev_count == 0) && prev_count < count {
            match tabs {
                true => histogram[0] += 1,
                false if count - prev_count <= MAX_INDENT => histogram[count - prev_count] += 1,
                false => {}
            }
        }
        prev_tabs = tabs;
        prev_count = count;
    }
    histogram[0] *= 2;
    if histogram[1] > 1 {
        histogram[1] /= 2;
    }
    let (unit, &most) = histogram.iter().enumerate().max_by_key(|(_, n)| **n)?;
    let next = histogram
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != unit)
        .map(|(_, n)| *n)
        .max()
        .unwrap_or(0);
    (most >= 1 && (next as f64 / most as f64) < 0.66).then_some(match unit {
        0 => IndentUnit::Tab,
        n => IndentUnit::Spaces(n),
    })
}

pub struct Buffer {
    /// Which buffer this is, for as long as the session lasts.
    ///
    /// Not its position in the list: `:buffer-close` removes one and every
    /// later buffer shifts down, so an index that named a chapter this morning
    /// names a different one this afternoon — and the jump list and the marks
    /// both keep places by buffer.
    id: u64,
    rope: Rope,
    path: Option<PathBuf>,
    /// A name for a buffer that is not a file — a results listing, say. Shown
    /// on the status line in place of `[scratch]`.
    label: Option<String>,
    /// Whether the file arrived with a byte-order mark, so that it can leave
    /// with one (#310).
    ///
    /// Stripped from the text — a BOM in the middle of a rope is a character
    /// the writer never typed and would have to step over — and remembered
    /// here instead. For prose it is three bytes nobody misses; for a `.csv`
    /// it is how the next program decides the file is UTF-8.
    marked: bool,
    /// **The encoding this file is written back in**: UTF-8, or
    /// the GB18030, Big5 or Shift-JIS it was read in. The rope holds the text
    /// either way; only the read and the write know.
    encoding: &'static crate::encoding::Encoding,
    /// The encoding the file **on disk** is in: what it was last read or
    /// written in. Not [`Self::encoding`], which `:encoding` changes for the
    /// next save — asking whether the disk changed must read it as it is.
    on_disk: &'static crate::encoding::Encoding,
    /// The line ending this file is written with, for the ones this editor
    /// adds to it (#309).
    ///
    /// The rope keeps whatever bytes were read, mixed endings included, and
    /// that is what makes a read-and-write round trip exact. What was not
    /// exact was *editing*: a literal `"\n"` went into a CRLF file, and one
    /// `A`-Enter left a manuscript with two kinds of line in it.
    ending: &'static str,
    /// Where the cursor was when this buffer was last left.
    ///
    /// Kept per buffer rather than per editor so that switching away and back
    /// returns you to your place — in a novel, being dropped at the top of a
    /// chapter you were halfway through is the whole difference between two
    /// files being usable together and not.
    cursor: usize,
    /// The draft found on disk when this buffer was opened, waiting for
    /// `:recover` — read once, because the status line asks about it every
    /// frame and the answer cannot change under us.
    pending_draft: Option<String>,
    /// Where that draft was found. Kept because it is not always the
    /// canonical name: a second session, or a session that reopened a file
    /// after a crash, keeps its own copy under its own name (#305).
    pending_swap: Option<PathBuf>,
    /// Where *this* session last wrote its recovery copy — the only one it may
    /// remove. A copy it did not write is somebody's unrecovered work.
    wrote_at: Option<PathBuf>,
    /// The revision the last recovery copy was written from (#383).
    ///
    /// What [`Buffer::draft_is_stale`] compares against, so the editor can ask
    /// 「is there anything a crash would take?」 without writing to find out.
    swapped_at: Option<u64>,
    /// **What tells this session's recovery copy from another yumete's**:
    /// the process id, as digits.
    ///
    /// A field rather than a call to `std::process::id()` so that a test can
    /// be two sessions — one process cannot otherwise play both parts, and
    /// 「two yumetes on one chapter」 is exactly what this field exists for.
    /// Digits only: [`read_draft`] finds drafts by a digit suffix.
    draft_tag: String,
    /// **問過了，答的是「暫時不管」**。
    ///
    /// 那一問在開檔和換檔的時候自己站出來，而說過「暫時不管」之後每翻回來一次
    /// 就再問一次是**煩**，不是安全。`:recover` 不看這一格——明打那個命令就是
    /// 在要那一問。
    draft_left_alone: bool,
    /// Whether the recovery copy on disk is *this session's*.
    ///
    /// Until this session writes one, the copy of the document found belongs to
    /// whoever wrote it — a session that crashed, or another yumete running
    /// right now — and must be neither written over nor deleted. Everything
    /// that touches the copy asks this first; it is the whole reason the
    /// feature cannot eat the work it exists to save.
    owns_swap: bool,
    /// Which markup this file is written in (Feature #106).
    ///
    /// Decided once, when the file is opened: from its name if the name says,
    /// and otherwise by reading it. A guess that changed as the writer typed
    /// would change what comes off the page under them.
    ///
    /// **Except in a scratch**: it opens with nothing to read, so
    /// it is guessed again as it is written, until it has a name
    /// ([`Self::sniffs_as_typed`]).
    syntax: crate::syntax::Syntax,
    /// Whether that was read out of the file rather than out of its name — a
    /// guess a project's own setting is entitled to overrule.
    syntax_guessed: bool,
    /// Whether `:syntax` or `--syntax` chose it: a re-read file's modeline
    /// says its own again, but not over that.
    syntax_by_hand: bool,
    /// Whether it began as an empty scratch, and the revision its syntax was
    /// last guessed at.
    from_nothing: bool,
    sniffed_at: u64,
    /// How many times the text has changed.
    ///
    /// What lets an answer *about the whole document* — which line is inside a
    /// code fence, say — be worked out once per edit instead of once per frame.
    revision: u64,
    /// When the text last changed, on one clock for every buffer (helix's
    /// `gm` asks which file was changed last). `0`: never.
    edited: u64,
    /// **How many times the text has been written to disk.**
    ///
    /// A language server that runs a real compiler only re-runs it when the
    /// file is saved (`textDocument/didSave`), so「改完了、存了、紅線還在」
    /// unless the save itself is told. A revision cannot stand in for it:
    /// undo makes one too, and a save makes none.
    saves: u64,
    /// **What a save would have written, taken at the last read or save**:
    /// the yardstick [`Buffer::is_modified`] measures against.
    ///
    /// Not the file on disk: a change somebody else makes to it is theirs, and
    /// taking it as ours would make a buffer clean that holds text no file has,
    /// or dirty when nothing in it moved.
    pristine: Fingerprint,
    /// **Where the last change was, and how much longer it made the text**
    /// (#366) — `None` when the whole rope was replaced.
    ///
    /// A revision says *that* the text changed; this says *where*, which is
    /// the difference between re-wrapping a paragraph and continuing the wrap
    /// it already had. Typing one character into a paragraph of a million cost
    /// 25.4 ms a key, all of it re-deciding row breaks that could not have
    /// moved, because every row before the caret was settled by text nobody
    /// touched.
    ///
    /// Set by the edits that change one stretch of the rope; cleared by the
    /// ones that swap the whole thing (a re-read, an undo, a redo), where
    /// nothing about the old answer can be trusted.
    edit: Option<(usize, isize)>,
    /// **Every change while a caller is listening**: `(at,
    /// removed, inserted)` in character counts, in the order made. A caller
    /// moving other selections through an edit sets it to `Some(empty)` and
    /// takes it back after; a change that swaps the whole text (a re-read, an
    /// undo, a redo) sets it to `None`, which says 「the list cannot be
    /// trusted」. See `Editor::edit_each_from`.
    pub(crate) journal: Option<Vec<(usize, usize, usize)>>,
    /// **The recent edits, each with the revision it made**:
    /// `(revision, at, removed, inserted)`, so a place noted at one revision
    /// can be carried to this one ([`Self::carried`]). Bounded; the oldest go.
    edit_log: std::collections::VecDeque<(u64, usize, usize, usize)>,
    /// **這一份稿子最後改在哪**（`g.`）。字符下標，没改過就是 `None`。
    ///
    /// Warning: **不是撤銷歷史裏那個 `cursor`。** 那一格記的是「報撤銷點的那一刻光標在哪」，
    /// 也就是改**之前**；`g.` 要的是改**之後**落在哪。兩者在 `ciw` 這種先刪後寫的動作
    /// 上差得很遠。
    last_edit: Option<usize>,
    /// **Where the last change began** (vim's `'.` mark): the start of the
    /// last text put in or taken out, so after typing it is the last
    /// character typed. `None` until something changed.
    dot: Option<usize>,
    /// **改動表**（vim 的 `g;`/`g,`）：改過的地方，舊的在前。
    ///
    /// 一行只記一條——vim 也是這樣（`:h changelist`：「only one position is
    /// remembered for each line」），不然打一段話就攢出幾十條，`g;` 要按半天才
    /// 挪得出那一行。上限 100 條，同 vim 的預設。
    changes: Vec<usize>,
    /// `g;`/`g,` 走到第幾條。一改東西就回到末尾——同 vim：新的一改，走查從頭算。
    changes_at: usize,
    /// **Where the last Insert in this buffer stopped** (vim's `'^` mark, used
    /// by `gi`). Kept here so it is per buffer and moves with the text before
    /// it, as vim's marks do.
    insert_stop: Option<usize>,
    /// **vim's `` `[ `` and `` `] ``** in this buffer: where the last change or
    /// yank began and ended. `end` is past the last character typed (nvim:
    /// `iABC` leaves `` `] `` on the character after `C`), and on the last one
    /// for a yank or a put, which say so with [`Buffer::set_change_span`].
    change_span: Option<(usize, usize)>,
    /// Whether the next edit joins `change_span` (one command's several
    /// edits: `cw`'s delete and what it typed) or starts it afresh.
    change_span_open: bool,
    /// The last Visual selection here; see [`LastSelection`].
    last_selection: Option<LastSelection>,
    /// **The Visual selections up while a key runs**, innermost last, moved
    /// with that key's edits as [`Self::last_selection`] is: vim keeps the
    /// selection an operator ends before the operator changes the text, and
    /// moves it with the change (`Vjd` leaves `gv` on the line after).
    held_selections: Vec<LastSelection>,
    /// **The marks named by a letter that stand here** (`ma`), moved by
    /// every edit as the last selection is; see [`NamedMark`].
    named_marks: std::collections::BTreeMap<char, NamedMark>,
    /// Whether edits now split their line; see [`Self::split_lines`].
    splitting: bool,
    /// **Each window's folds in this buffer**, moved by every
    /// edit and kept in the undo points; see [`crate::fold`].
    folds: crate::fold::FoldMap,
    /// **Lines taken and put by each edit since the editor last asked**:
    /// `(line, taken, put, at the line's start)`, so a server's diagnostics move with
    /// the text until it says again. Only edits that change the line count.
    line_edits: Vec<(usize, usize, usize, bool)>,
    /// Settings of its own, over the editor's ([`Local`]).
    local: Local,
    /// What the `.editorconfig` files over it say: under [`Local`], over
    /// [`Guessed`].
    editorconfig: crate::editorconfig::Said,
    /// What its own indentation says, under [`Self::local`] ([`Guessed`]).
    guessed: Guessed,
    /// What was typed for it by hand ([`Typed`]).
    typed: Typed,
    /// This buffer's own edit history.
    ///
    /// Per buffer, not per editor: a single shared stack means `u` in one file
    /// pops a snapshot taken in another and writes that file's text — and its
    /// clean flag — into this one. Undo belongs to the document, the way the
    /// cursor does.
    history: History,
    /// What the file looked like when it was last read or written: its size
    /// and modification time. `None` for a buffer with no file.
    seen: Option<(u64, std::time::SystemTime)>,
    /// Where a buffer with no file keeps its recovery copy.
    scratch_swap: Option<PathBuf>,
    /// **The directory a file's recovery copy is written to**: the data
    /// directory's `drafts/`, given by the editor. `None` while nobody has
    /// said where that is, and then the copy is written beside the file.
    copies_dir: Option<PathBuf>,
    /// **A save local history has yet to keep**: the text written, and
    /// [`digest_of`] the text the save wrote over (what was last read or
    /// saved), which is how a file renamed outside the editor finds its
    /// shelf ([`crate::versions::find_moved`]).
    ///
    /// Set by every successful save and taken by the editor
    /// (`Editor::keep_saved_versions`), so no save path can be missed: the
    /// buffer is where every one of them ends.
    version_due: Option<(Rope, u64)>,
    /// **The colours the input wrote into its text** (`ye --pager`), held for
    /// the revision they were laid on: an edit leaves them behind.
    input_ink: Option<crate::ink::HeldInk>,
    /// Whether this buffer refuses to be edited (Feature #213).
    ///
    /// Per buffer, not per editor: read-only is a property of the *document* —
    /// a reference 碼表 opened beside a chapter is not to be typed into, and
    /// the chapter is. Set by `:readonly` (on), by `--readonly`, and by the disk
    /// itself when the file's permissions say so — which until now was only
    /// discovered at `:w`, after an afternoon of typing.
    readonly: bool,
    /// **The lock is still the disk's answer**: nobody has said `:readonly`
    /// either way, so reading the file again asks the disk again
    /// ([`Self::reread`]). What the reader said stands until they say
    /// otherwise.
    lock_is_the_disks: bool,
    /// **Whether the editor wrote this, rather than a disk**.
    ///
    /// `:git-diff`, `:diff`, `:check-punct`, `:count-progress` and the `:write`
    /// verification all open one. They are read-only like a locked file, but
    /// they are not a *file*: there is nothing behind them to edit, nothing to
    /// look up, and no markup to reveal — the markers in them are the report's
    /// own and they are drawn, not read.
    ///
    /// A rendered, read-only, fixed, clean buffer for checking diffs; anything
    /// beyond that would be noise.
    computed: bool,
    /// **The file this tab shows the typeset page of, and how**:
    /// a preview is a tab like a file, listed and switched to like one, and
    /// drawn by the front end as the page instead of as text. The path is
    /// absolute, as the typesetter knows it. A preview holds no text, is
    /// locked for good and is never written.
    preview: Option<PreviewTab>,
    /// …and a hash of the text that was there.
    ///
    /// The stamp above is the fast question — "might this have changed?" — and
    /// it says yes far more often than the answer is really yes: a sync folder
    /// that rewrote identical bytes, a `touch`, a checkout that restored what
    /// was already there. Refusing a save for those is worse than not checking
    /// at all, because a writer who meets three false alarms types `:w!` by
    /// reflex and then types it at the real one too. So when the stamp says
    /// "maybe", this says whether it actually did.
    read_as: Option<u64>,
    /// The last answer to 「is the text the one in [`Buffer::pristine`]」, with
    /// the revision it is for: the status line asks every frame, and a digest
    /// of a long manuscript costs milliseconds. Cleared whenever `pristine` is
    /// taken again, since the same revision then has another answer.
    clean_at: std::cell::Cell<Option<(u64, bool)>>,
    /// The last answer to [`Buffer::uniform_ending`], with the revision it is
    /// for: a put asks it, and it reads the whole text.
    uniform_at: std::cell::Cell<Option<(u64, Option<&'static str>)>>,
    /// **The version of this file `:history` opened last**, where the
    /// list opens again.
    history_seen: Option<crate::versions::Seen>,
    /// **這一份的字不是從盤上那一份來的**。
    ///
    /// 救回來的草稿就是這一種：`adopt_draft` 把草稿檔刪了，於是在存檔之前它是
    /// **唯一的一份**，和盤上那一份一樣不一樣都不算數。[`Buffer::is_modified`]
    /// 對它恆答「改過」，正文走回哪一步都一樣——撤到棧底，棧底正是那段救回來的字。
    beyond_the_file: bool,
}

/// **What a preview tab shows, and whether it moves**: the document's main
/// file, and whether the preview is locked to it or follows the focus.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PreviewTab {
    kind: PreviewKind,
    main: PathBuf,
    locked: bool,
}

/// **What a preview tab shows**.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewKind {
    /// tinymist's page of a Typst file.
    Typst,
    /// A Markdown file rendered by `yumete-mdview`, drawn by the front end.
    Markdown,
}

impl PreviewKind {
    /// The word a session keeps it under.
    pub fn name(self) -> &'static str {
        match self {
            PreviewKind::Typst => "typst",
            PreviewKind::Markdown => "markdown",
        }
    }

    /// The kind of preview a file of `syntax` gets: Markdown's own, else
    /// the typeset page.
    pub fn for_syntax(syntax: crate::syntax::Syntax) -> PreviewKind {
        match syntax {
            crate::syntax::Syntax::Markdown => PreviewKind::Markdown,
            _ => PreviewKind::Typst,
        }
    }

    /// The kind of preview a file gets by its name: Markdown's own for a
    /// `.md`, the typeset page otherwise.
    pub fn for_path(path: &Path) -> PreviewKind {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        match crate::syntax::from_extension(&name) {
            Some(crate::syntax::Syntax::Markdown) => PreviewKind::Markdown,
            _ => PreviewKind::Typst,
        }
    }

    /// The syntax of the files this kind previews.
    pub fn syntax(self) -> crate::syntax::Syntax {
        match self {
            PreviewKind::Typst => crate::syntax::Syntax::Typst,
            PreviewKind::Markdown => crate::syntax::Syntax::Markdown,
        }
    }

    pub fn parse(word: &str) -> Option<PreviewKind> {
        match word {
            "typst" => Some(PreviewKind::Typst),
            "markdown" => Some(PreviewKind::Markdown),
            _ => None,
        }
    }
}

/// A place as vim's marks keep it: a line, and a column on it.
pub type Place = (usize, usize);

/// **The last Visual selection**, which `gv` selects again and the `<` and
/// `>` marks name: one per buffer, as vim's `b_visual` is.
///
/// Kept by lines and columns, which an edit moves only where it adds or
/// takes lines, as vim moves its marks (`mark_adjust`, and `mark_col_adjust`
/// on the line an edit splits or joins): typing on a line leaves the column
/// as it was, and a line added above moves the selection down with its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LastSelection {
    /// Characters (`v`): where it was anchored and where its head stood,
    /// each a line and a character on it.
    Chars(Place, Place),
    /// Whole lines (`V`): where it was anchored and where its head stood,
    /// each a line and a character on it, and the screen column the cursor
    /// wanted then (vim's `vi_curswant`), which `gv` gives back however an
    /// edit has moved the head.
    Lines(Place, Place, usize),
    /// A block (`C-v`): each corner's line and display column, the corner
    /// that stays first, and whether `$` stretched it to the line ends.
    Block {
        anchor: Place,
        cursor: Place,
        to_line_end: bool,
    },
}

impl LastSelection {
    /// The same selection with every place moved by `by`.
    fn moved(self, by: impl Fn(Place) -> Place) -> Self {
        match self {
            LastSelection::Chars(anchor, head) => LastSelection::Chars(by(anchor), by(head)),
            LastSelection::Lines(anchor, head, want) => {
                LastSelection::Lines(by(anchor), by(head), want)
            }
            LastSelection::Block {
                anchor,
                cursor,
                to_line_end,
            } => LastSelection::Block {
                anchor: by(anchor),
                cursor: by(cursor),
                to_line_end,
            },
        }
    }
}

/// **A mark named by a letter** (`ma`): its line and the character on it,
/// moved as vim's `mark_adjust` moves its marks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NamedMark {
    pub place: Place,
    /// **Whether it goes when its line is deleted**, as vim's lowercase
    /// marks do (`:h E20`); one that stays moves to the line after, as
    /// vim's file marks do.
    pub goes_with_line: bool,
}

/// How an edit moves the kept selections and marks.
#[derive(Clone, Copy)]
enum Carry<'a> {
    /// As a cut and a put ([`carry_place`]).
    Cut,
    /// As a rewrite of the lines it covers ([`Buffer::rewrite`]), with where
    /// each line went when the caller knows, and the lines it joined to the
    /// line above, with how far right the places on them move when they
    /// were joined as `J` joins.
    Lines(Option<(&'a [usize], &'a [usize], &'a [usize])>),
}

/// **What an edit took, as vim's marks see it**: where it began, how many
/// line breaks it took and the column it ended at on its last line, and
/// whether it ran to that line's end.
#[derive(Debug, Clone, Copy)]
struct Cut {
    line: usize,
    column: usize,
    lines: usize,
    end_column: usize,
    to_line_end: bool,
    /// Whether it began at its first line's end.
    from_line_end: bool,
    /// Whether what it took of its last line is blank, as a `J` takes.
    blank_tail: bool,
    /// Whether the line break it puts splits the line, as Insert's Enter
    /// does, rather than opening a line above it, as `O` does.
    splits: bool,
}

impl Cut {
    /// **The lines it took whole**, as vim's `del_lines` deletes them: the
    /// lines from the first to the last's start when it took whole lines,
    /// the ones below the first when it ran from the first's start or end
    /// to the last's end (a linewise `c`, the last lines of a file), else
    /// the ones between its first and last, which join.
    fn lines_gone(&self) -> Range<usize> {
        let last = self.line + self.lines;
        match (self.lines, self.column, self.end_column) {
            (0, ..) => 0..0,
            (_, 0, 0) => self.line..last,
            (_, 0, _) if self.to_line_end => self.line + 1..last + 1,
            (_, _, 1..) if self.from_line_end && self.to_line_end => self.line + 1..last + 1,
            _ => self.line + 1..last,
        }
    }
}

/// **A place moved through an edit** that took `cut` and put text
/// `put_lines` line breaks long, ending at column `put_column` of its last
/// line: vim's `mark_adjust` and `mark_col_adjust`, as its operators call
/// them.
///
/// - An edit that neither takes nor puts a line break moves nothing.
/// - Before the edit, a place stays; after it, its line moves by the lines
///   taken and put, and on the line the edit ended on its column moves
///   with a join. Text put into a line leaves what stood after it on that
///   line and column, as vim splits a line under a mark (`i` Enter, `p`
///   of text over lines); whole lines put before a line take it down.
/// - Inside what was taken it stays on its column (vim keeps the column of
///   a mark whose line goes): on the edit's first line when that line is
///   kept or whole lines went (vim's `one_adjust_nodel()` puts it on the first
///   line deleted, which the next line now is); on the line after when the
///   edit took lines from a line's start to another's end and left the first
///   one empty (a linewise `c`, which deletes the lines below the first);
///   on the joined line, past the join, when the edit joined two lines.
fn carry_place((line, column): Place, cut: Cut, put_lines: usize, put_column: usize) -> Place {
    if cut.lines == 0 && put_lines == 0 {
        return (line, column);
    }
    let start = (cut.line, cut.column);
    if (line, column) < start {
        return (line, column);
    }
    let last = cut.line + cut.lines;
    let whole = cut.lines > 0 && cut.column == 0 && cut.end_column == 0;
    // The joined line's columns count from the join: less the blanks a `J`
    // took, but not the text a delete took from the line's start, which vim
    // takes before it joins (`del_bytes`, then `do_join`).
    let taken_here = match cut.blank_tail {
        true => cut.end_column,
        false => 0,
    };
    let (line, column) = match (line, column) >= (last, cut.end_column) {
        // Text taken within a line moves no column.
        _ if cut.lines == 0 => (line, column),
        true if line == last => (cut.line, cut.column + column - taken_here),
        true => (line - cut.lines, column),
        false if line == cut.line || whole => (cut.line, column),
        false if cut.column == 0 && cut.to_line_end => (cut.line + 1, column),
        // The last lines of the file taken: onto the line left last.
        false if cut.from_line_end && cut.to_line_end && cut.end_column > 0 => (cut.line, column),
        false => (cut.line, cut.column + column.saturating_sub(taken_here)),
    };
    let took_here = cut.lines > 0 || cut.end_column > cut.column;
    match (line, column) >= start {
        // Text over lines put into a line splits it, and what stood after
        // stays on its line and column (vim moves only the lines below),
        // unless whole lines went in before it.
        true if line == cut.line
            && put_lines > 0
            && (cut.column > 0 || put_column > 0 || took_here || cut.splits) =>
        {
            (line, column)
        }
        true if line == cut.line => (line + put_lines, column - cut.column + put_column),
        true => (line + put_lines, column),
        false => (line, column),
    }
}

/// One point in a buffer's edit history.
#[derive(Clone)]
struct EditSnapshot {
    rope: Rope,
    /// The folds as they were, for `u` to bring back one an edit took.
    folds: crate::fold::FoldMap,
    cursor: usize,
    /// **Every selection, when the editor gave them**: helix
    /// brings back every cursor on `u`, and one `usize` holds one of them.
    selections: Option<crate::selection::Selections>,
    /// **The selections at the step's other end** (measured
    /// against helix 25.07.1): on an undo point, where the cursors stood when
    /// the change was done, which is where helix's redo puts them; on a redo
    /// point, where they stood before it, for the undo after that.
    far: Option<(usize, Option<crate::selection::Selections>)>,
    /// **When the step out of this point was taken**, which is
    /// when the state on its far side began: `:earlier 5m` and `:later` find
    /// their point by it, as helix's revisions are found by their timestamp.
    at: SystemTime,
    /// **How many saves had been made when that step was taken**, beside
    /// `at`: the states `:history` lists as unsaved are the ones begun after
    /// the last save ([`Buffer::undo_line`]). A count, not a time, so a save
    /// and the edit after it never tie. A save made with steps on the redo
    /// stack counts them as after it: they lie past the saved state on the
    /// line.
    saves: u64,
    /// **The Visual selection when the step was taken**, which an undo or
    /// a redo brings back as vim's does (`uh_visual`): `u` after `Vjd`
    /// leaves `gv` on the lines that came back.
    visual: Option<LastSelection>,
    /// **The marks that go with their line, when the step was taken**,
    /// which an undo or a redo brings back as vim's does (`uh_namedm`): `u`
    /// after `dd` gives back the mark on the line.
    marks: std::collections::BTreeMap<char, NamedMark>,
    /// **Where vim's `u` and `C-r` come back to, as a line and a byte
    /// column**, when that is not a character of the text: after a change
    /// of several whole lines vim keeps the column the change began in,
    /// carried onto the second line (`uh_cursor`), and the line it lands on
    /// takes the character holding that byte.
    lands: Option<(usize, usize)>,
    /// **A light point**: one left inside a run of typing (at a sentence's
    /// end), which a step of the typing stops at ([`Buffer::undo_with`]
    /// called once) and `u` and redo pass over ([`Buffer::undid_a_light_point`],
    /// [`Buffer::redo_is_light`]), so they still take a whole Insert.
    light: bool,
}

/// **One state on the line `u` and redo walk**, as `:history` lists it.
pub struct UndoState {
    pub rope: Rope,
    /// When the change that made it was made; `None` for the oldest state,
    /// the text as it was read.
    pub at: Option<SystemTime>,
    /// How many saves had been made when that change was made.
    pub saves: u64,
}

/// A buffer's undo and redo stacks.
#[derive(Default)]
struct History {
    undo: Vec<EditSnapshot>,
    redo: Vec<EditSnapshot>,
    /// An undo point that has been *announced* and not yet earned.
    ///
    /// A command says "I am about to edit" before it knows whether it will:
    /// `d` with nothing to delete, `i` followed straight by `Esc`, a filter
    /// whose command failed. Pushing then means `u` sometimes does nothing,
    /// and an undo that sometimes does nothing is the fastest way to stop
    /// trusting an editor. So the point waits here until the text actually
    /// moves, which is exactly when it becomes worth going back to.
    pending: Option<EditSnapshot>,
    /// **One command, one undo point** (#323). While this is set, an
    /// announcement is ignored: the point announced before the group opened is
    /// the one the whole run goes back to.
    ///
    /// A count is one command in the reader's hand — `100p` is 「paste this a
    /// hundred times」, not a hundred pastes — and `repeat` runs the action a
    /// hundred times, each announcing a point of its own. So `u` had to be
    /// pressed a hundred times to take back one keystroke, which reads as an
    /// undo that is broken rather than one that is precise.
    grouping: bool,
    /// The text moved since the last undo or redo, so the top undo point is
    /// the change still being made and [`Buffer::settle_after`] may say
    /// where it left the cursors.
    fresh: bool,
}

/// Hands out a fresh buffer id.
fn next_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// How many edits [`Buffer::carried`] can carry a place through.
const EDIT_LOG: usize = 4096;

impl Buffer {
    /// Which buffer this is, for as long as the session lasts.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Where the cursor was when this buffer was last left.
    pub fn saved_cursor(&self) -> usize {
        self.cursor.min(self.rope.len_chars())
    }

    /// Remember where the cursor is, before switching away.
    pub fn save_cursor(&mut self, at: usize) {
        self.cursor = at;
    }

    /// A buffer holding `rope` with every per-session field at its start:
    /// no file, UTF-8 without a mark, the ending its own text uses, no history,
    /// no draft, Markdown until something says otherwise. Each constructor
    /// names only what it knows better.
    fn blank(rope: Rope) -> Buffer {
        Buffer {
            id: next_id(),
            ending: dominant_ending(&rope),
            rope,
            path: None,
            cursor: 0,
            label: None,
            marked: false,
            encoding: crate::encoding::UTF_8,
            on_disk: crate::encoding::UTF_8,
            history: History::default(),
            revision: 0,
            edited: 0,
            pristine: Fingerprint::default(),
            saves: 0,
            edit: None,
            journal: None,
            edit_log: std::collections::VecDeque::new(),
            last_edit: None,
            dot: None,
            changes: Vec::new(),
            changes_at: 0,
            insert_stop: None,
            change_span: None,
            change_span_open: false,
            last_selection: None,
            held_selections: Vec::new(),
            named_marks: std::collections::BTreeMap::new(),
            splitting: false,
            folds: crate::fold::FoldMap::new(),
            line_edits: Vec::new(),
            local: Local::default(),
            editorconfig: crate::editorconfig::Said::default(),
            guessed: Guessed::default(),
            typed: Typed::default(),
            syntax: crate::syntax::Syntax::default(),
            syntax_guessed: true,
            syntax_by_hand: false,
            from_nothing: false,
            sniffed_at: 0,
            pending_draft: None,
            pending_swap: None,
            wrote_at: None,
            swapped_at: None,
            draft_tag: std::process::id().to_string(),
            draft_left_alone: false,
            owns_swap: false,
            seen: None,
            read_as: None,
            clean_at: std::cell::Cell::new(None),
            uniform_at: std::cell::Cell::new(None),
            history_seen: None,
            beyond_the_file: false,
            scratch_swap: None,
            copies_dir: None,
            version_due: None,
            input_ink: None,
            readonly: false,
            lock_is_the_disks: true,
            computed: false,
            preview: None,
        }
    }

    /// Create a new, empty, unnamed buffer (a "scratch" buffer).
    pub fn scratch() -> Self {
        Buffer {
            // Nothing in it yet says anything (see `syntax::sniff`).
            syntax: crate::syntax::Syntax::Text,
            from_nothing: true,
            ..Buffer::blank(Rope::new())
        }
    }

    /// Say this buffer holds text that is nowhere on disk.
    ///
    /// For a recovered draft: it has no file, its draft file has been taken
    /// away, and nothing else in the editor would defend it — `:q` let it go
    /// without a word, which is the whole of a crashed session's work.
    pub fn mark_modified(&mut self) {
        self.beyond_the_file = true;
    }

    /// Create a buffer holding `text`, not yet associated with any file.
    ///
    /// **The ending is read off the text, the way [`Buffer::open`] reads it off
    /// the file**. A hard `"\n"` here would make a buffer built from CRLF text
    /// report LF and every line the editor adds to it come out LF — and almost
    /// every test fixture in the crate is built this way, so no test could
    /// express a CRLF file at all except through a real file.
    pub fn from_text(text: &str) -> Self {
        let mut buffer = Buffer::blank(Rope::from_str(text));
        buffer.take_pristine(None);
        buffer
    }

    /// **Start a file the disk does not have yet from a template's `text`**,
    /// as if it had been read: the buffer is clean, there is nothing to undo,
    /// and nothing is written until a save. Only a buffer holding nothing,
    /// with nothing changed, takes it; whether it did.
    pub fn start_from(&mut self, text: &str) -> bool {
        if self.rope.len_bytes() != 0 || self.is_modified() {
            return false;
        }
        self.rope = Rope::from_str(text);
        self.guessed = guess_indent(&self.rope).into();
        if self.syntax_guessed && !self.syntax_by_hand {
            self.syntax = crate::syntax::sniff_rope(&self.rope);
        }
        self.uniform_at.set(None);
        self.take_pristine(None);
        true
    }

    /// Open `path` into a new buffer.
    ///
    /// If the file exists, its contents are read into the buffer. If it does
    /// **not** exist, an empty buffer *bound to* `path` is returned, so a later
    /// save creates it — this matches what writers expect from `yumete newfile`.
    /// Any other I/O error (permissions, a directory, invalid UTF-8) is returned.
    ///
    /// A file that is not UTF-8 is read as GB18030, Big5 or Shift-JIS when it
    /// is plainly one of them (see [`crate::encoding`]); when it could be more
    /// than one, the error carries an [`crate::encoding::Undecided`] naming
    /// them, for the front end to ask which.
    pub fn open<P: AsRef<Path>>(path: P) -> io::Result<Self> {
        Self::open_as(path, None)
    }

    /// Open `path` in `encoding`, whatever it looks like: the writer's answer
    /// (`:open ++enc=big5`). Every byte must decode, or it is refused.
    pub fn open_as<P: AsRef<Path>>(
        path: P,
        forced: Option<&'static crate::encoding::Encoding>,
    ) -> io::Result<Self> {
        // **一份檔只許有一個名字**，不然 LSP 整個靜靜地死。
        //
        // 原樣收下人打的那一個的話，`yumete src/main.rs` 存的是 `src/main.rs`，而
        // `lsp::uri_of` 只在前面貼 `file://`——告訴服務器的是 `file:///src/main.rs`，
        // 一個根本不存在的檔。服務器回話用的是它自己算出來的真路徑，於是診斷存在
        // 一個鍵上、緩衝區問的是另一個鍵：行號槽不標、
        // `空格 d` 說這一行没有診斷，而 `:diagnostics-all` 列得出來（它不按緩衝區
        // 路徑查），所以看着像「服務器在跑，只是這一行没事」。
        //
        // macOS 上軟鏈接讓同一件事在**絕對路徑**下也會發生：`/var` 是
        // `/private/var` 的鏈接，所以 `$TMPDIR` 裏的檔必中。
        //
        // Warning: **軟鏈接也要解析**。macOS 的 `/var` 是
        // `/private/var` 的鏈接，所以 `$TMPDIR` 底下必中：我們說 `/var/…`，服務器
        // 答 `/private/var/…`，兩個名字指同一個檔而編輯器認不出來。`gd` 於是答
        // 「未查到定義位置」。
        //
        // Warning: **還没存在的檔 canonicalize 不了**（`:open 新章.md`），那就只絕
        // 對化——它一存下來，下一次開它走的是上面那條路。
        let path = path.as_ref();
        let full = fs::canonicalize(path).unwrap_or_else(|_| match path.is_absolute() {
            true => path.to_path_buf(),
            false => std::env::current_dir()
                .map(|here| here.join(path))
                .unwrap_or_else(|_| path.to_path_buf()),
        });
        let path = full.as_path();
        // **What the file was, to be written back as** (#309, #310).
        let mut marked = false;
        let mut encoding = crate::encoding::UTF_8;
        // Before the read, not after it — see [`Buffer::reread`] for why a
        // stamp taken afterwards can pin a half-written file down as current.
        let seen = stamp_of(path);
        // Warning: **邊讀邊建，不要先把整個檔讀成一個 `Vec<u8>`**。`fs::read` 那一份和 rope 同時活着，峰值就是
        // 兩份；而且 macOS 的 malloc 釋放之後不把頁還給系統，所以「峰值」就是住下
        // 來的那個數。量過：361 MB 的檔，兩份是 775 MB，一份是 420 MB。
        let rope = match fs::File::open(path) {
            // **Told what it is**: read whole, and every byte must decode.
            Ok(_) if forced.is_some_and(|e| e != crate::encoding::UTF_8) => {
                let told = forced.unwrap_or(crate::encoding::UTF_8);
                let bytes = fs::read(path)?;
                let text = crate::encoding::decode_strict(told, &bytes).ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        say!(
                            "encoding.not-in",
                            path.display(),
                            crate::encoding::name(told)
                        ),
                    )
                })?;
                encoding = told;
                Rope::from_str(&text)
            }
            Ok(file) => {
                let mut reader = io::BufReader::with_capacity(64 * 1024, file);
                // BOM 要自己看：`Rope::from_reader` 不認它，而它既不算正文、也要
                // 在存檔時原樣寫回去（#309、#310）。
                let mut head = [0u8; 3];
                let got = read_up_to(&mut reader, &mut head)?;
                marked = got == 3 && head == BOM.as_bytes();
                let rest: Box<dyn io::Read> = match marked {
                    true => Box::new(reader),
                    false => Box::new(io::Read::chain(&head[..got], reader)),
                };
                match Rope::from_reader(rest) {
                    Ok(rope) => rope,
                    // **Not UTF-8: one of the three, or refused.** Read whole
                    // this time; a legacy manuscript is small, and the
                    // detector and the decoder both want the bytes.
                    Err(err) if err.kind() == io::ErrorKind::InvalidData => {
                        marked = false;
                        let bytes = fs::read(path)?;
                        match crate::encoding::detect(&bytes) {
                            crate::encoding::Detected::Sure(found, text) => {
                                encoding = found;
                                Rope::from_str(&text)
                            }
                            crate::encoding::Detected::Ask(candidates) => {
                                return Err(io::Error::other(crate::encoding::Undecided {
                                    path: path.to_path_buf(),
                                    candidates,
                                }));
                            }
                            crate::encoding::Detected::No => return Err(not_utf8(err, path)),
                        }
                    }
                    Err(err) => return Err(err),
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => Rope::new(),
            Err(err) => return Err(err),
        };
        // 開檔那一刻的樣子，逐塊算（見 [`digest_of`]）。
        let read_as = Some(digest_of(&rope));
        // Whether a crash left a draft here is decided once, now: the status
        // line asks every frame, and the answer cannot change under us.
        let tag = std::process::id().to_string();
        let (pending_draft, pending_swap) = match read_draft(path, &rope, &tag, None) {
            Some((text, at)) => (Some(text), Some(at)),
            None => (None, None),
        };
        // …and so is which markup it is written in. The name says, when it
        // says; otherwise the file itself does.
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
        let named = name.as_deref().and_then(crate::syntax::from_extension);
        let syntax = named.unwrap_or_else(|| crate::syntax::sniff_rope(&rope));
        // **A file read is vim's first change**: `` `[ `` on its first line
        // and `` `] `` on the last line read, both at the line's start.
        let read_span =
            (rope.len_chars() > 0).then(|| (0, rope.line_to_char(crate::motion::last_line(&rope))));
        // **Its own indentation says how it indents** (helix's
        // `auto_detect_indent_style`), under a modeline read after this.
        let guessed = guess_indent(&rope).into();
        let mut buffer = Buffer {
            path: Some(path.to_path_buf()),
            marked,
            encoding,
            on_disk: encoding,
            change_span: read_span,
            guessed,
            pending_draft,
            pending_swap,
            syntax,
            syntax_guessed: named.is_none(),
            seen,
            read_as,
            // **What the disk says, asked now rather than at `:w`.** Finding
            // out that a file cannot be written after an afternoon of typing
            // is the whole complaint. See [`disk_refuses_writes`].
            readonly: disk_refuses_writes(path),
            ..Buffer::blank(rope)
        };
        buffer.take_pristine(read_as);
        Ok(buffer)
    }

    /// Whether this buffer refuses to be edited (Feature #213).
    pub fn is_readonly(&self) -> bool {
        self.readonly
    }

    /// Whether the editor wrote this page itself — see `Self::computed`.
    pub fn is_computed(&self) -> bool {
        self.computed
    }

    /// Say so. Set once, where the report is built; nothing turns it off.
    pub fn set_computed(&mut self, on: bool) {
        self.computed = on;
    }

    /// **A preview tab of `main`**, of `kind`, locked to it or following
    /// the focus, under `label`: no text, no file, read-only, computed.
    pub fn preview_of(kind: PreviewKind, main: PathBuf, locked: bool, label: &str) -> Self {
        let mut buffer = Buffer::from_text("");
        buffer.label = Some(label.to_string());
        buffer.readonly = true;
        buffer.computed = true;
        buffer.from_nothing = false;
        buffer.preview = Some(PreviewTab { kind, main, locked });
        buffer
    }

    /// The file this tab shows the page of, when it is a preview.
    pub fn preview_main(&self) -> Option<&Path> {
        self.preview.as_ref().map(|tab| tab.main.as_path())
    }

    /// What kind of preview this tab is, when it is one.
    pub fn preview_kind(&self) -> Option<PreviewKind> {
        self.preview.as_ref().map(|tab| tab.kind)
    }

    /// Whether this tab is a preview locked to its document, rather than
    /// one following the focus.
    pub fn preview_locked(&self) -> bool {
        self.preview.as_ref().is_some_and(|tab| tab.locked)
    }

    /// **Point this preview at `main`**, locked or following, under
    /// `label`. Nothing for a tab that is not a preview.
    pub fn repoint_preview(&mut self, main: PathBuf, locked: bool, label: &str) {
        if let Some(tab) = self.preview.as_mut() {
            tab.main = main;
            tab.locked = locked;
            self.label = Some(label.to_string());
        }
    }

    /// Whether this tab is a preview rather than text.
    pub fn is_preview(&self) -> bool {
        self.preview.is_some()
    }

    /// The size and time the file had when this buffer last read or wrote
    /// it: a save changes it.
    pub fn disk_stamp(&self) -> Option<(u64, std::time::SystemTime)> {
        self.seen
    }

    /// Lock the buffer against editing, or unlock it.
    ///
    /// Unlocking is allowed even for a file the disk calls read-only: the
    /// editor is not the permission system, and a writer who says
    /// `:readonly` (off) is saying they will deal with the save when they get
    /// there. [`write_file_atomically`] still refuses, and says why.
    ///
    /// The other way round is not symmetrical: this locks the **text**, and
    /// `:w` still writes. Locking is for「do not let me type into this」, and
    /// a writer who locks a buffer they had already changed still owns those
    /// changes and may still save them.
    pub fn set_readonly(&mut self, on: bool) {
        // A preview has no text to unlock.
        self.readonly = on || self.preview.is_some();
        self.lock_is_the_disks = false;
    }

    /// Whether the file has changed since this buffer last read or wrote it.
    ///
    /// Size *and* modification time: a sync folder can restore a file with the
    /// same length, and an editor can write one with the same second on it, but
    /// the two together are wrong far less often than either alone. A file that
    /// has been deleted counts as changed — writing it back would resurrect
    /// something somebody removed.
    pub fn changed_underneath(&self) -> bool {
        let Some(path) = &self.path else {
            return false;
        };
        let Some(seen) = &self.seen else {
            // **No stamp means the file did not exist when it was opened** —
            // `yumete ch99.md` on a chapter not written yet. If something has
            // created it since (git, a download, the same file open
            // elsewhere), writing over it is exactly the loss this check is
            // for; if it still does not exist, there is nothing to lose.
            return path.exists();
        };
        let now = stamp_of(path);
        if now.as_ref() == Some(seen) {
            // Same size, same moment: nothing touched it. This is the answer
            // almost every time and it costs one `stat`.
            //
            // Warning: **Unless the moment is too recent to mean anything.** A file
            // system stamps mtime with a granularity — the kernel's timer tick
            // on Linux, and a full **two seconds** on exFAT, which is what a
            // USB stick is formatted as. Two writes inside one tick get the
            // same mtime, and if they are also the same length the stamp says
            // 「nothing touched it」 about a file that was rewritten.
            //
            // That is not merely a missed `:reload-auto`: this same answer
            // guards `:w` against writing over a file somebody else changed,
            // so a blind spot here is a manuscript overwritten in silence.
            //
            // The rule is git's, for the same problem: a stamp is only
            // conclusive once the file has been **quiet longer than any
            // granularity could hide**. Until then, read it and compare. The
            // cost is one read per `disk_tick` in the couple of seconds after
            // a save, and nothing at all after that.
            const TOO_RECENT: std::time::Duration = std::time::Duration::from_secs(2);
            let settled = now
                .as_ref()
                .and_then(|(_, at)| SystemTime::now().duration_since(*at).ok())
                .is_some_and(|quiet| quiet >= TOO_RECENT);
            if settled {
                return false;
            }
        }
        // Something touched it — but touching is not changing. Read it and see,
        // which for eight megabytes is about two and a half milliseconds and is
        // only paid when the cheap answer was inconclusive.
        let Some(had) = self.read_as else {
            return true;
        };
        let read = fs::read(path).ok();
        match read.and_then(|bytes| {
            decode_in(&bytes, path, self.on_disk)
                .ok()
                .map(|t| digest(&t))
        }) {
            // The bytes are the ones we read. Whatever happened to this file,
            // it did not happen to its contents.
            Some(now) => now != had,
            // Gone, or unreadable. Writing it back would resurrect something
            // somebody removed.
            None => true,
        }
    }

    /// Read the file again in `encoding` (`:open ++enc=big5` with no file).
    /// A file that does not decode in it leaves the buffer as it
    /// was.
    pub fn reread_as(&mut self, encoding: &'static crate::encoding::Encoding) -> io::Result<()> {
        let was = self.encoding;
        self.encoding = encoding;
        self.reread().inspect_err(|_| self.encoding = was)
    }

    /// Read the file again, throwing away what is in the buffer (`:e!`).
    pub fn reread(&mut self) -> io::Result<()> {
        let path = self
            .path
            .clone()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "buffer has no file name"))?;
        // **The stamp is taken first, and it is not a nicety.** Somebody
        // else's write is not atomic: `fmt > chapter.md` truncates, then
        // fills. Stamping afterwards pairs the half-written text we just read
        // with the finished file's size and mtime — so `changed_underneath`
        // says no forever, the buffer keeps the truncated version, and `:w`
        // writes it back over the good one. Stamped first, a write that lands
        // between the two lines leaves a mismatch, and the next tick reads it
        // again.
        let seen = stamp_of(&path);
        let bytes = fs::read(&path)?;
        // The encoding asked for, as helix's `:encoding` then `:reload`; one
        // that does not read the file falls back to the one it is in.
        let text = match decode_in(&bytes, &path, self.encoding) {
            Err(_) if self.on_disk != self.encoding => {
                let text = decode_in(&bytes, &path, self.on_disk)?;
                self.encoding = self.on_disk;
                text
            }
            read => read?,
        };
        self.on_disk = self.encoding;
        self.read_as = Some(digest(&text));
        self.beyond_the_file = false;
        // Whether the disk would take a save is asked with the text: a
        // file made writable since it was opened is no longer locked, and
        // one made read-only is.
        if self.lock_is_the_disks {
            self.readonly = disk_refuses_writes(&path);
        }
        self.rope = Rope::from_str(text.as_ref());
        // Read again: the text may be anything now, so the manual folds go.
        for set in self.folds.values_mut() {
            set.manual.clear();
        }
        self.seen = seen;
        self.revision = self.revision.wrapping_add(1);
        self.take_pristine(self.read_as);
        self.edit = None;
        self.journal = None;
        self.cursor = self.cursor.min(self.rope.len_chars());
        // A fresh read is a fresh start: the undo stack described a document
        // that is not here.
        self.history = History::default();
        self.guessed = guess_indent(&self.rope).into();
        Ok(())
    }

    /// The file this buffer is bound to, if any.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Name a buffer that has no file — a results listing, say.
    ///
    /// It stays unbound to any path, so `:w` on it still asks for a name rather
    /// than writing a listing over something.
    pub fn name_as(&mut self, label: &str) {
        self.label = Some(label.to_string());
    }

    /// Which markup this file is written in.
    pub fn syntax(&self) -> crate::syntax::Syntax {
        self.syntax
    }

    /// **The markup it has once saved as `path`**: the one the name says,
    /// when it says one and only a guess chose the markup it has now.
    pub fn syntax_as(&self, path: &Path) -> crate::syntax::Syntax {
        let named = path
            .file_name()
            .and_then(|n| crate::syntax::from_extension(&n.to_string_lossy()));
        named
            .filter(|_| self.syntax_guessed && !self.syntax_by_hand)
            .unwrap_or(self.syntax)
    }

    /// Whether the markup was read out of the file rather than out of its name.
    pub fn syntax_was_guessed(&self) -> bool {
        self.syntax_guessed
    }

    /// Whether the text still decides the syntax as it is written: a scratch
    /// that has no name yet, and whose syntax nobody — `:syntax`, a modeline —
    /// has chosen.
    pub fn sniffs_as_typed(&self) -> bool {
        self.from_nothing && self.path.is_none() && self.syntax_guessed && !self.syntax_by_hand
    }

    /// Guess the scratch's syntax again if its text changed since the last
    /// guess. Returns whether the guess is different.
    pub fn sniff_as_typed(&mut self) -> bool {
        if !self.sniffs_as_typed() || self.sniffed_at == self.revision {
            return false;
        }
        self.sniffed_at = self.revision;
        let now = crate::syntax::sniff_rope(&self.rope);
        std::mem::replace(&mut self.syntax, now) != now
    }

    /// Whether the markup was named (`:syntax`, `--syntax`) rather than guessed.
    pub fn syntax_set_by_hand(&self) -> bool {
        self.syntax_by_hand
    }

    /// Say which markup it is written in, overriding what was guessed.
    pub fn set_syntax(&mut self, syntax: crate::syntax::Syntax) {
        self.syntax = syntax;
    }

    /// [`Self::set_syntax`] for `:syntax` and `--syntax`, which a modeline
    /// read again later does not overrule.
    pub fn set_syntax_by_hand(&mut self, syntax: crate::syntax::Syntax) {
        self.syntax = syntax;
        self.syntax_by_hand = true;
    }

    /// **Read this file's modelines**: its settings of its own
    /// ([`Local`]) from what they say, and its syntax, which is then the
    /// file's own word and not a guess. What they said before goes.
    pub fn read_modelines(&mut self) {
        // The empty "line" after a final line break is not one.
        let mut n = self.rope.len_lines();
        if n > 1 && self.rope.line(n - 1).len_chars() == 0 {
            n -= 1;
        }
        let wanted: Vec<usize> = match n <= 2 * crate::modeline::LINES {
            true => (0..n).collect(),
            false => (0..crate::modeline::LINES)
                .chain(n - crate::modeline::LINES..n)
                .collect(),
        };
        let lines: Vec<String> = wanted
            .iter()
            .map(|&i| {
                let line = self.rope.line(i);
                // A line too long to be one is not copied out to find out.
                match line.len_bytes() > 4096 {
                    true => String::new(),
                    false => line.to_string().trim_end_matches(['\n', '\r']).to_string(),
                }
            })
            .collect();
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        let said = crate::modeline::scan(&refs);
        self.local = Local {
            tab_stop: said.tab_stop,
            indent_width: said.indent_width,
            tab_spaces: said.tab_spaces,
            text_width: said.text_width,
            said: (!said.said.is_empty()).then(|| said.said.join(" ")),
        };
        if let Some(syntax) = said.syntax.filter(|_| !self.syntax_by_hand) {
            self.syntax = syntax;
            self.syntax_guessed = false;
        }
    }

    /// When the text last changed, against every other buffer (`0`: never).
    pub fn edited(&self) -> u64 {
        self.edited
    }

    /// How many times the text has changed — a cache key for anything derived
    /// from the whole document.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// How many times this buffer has been written to disk. See the field.
    pub fn saves(&self) -> u64 {
        self.saves
    }

    /// Where the last change was, and how much longer it made the text —
    /// `None` when the whole rope was replaced. See the field.
    pub fn edit(&self) -> Option<(usize, isize)> {
        self.edit
    }

    /// **記一條改動**（`g;`/`g,`）。一行只記一條，最多一百條。
    fn note_change(&mut self, at: usize) {
        let at = at.min(self.rope.len_chars());
        let line = self.rope.char_to_line(at);
        match self.changes.last().copied() {
            // 同一行上的連續改動算一條，記最後那個位置——同 vim。
            Some(was)
                if was.min(self.rope.len_chars()) < self.rope.len_chars()
                    && self.rope.char_to_line(was.min(self.rope.len_chars())) == line =>
            {
                *self.changes.last_mut().unwrap() = at;
            }
            _ => {
                self.changes.push(at);
                if self.changes.len() > CHANGES {
                    self.changes.remove(0);
                }
            }
        }
        // 新改了東西，走查從末尾重新算起。
        self.changes_at = self.changes.len();
    }

    /// 改動表，舊的在前（`g;`/`g,`）。
    pub fn changes(&self) -> &[usize] {
        &self.changes
    }

    /// 走查停在第幾條，以及把它挪到哪一條。
    pub fn changes_at(&self) -> usize {
        self.changes_at
    }

    pub fn set_changes_at(&mut self, at: usize) {
        self.changes_at = at.min(self.changes.len());
    }

    /// 這一份稿子最後改在哪（`g.`）。
    pub fn last_edit(&self) -> Option<usize> {
        self.last_edit
    }

    /// Where the last change began (vim's `'.`), within the text.
    pub fn last_change_start(&self) -> Option<usize> {
        self.dot.map(|at| at.min(self.rope.len_chars()))
    }

    /// 只給測試：假裝這一份還没改過。Warning: 鋪固定裝置要往 rope 裏寫字，而那一下就把
    /// 「最後改在哪」記上了，於是「還没改過」這個狀態在測試裏造不出來。
    #[cfg(test)]
    pub fn reset_last_edit_for_test(&mut self) {
        self.last_edit = None;
    }

    /// Whether the buffer has unsaved modifications: **whether a save would
    /// write other bytes than the last read or save took** (`Fingerprint`).
    ///
    /// The one answer the `[+]`, `:q`, `:qa`, `:bc`, the buffer list, leaving
    /// a file and the recovery copy all ask. It is the same question `:diff`
    /// asks, so the two cannot disagree: typing a character and erasing it is
    /// clean, undoing back to the save is clean, and undoing past it is not,
    /// whichever way the history branched.
    ///
    /// Besides the text it compares what else decides the bytes, so
    /// `:encoding big5` on an unchanged file is a change. A recovered draft
    /// ([`Buffer::mark_modified`]) is always one: no file holds its text.
    ///
    /// Warning: **cheap, because the status line asks every frame.** Text of
    /// another length is answered without hashing; equal lengths hash once per
    /// revision (`Buffer::clean_at`) — about two milliseconds for eight
    /// megabytes, paid only on the edit that brings the length back.
    pub fn is_modified(&self) -> bool {
        if self.beyond_the_file {
            return true;
        }
        let pristine = &self.pristine;
        if self.encoding != pristine.encoding
            || self.marked != pristine.marked
            || self.ending != pristine.ending
        {
            return true;
        }
        if self.rope.len_bytes() != pristine.bytes {
            return true;
        }
        if let Some((at, answer)) = self.clean_at.get() {
            if at == self.revision {
                return answer;
            }
        }
        #[cfg(test)]
        DIGESTS_TAKEN.with(|taken| taken.set(taken.get() + 1));
        let answer = digest_of(&self.rope) != pristine.digest;
        self.clean_at.set(Some((self.revision, answer)));
        answer
    }

    /// Take the text as it stands as the clean one (`Buffer::pristine`),
    /// with its digest when the caller has it to hand.
    /// The save local history has not kept yet, if there is one; taking it
    /// clears it. See the field.
    pub fn take_version_due(&mut self) -> Option<(Rope, u64)> {
        self.version_due.take()
    }

    fn take_pristine(&mut self, digest: Option<u64>) {
        self.pristine = Fingerprint {
            bytes: self.rope.len_bytes(),
            digest: digest.unwrap_or_else(|| digest_of(&self.rope)),
            encoding: self.encoding,
            marked: self.marked,
            ending: self.ending,
        };
        self.clean_at.set(None);
    }

    /// Lay the input's colours over the text as it stands.
    pub fn set_input_ink(&mut self, lines: crate::ink::InkLines) {
        self.input_ink = Some(crate::ink::HeldInk {
            revision: self.revision,
            lines,
        });
    }

    /// **Text that has arrived on the input, put at the end** (`ye
    /// --pager` while the command is still writing), with its colours.
    ///
    /// Only into a buffer nobody has edited, unlocked or saved
    /// ([`Editor::collect_inflow`](crate::editor::Editor::collect_inflow)
    /// lets the input go first). So it is not an edit: a read-only buffer
    /// takes it, there is nothing to undo, and the text the buffer is clean
    /// against grows with it, `digest` being that whole text's
    /// (`digest_of_text` of all that has arrived). An undo point announced
    /// before it describes a text without it, and is dropped.
    pub fn append_arrived(&mut self, text: &str, ink: crate::ink::InkLines, digest: u64) {
        let was_modified = self.is_modified();
        let as_arrived = self
            .input_ink
            .as_ref()
            .is_some_and(|held| held.revision == self.revision);
        let end = self.rope.len_chars();
        self.rope.insert(end, text);
        self.revision += 1;
        self.history.pending = None;
        // Where it changed, so the rows already wrapped above stay as they are.
        self.edit = Some((end, text.chars().count() as isize));
        self.pristine.bytes += text.len();
        self.pristine.digest = digest;
        // Both texts grew by the same piece at the end: clean or changed as
        // before, without reading either again.
        self.clean_at.set(Some((self.revision, was_modified)));
        match (as_arrived, self.input_ink.as_mut()) {
            (true, Some(held)) => {
                held.extend(ink);
                held.revision = self.revision;
            }
            _ => self.input_ink = None,
        }
    }

    /// The input's colours on `line`: none once the text has been edited
    /// since they were laid.
    pub fn input_ink_on_line(&self, line: usize) -> &[crate::ink::InkRun] {
        match &self.input_ink {
            Some(held) if held.revision == self.revision => held.on_line(line),
            _ => &[],
        }
    }

    /// Whether the input's colours are drawn.
    pub fn has_input_ink(&self) -> bool {
        self.input_ink
            .as_ref()
            .is_some_and(|held| held.revision == self.revision && !held.lines.is_empty())
    }

    /// Insert `text` at character index `char_idx`, marking the buffer modified.
    ///
    /// Indices are counted in `char`s (Unicode scalar values), consistent with
    /// [`TextStore::char_count`]. Panics if `char_idx` is out of bounds.
    ///
    /// A read-only buffer is not moved, and **says so** (Feature #213): the
    /// answer is an [`Edit`], and `#[must_use]` means a caller cannot receive
    /// one and walk on. It lives here because this is the one place the rope
    /// moves, so no path — a table reflow, `:s`, a filter, a feature written
    /// next year — can change the text without meeting the lock.
    ///
    /// It does not return in silence on the grounds that the editor refuses
    /// earlier: an edit path that does not refuse earlier would move the cursor
    /// past text that was not inserted, and the screen and the rope would
    /// disagree until something redrew. **The state around the text is exactly
    /// what a silent refusal cannot protect**, and the `Err` is what lets a
    /// caller protect it — see [`Buffer::replace`] for the two-step case, where
    /// half an edit is the hazard.
    #[must_use = "a read-only buffer refuses the edit; the caller has to say so"]
    pub fn insert(&mut self, char_idx: usize, text: &str) -> Edit {
        if self.readonly {
            return Err(ReadOnly);
        }
        self.earn_snapshot();
        self.shift_folds(char_idx, 0, text);
        let cut = self.cut_of(char_idx, 0);
        self.rope.insert(char_idx, text);
        self.carry_selections(cut, char_idx + text.chars().count());
        self.edited = next_edit();
        self.revision += 1;
        self.edit = Some((char_idx, text.chars().count() as isize));
        if let Some(journal) = self.journal.as_mut() {
            journal.push((char_idx, 0, text.chars().count()));
        }
        self.log_edit(char_idx, 0, text.chars().count());
        // **最後改動在哪**（`g.`，#405 之外）。插入記的是**寫完之後的那一
        // 頭**，和 vi 的 `'.` 一樣：剛打完一段話按 `g.` 回來，要回到的是話的末尾。
        self.last_edit = Some(char_idx + text.chars().count());
        self.dot = Some(char_idx);
        self.note_change(char_idx + text.chars().count());
        self.shift_insert_stop(char_idx, 0, text.chars().count());
        Ok(())
    }

    /// Remove the characters in `range` (a half-open range of `char` indices),
    /// marking the buffer modified. Panics if the range is out of bounds.
    /// A read-only buffer is not moved and says so; see [`Buffer::insert`].
    #[must_use = "a read-only buffer refuses the edit; the caller has to say so"]
    pub fn remove(&mut self, range: Range<usize>) -> Edit {
        if self.readonly {
            return Err(ReadOnly);
        }
        let taken = range.end - range.start;
        self.earn_snapshot();
        let at = range.start;
        self.shift_folds(at, taken, "");
        let cut = self.cut_of(at, taken);
        self.rope.remove(range);
        self.carry_selections(cut, at);
        self.edited = next_edit();
        self.revision += 1;
        self.edit = Some((at, -(taken as isize)));
        if let Some(journal) = self.journal.as_mut() {
            journal.push((at, taken, 0));
        }
        self.log_edit(at, taken, 0);
        // 刪掉的那一段没有「末尾」可回，回到它原來的起點。
        self.last_edit = Some(at);
        self.dot = Some(at);
        self.note_change(at);
        self.shift_insert_stop(at, taken, 0);
        Ok(())
    }

    /// Write `text` over `range`, in one step.
    ///
    /// The reason it exists rather than being spelled `remove` then `insert`:
    /// **those two can refuse independently, and a caller that checks only the
    /// first can leave the range gone and the text unwritten.** Nothing here
    /// can, because the lock is asked once, before either half runs. Eleven
    /// places in the editor were that pair; they are this now.
    #[must_use = "a read-only buffer refuses the edit; the caller has to say so"]
    pub fn replace(&mut self, range: Range<usize>, text: &str) -> Edit {
        self.write_over(range, text, Carry::Cut)
    }

    /// **Write `text` over `range` as a rewrite of the lines it covers**, the
    /// way `:s`, `~` and `r` rewrite them, rather than as a cut and a put.
    ///
    /// vim moves its marks through those by the lines they add or take and
    /// never by column (`mark_adjust`; `op_tilde` and `op_replace` move none):
    /// a place keeps its line and column while its line is still there, and
    /// the lines below move by the lines added or taken. The lines the text
    /// left alone at either end are found by comparing them, so a rewrite of
    /// the whole buffer moves only what lies past the lines it changed; a
    /// line it took goes with the marks that go with their line, and the
    /// rest land on its first line, as vim's filter leaves them.
    #[must_use = "a read-only buffer refuses the edit; the caller has to say so"]
    pub fn rewrite(&mut self, range: Range<usize>, text: &str) -> Edit {
        self.write_over(range, text, Carry::Lines(None))
    }

    /// [`Self::rewrite`], told where each line went: `rows[i]` is the line
    /// the `i`th line from the range's first now begins on, as `:s` knows
    /// when its replacement puts line breaks (vim keeps a mark on the first
    /// of the lines its line became). The lines in `joined`, counted the
    /// same way, were joined to the line above, and the marks that go with
    /// their line go with them, as vim's `:s` deletes those lines — unless
    /// `shifts` is not empty: then the lines were joined as vim's `J` joins
    /// them (`:s/\n//`), and the places on the `i`th of them move onto the
    /// line above, `shifts[i]` columns to the right.
    #[must_use = "a read-only buffer refuses the edit; the caller has to say so"]
    pub fn rewrite_rows(
        &mut self,
        range: Range<usize>,
        text: &str,
        rows: &[usize],
        joined: &[usize],
        shifts: &[usize],
    ) -> Edit {
        self.write_over(range, text, Carry::Lines(Some((rows, joined, shifts))))
    }

    fn write_over(&mut self, range: Range<usize>, text: &str, carry: Carry) -> Edit {
        if self.readonly {
            return Err(ReadOnly);
        }
        let start = range.start;
        let taken = range.end - range.start;
        self.earn_snapshot();
        self.shift_folds(start, taken, text);
        let first = self.rope.char_to_line(start);
        let (cut, before) = match carry {
            Carry::Cut => (self.cut_of(start, taken), None),
            Carry::Lines(_) => (None, self.keeps_places().then(|| self.rope.clone())),
        };
        self.rope.remove(range);
        self.rope.insert(start, text);
        match (carry, before) {
            (Carry::Cut, _) => self.carry_selections(cut, start + text.chars().count()),
            (Carry::Lines(rows), Some(before)) => {
                let last = (
                    before.char_to_line(start + taken),
                    self.rope.char_to_line(start + text.chars().count()),
                );
                self.carry_lines(&before, first, last, rows);
            }
            (Carry::Lines(_), None) => {}
        }
        self.edited = next_edit();
        self.revision += 1;
        self.edit = Some((start, text.chars().count() as isize - taken as isize));
        if let Some(journal) = self.journal.as_mut() {
            journal.push((start, taken, text.chars().count()));
        }
        self.log_edit(start, taken, text.chars().count());
        self.last_edit = Some(start + text.chars().count());
        self.dot = Some(start);
        self.shift_insert_stop(start, taken, text.chars().count());
        Ok(())
    }

    /// Where the last change or yank began and ended (vim's `` `[ `` and
    /// `` `] ``); see the field.
    pub fn change_span(&self) -> Option<(usize, usize)> {
        let len = self.rope.len_chars();
        self.change_span
            .map(|(start, end)| (start.min(len), end.min(len)))
    }

    /// The span a yank or a put names, its end on the last character.
    pub fn set_change_span(&mut self, start: usize, end: usize) {
        self.change_span = Some((start, end));
    }

    /// The next edit starts a new change: a key outside Insert was pressed.
    pub fn close_change_span(&mut self) {
        self.change_span_open = false;
    }

    /// Grow the change span over an edit at `at` that took `taken` characters
    /// out and put `put` in. Within one change the marks already there move
    /// with the text and the span widens to cover the new edit (`cw`: the
    /// delete leaves both at the word, the typing carries `` `] `` past it).
    fn widen_change_span(&mut self, at: usize, taken: usize, put: usize) {
        let shift = |pos: usize| match pos {
            pos if pos < at => pos,
            pos if pos < at + taken => at,
            pos => pos - taken + put,
        };
        // **Text put in place of text ends `` `] `` on its last character**
        // (`~`, `gU`, `r`: vim's `b_op_end = oap->end`); text only added ends
        // it past what is typed, as Insert does.
        let last = match taken > 0 && put > 0 {
            true => at + put - 1,
            false => at + put,
        };
        self.change_span = Some(match self.change_span {
            Some((start, end)) if self.change_span_open => {
                (shift(start).min(at), shift(end).max(last))
            }
            _ => (at, last),
        });
        self.change_span_open = true;
    }

    /// Where the last Insert here stopped (`gi`); see the field.
    pub fn insert_stop(&self) -> Option<usize> {
        self.insert_stop.map(|at| at.min(self.rope.len_chars()))
    }

    /// Note where an Insert just stopped (`gi`).
    pub fn set_insert_stop(&mut self, at: usize) {
        self.insert_stop = Some(at);
    }

    /// Note an edit in [`Self::edit_log`].
    fn log_edit(&mut self, at: usize, taken: usize, put: usize) {
        self.widen_change_span(at, taken, put);
        self.edit_log.push_back((self.revision, at, taken, put));
        if self.edit_log.len() > EDIT_LOG {
            self.edit_log.pop_front();
        }
    }

    /// **A place noted at `revision`, carried to now** (the jump
    /// list): each insert, delete or replace since moves it, as helix moves
    /// its jumps through every change; a place inside what was taken lands
    /// where the edit began. A re-read, an undo or a redo swaps the whole
    /// text and moves nothing, so across one of those the place stays as the
    /// number it was.
    pub fn carried(&self, revision: u64, at: usize) -> usize {
        let mut at = at;
        for &(made, from, taken, put) in &self.edit_log {
            if made <= revision {
                continue;
            }
            if at >= from + taken {
                at = at + put - taken;
            } else if at > from {
                at = from;
            }
        }
        at.min(self.rope.len_chars())
    }

    /// An undo or a redo swaps the whole text: the lines it really changed
    /// go to the diagnostics as an edit would.
    ///
    /// Compared line by line on the ropes from both ends, never copied out:
    /// an undo in a long manuscript costs its changed lines, not the book.
    /// **An undo or a redo is a change of whole lines to vim's marks**:
    /// `` `[ `` at the start of the first line it changed, `` `] `` at the
    /// start of the last line it left there, or of the first when it left
    /// none (`u_undoredo`).
    fn mark_lines_stepped(&mut self, before: &Rope) {
        let (was, now) = (before.len_lines(), self.rope.len_lines());
        let head = (0..was.min(now))
            .take_while(|&i| before.line(i) == self.rope.line(i))
            .count();
        let most = was.min(now) - head;
        let tail = (1..=most)
            .take_while(|&i| before.line(was - i) == self.rope.line(now - i))
            .count();
        let last_line = crate::motion::last_line(&self.rope);
        let first = head.min(last_line);
        let last = (now - tail).saturating_sub(1).max(first).min(last_line);
        self.change_span = Some((self.rope.line_to_char(first), self.rope.line_to_char(last)));
        self.change_span_open = false;
        // The lines it changed went and others came, as vim's `u_undoredo`
        // tells `mark_adjust`: a place on them goes to the first, one below
        // moves with the lines.
        let (old_end, new_end) = (was - tail, now - tail);
        if old_end != new_end {
            // The marks that go with their line go with those (an undo point
            // brings back the ones it kept).
            self.drop_marks_on(head..old_end);
            self.move_selections(|(line, column)| match line {
                line if line < head => (line, column),
                line if line >= old_end => (line - old_end + new_end, column),
                _ => (head, column),
            });
        }
    }

    /// The last Visual selection here; see [`LastSelection`].
    pub fn last_selection(&self) -> Option<LastSelection> {
        self.last_selection
    }

    /// Keep `selection` as the last Visual selection here.
    pub fn set_last_selection(&mut self, selection: Option<LastSelection>) {
        self.last_selection = selection;
    }

    /// Hold the Visual selection up while a key runs, so its edits move it
    /// (see `Self::held_selections`).
    pub fn hold_selection(&mut self, selection: LastSelection) {
        self.held_selections.push(selection);
    }

    /// **The selection the running key ends with**, in place of the one
    /// it held: vim's Visual `p` leaves `gv` on the text put. With nothing
    /// held, the last selection.
    pub fn settle_selection(&mut self, selection: LastSelection) {
        match self.held_selections.last_mut() {
            Some(held) => *held = selection,
            None => self.last_selection = Some(selection),
        }
    }

    /// The selection [`Self::hold_selection`] held, moved with what the key
    /// did.
    pub fn release_selection(&mut self) -> Option<LastSelection> {
        self.held_selections.pop()
    }

    /// What an edit taking `taken` characters at `at` takes, read before it
    /// does; `None` when nothing is kept to move.
    fn cut_of(&self, at: usize, taken: usize) -> Option<Cut> {
        if !self.keeps_places() {
            return None;
        }
        let rope = &self.rope;
        let line = rope.char_to_line(at);
        let end = at + taken;
        let last = rope.char_to_line(end);
        let last_start = rope.line_to_char(last);
        Some(Cut {
            line,
            column: at - rope.line_to_char(line),
            lines: last - line,
            end_column: end - last_start,
            to_line_end: end == crate::motion::line_end(rope, last_start),
            from_line_end: at == crate::motion::line_end(rope, at),
            blank_tail: rope
                .slice(last_start.max(at)..end)
                .chars()
                .all(|c| c == ' ' || c == '\t'),
            splits: false,
        })
    }

    /// Whether a selection or a mark is kept here for an edit to move.
    fn keeps_places(&self) -> bool {
        self.last_selection.is_some()
            || !self.held_selections.is_empty()
            || !self.named_marks.is_empty()
    }

    /// Move the kept selections through a rewrite of the lines from `first`
    /// to `last` (see [`Self::rewrite`]): the last line written over as the
    /// text was, `before`, and as it is now.
    ///
    /// Only those lines are compared. The lines past them are the same text
    /// moved by the lines added or taken, and when there are none every
    /// place keeps its line, so nothing is compared at all: `~` or `r` on a
    /// long file costs what the lines they touch cost.
    fn carry_lines(
        &mut self,
        before: &Rope,
        first: usize,
        last: (usize, usize),
        rows: Option<(&[usize], &[usize], &[usize])>,
    ) {
        let (joined, shifts) =
            rows.map_or((&[][..], &[][..]), |(_, joined, shifts)| (joined, shifts));
        let rows = rows.map(|(rows, _, _)| rows);
        // Joined as `J` joins: nothing on them goes, and each place moves
        // right by the length of the line it now follows.
        let kept = !shifts.is_empty();
        let shift = |line: usize| match kept && line >= first {
            true => joined
                .binary_search(&(line - first))
                .ok()
                .and_then(|i| shifts.get(i))
                .copied()
                .unwrap_or(0),
            false => 0,
        };
        let (was, now) = (before.len_lines(), self.rope.len_lines());
        if rows.is_none() && was == now {
            return;
        }
        let (head, tail) = match rows {
            Some(_) => (0, 0),
            None => {
                let within = last.0.min(last.1) + 1;
                let head = first
                    + (first..within.min(was.min(now)))
                        .take_while(|&i| before.line(i) == self.rope.line(i))
                        .count();
                let most = was.min(now) - head;
                let past = (was - 1 - last.0).min(most);
                let tail = past
                    + (past + 1..=most)
                        .take_while(|&i| before.line(was - i) == self.rope.line(now - i))
                        .count();
                (head, tail)
            }
        };
        let to = |line: usize| -> Option<usize> {
            match rows {
                _ if line < first => Some(line),
                Some(rows) => match rows.get(line - first) {
                    Some(&row) => Some(row),
                    None => Some((line + now).saturating_sub(was)),
                },
                None if line < head => Some(line),
                None if line >= was - tail => Some(line + now - was),
                None => (line < now - tail).then_some(line),
            }
        };
        self.named_marks.retain(|_, mark| {
            let gone = !kept
                && mark.place.0 >= first
                && joined.binary_search(&(mark.place.0 - first)).is_ok();
            !(mark.goes_with_line && (gone || to(mark.place.0).is_none()))
        });
        self.move_selections(|(line, column)| (to(line).unwrap_or(first), column + shift(line)));
    }

    /// Move the kept selections through the edit that took `cut` and put
    /// text ending at `put_end`.
    fn carry_selections(&mut self, cut: Option<Cut>, put_end: usize) {
        let Some(cut) = cut else { return };
        let cut = Cut {
            splits: self.splitting,
            ..cut
        };
        let put_line = self.rope.char_to_line(put_end);
        let put_lines = put_line - cut.line;
        let put_column = put_end - self.rope.line_to_char(put_line);
        // Lines taken and none put in their place are deleted, and the marks
        // that go with their line go with them (vim's `del_lines`).
        if put_lines == 0 {
            self.drop_marks_on(cut.lines_gone());
        }
        self.move_selections(|place| carry_place(place, cut, put_lines, put_column));
    }

    fn move_selections(&mut self, by: impl Fn(Place) -> Place) {
        self.last_selection = self.last_selection.map(|one| one.moved(&by));
        for one in &mut self.held_selections {
            *one = one.moved(&by);
        }
        for mark in self.named_marks.values_mut() {
            mark.place = by(mark.place);
        }
    }

    /// Say that the edits until this is said again split their line, as
    /// Insert's Enter does: the marks after it stay on that line (see
    /// `Cut::splits`).
    pub fn split_lines(&mut self, on: bool) {
        self.splitting = on;
    }

    /// Forget the marks on `lines` that go with their line.
    fn drop_marks_on(&mut self, lines: Range<usize>) {
        self.named_marks
            .retain(|_, mark| !(mark.goes_with_line && lines.contains(&mark.place.0)));
    }

    /// The mark `name` here, if it stands here.
    pub fn named_mark(&self, name: char) -> Option<NamedMark> {
        self.named_marks.get(&name).copied()
    }

    /// Every mark that stands here, by name.
    pub fn named_marks(&self) -> impl Iterator<Item = (char, NamedMark)> + '_ {
        self.named_marks.iter().map(|(&name, &mark)| (name, mark))
    }

    /// Set mark `name` here, or forget it with `None`.
    pub fn set_named_mark(&mut self, name: char, mark: Option<NamedMark>) {
        match mark {
            Some(mark) => self.named_marks.insert(name, mark),
            None => self.named_marks.remove(&name),
        };
    }

    fn note_lines_changed(&mut self, before: &Rope) {
        let (was, now) = (before.len_lines(), self.rope.len_lines());
        if was == now || self.path.is_none() {
            return;
        }
        let head = (0..was.min(now))
            .take_while(|&i| before.line(i) == self.rope.line(i))
            .count();
        let most = was.min(now) - head;
        let tail = (1..=most)
            .take_while(|&i| before.line(was - i) == self.rope.line(now - i))
            .count();
        let (taken, put) = (was - head - tail, now - head - tail);
        if taken != put {
            self.line_edits.push((head, taken, put, true));
        }
    }

    /// Move every window's folds through an edit about to be made: `taken`
    /// characters at `at` become `put`. Asked before the rope changes, so
    /// whether `at` starts a line is the text's as it was.
    fn shift_folds(&mut self, at: usize, taken: usize, put: &str) {
        let len = self.rope.len_chars();
        let (from, to) = (at.min(len), (at + taken).min(len));
        let lines_taken = self
            .rope
            .slice(from..to)
            .chars()
            .filter(|c| *c == '\n')
            .count();
        let lines_put = put.matches('\n').count();
        if lines_taken != lines_put {
            let line = self.rope.char_to_line(from);
            let at_start = from == self.rope.line_to_char(line);
            // A replacement of many lines (a formatter, `:convert`, the whole
            // file read again) moves only the lines it really changed, or
            // every diagnostic in it would land on its first line.
            let edit = match lines_taken > 1 && lines_put > 1 {
                true => {
                    let was = self.rope.slice(from..to).to_string();
                    lines_changed(&was, put).map(|(skip, taken, put)| match skip {
                        0 => (line, taken, put, at_start),
                        _ => (line + skip, taken, put, true),
                    })
                }
                false => Some((line, lines_taken, lines_put, at_start)),
            };
            self.line_edits.extend(edit);
        }
        if self
            .folds
            .values()
            .all(|set| set.manual.is_empty() && set.closed_headings.is_empty())
        {
            return;
        }
        let change = crate::fold::Change {
            at,
            taken,
            put: put.chars().count(),
            starts_line: at == 0 || (at <= self.rope.len_chars() && self.rope.char(at - 1) == '\n'),
            put_starts_with_break: put.starts_with('\n') || put.starts_with("\r\n"),
            put_ends_with_break: put.ends_with('\n'),
            break_after: {
                let line = self
                    .rope
                    .char_to_line((at + taken).min(self.rope.len_chars()));
                (line + 1 < self.rope.len_lines()).then(|| self.rope.line_to_char(line + 1) - 1)
            },
        };
        for set in self.folds.values_mut() {
            set.shift(change);
        }
    }

    /// The folds of an undo point, each window's as it had them, each fold
    /// open or closed as it is now.
    ///
    /// `before` is the text the undo replaced: a fold made since the point
    /// is moved through the difference, found as what the two texts do not
    /// share at their start and end.
    fn restore_folds(&mut self, kept: &crate::fold::FoldMap, before: &Rope) {
        let after = &self.rope;
        let made_since = self.folds.iter().any(|(window, set)| {
            let since = kept.get(window).map_or(0, |then| then.next_id());
            set.manual.iter().any(|f| f.id > since) || !set.closed_headings.is_empty()
        });
        let undone = made_since.then(|| {
            let (a, b) = (before.len_chars(), after.len_chars());
            let prefix = before
                .chars()
                .zip(after.chars())
                .take_while(|(x, y)| x == y)
                .count();
            let room = a.min(b) - prefix;
            let suffix = before
                .chars_at(a)
                .reversed()
                .zip(after.chars_at(b).reversed())
                .take(room)
                .take_while(|(x, y)| x == y)
                .count();
            let put = b - prefix - suffix;
            crate::fold::Change {
                at: prefix,
                taken: a - prefix - suffix,
                put,
                starts_line: prefix == 0 || before.char(prefix - 1) == '\n',
                put_starts_with_break: put > 0 && after.char(prefix) == '\n',
                put_ends_with_break: put > 0 && after.char(prefix + put - 1) == '\n',
                break_after: None,
            }
        });
        for (window, set) in self.folds.iter_mut() {
            match kept.get(window) {
                Some(then) => set.restore(then, undone),
                None => {
                    let empty = crate::fold::FoldSet::default();
                    set.restore(&empty, undone);
                }
            }
        }
    }

    /// `window`'s folds in this buffer, when it has any.
    pub fn folds(&self, window: u64) -> Option<&crate::fold::FoldSet> {
        self.folds.get(&window)
    }

    /// `window`'s folds in this buffer, made when it has none.
    pub fn folds_mut(&mut self, window: u64) -> &mut crate::fold::FoldSet {
        self.folds.entry(window).or_default()
    }

    /// Every window's folds in this buffer, as a copy to hand back to
    /// [`Self::put_folds_through`].
    pub fn fold_map(&self) -> crate::fold::FoldMap {
        self.folds.clone()
    }

    /// The folds `before` held before an edit, each moved through `to`,
    /// which says where a character of the text before the edit is in the
    /// text after it. For an edit that rearranges text rather than
    /// replacing it, where the general shift can only squeeze what it
    /// crossed.
    pub fn put_folds_through(
        &mut self,
        mut before: crate::fold::FoldMap,
        to: &dyn Fn(usize) -> usize,
    ) {
        for set in before.values_mut() {
            set.remap(to);
        }
        self.folds = before;
    }

    /// A new window shows what the window it was split from shows, folds
    /// and all, as vim's `:split` copies them.
    pub fn copy_folds(&mut self, from: u64, to: u64) {
        if let Some(set) = self.folds.get(&from).cloned() {
            self.folds.insert(to, set);
        }
    }

    /// A window closed: its folds go.
    pub fn forget_folds(&mut self, window: u64) {
        self.folds.remove(&window);
    }

    /// Move the `gi` stop through an edit: `taken` characters at `at` became
    /// `put`. A stop inside what was taken lands where the edit began.
    fn shift_insert_stop(&mut self, at: usize, taken: usize, put: usize) {
        if let Some(stop) = self.insert_stop.as_mut() {
            if *stop >= at + taken {
                *stop = *stop + put - taken;
            } else if *stop > at {
                *stop = at;
            }
        }
    }

    // ---- Crash recovery (Feature #79) -------------------------------------

    /// The recovery copy's oldest name, `chapter.md` → `.chapter.md.yumete`
    /// beside it — still read and still removed by a discard, never
    /// written; a scratch buffer's copy in the data directory. A session
    /// writes `Self::session_swap_path`.
    pub fn swap_path(&self) -> Option<PathBuf> {
        match &self.path {
            Some(path) => swap_path_for(path),
            // A buffer with no file has nowhere of its own to put a copy — and
            // `yumete` with no argument and an hour of typing is an ordinary way
            // to start a scene. So it is given a place in the data directory instead; the editor hands it
            // one, because only the front end knows where that is.
            None => self.scratch_swap.clone(),
        }
    }

    /// Where the last recovery copy actually landed, if one did.
    ///
    /// `write_swap` answers `Ok(())` for a buffer with nowhere to keep a copy
    /// (an unnamed scratch that has not been given a draft path yet) — nothing
    /// is owed, so nothing failed. A caller about to delete the *only* other
    /// copy of some text needs the stronger fact, which is this one.
    pub fn recovery_copy(&self) -> Option<&Path> {
        self.wrote_at.as_deref()
    }

    /// 問過了，答的是「暫時不管」——別再自己站出來。
    pub fn leave_the_draft_alone(&mut self) {
        self.draft_left_alone = true;
    }

    /// **Act as if no recovery copy had been found**: nothing is asked, and
    /// the copy stays on disk for a session that does read it.
    pub fn pass_over_the_draft(&mut self) {
        self.pending_draft = None;
        self.pending_swap = None;
    }

    /// 這一份的草稿要不要自己把那一問擺出來。
    pub fn draft_wants_asking(&self) -> bool {
        self.recovered_draft().is_some() && !self.draft_left_alone
    }

    pub fn keep_drafts_at(&mut self, path: PathBuf) {
        if self.path.is_none() && self.scratch_swap.is_none() {
            self.scratch_swap = Some(path);
        }
    }

    /// Whether this buffer is keeping a draft under a name of its own.
    #[cfg(test)]
    pub fn scratch_draft(&self) -> Option<&Path> {
        self.scratch_swap.as_deref()
    }

    /// **Write this file's recovery copies into `dir`** — the data
    /// directory's `drafts/` — rather than beside the file. The first answer
    /// stands, as with [`Self::keep_drafts_at`].
    pub fn keep_copies_in(&mut self, dir: &Path) {
        if self.copies_dir.is_none() {
            self.copies_dir = Some(dir.to_path_buf());
        }
    }

    /// **Look again for a copy a crash left**, now that the directory the
    /// copies are kept in is known: the newest of those in it and of those
    /// older versions left beside the file is the one offered.
    pub fn look_for_copies(&mut self) {
        let Some(path) = self.path.clone() else {
            return;
        };
        if let Some((text, at)) = read_draft(
            &path,
            &self.rope,
            &self.draft_tag,
            self.copies_dir.as_deref(),
        ) {
            self.pending_draft = Some(text);
            self.pending_swap = Some(at);
        }
    }

    /// Where *this* session writes its recovery copy: **a name of its own**,
    /// `%home%me%ch1.md.4321.yumete-swp` in the copies directory (see
    /// [`draft_path_for`]).
    ///
    /// **This is the whole of #305.** Refusing to overwrite an un-taken draft
    /// was right; refusing to write *at all* was the accident, and it made the
    /// one session that most needs a recovery copy — the one that just reopened
    /// a file after a crash — the one session that had none. It also had two
    /// yumetes on one chapter writing over each other, because ownership was a
    /// field in a process and the other process cannot see a field.
    ///
    /// Warning: **每個進程一份，永遠**：救命稿按 pid 分家。只在「來的時候已經有別人的
    /// 草稿」時纔分家的話，兩個 yumete 同時開一個乾淨的檔，兩邊寫的是同一個名字：
    /// 誰後寫誰贏，而任一邊按 `:w` 就把那一份刪掉——另一邊没存的工作連救命稿都没有
    /// 了。實測 6/6 丟。
    ///
    /// 分了家，`clear_swap` 拿走的只會是 `wrote_at`（自己這一份），刪不到別
    /// 人的；開檔時 `read_draft` 本來就掃這個檔的每一份，所以撿得回來。
    fn session_swap_path(&self) -> Option<PathBuf> {
        let swap = self.swap_path()?;
        // **没有檔名的那一種已經是自己的了**：草稿路徑是編輯器給的，一個會話
        // 一個，撞不上別人——再綴一次 pid 只會讓 `scratch_draft()` 指不着它。
        if self.path.is_none() {
            return Some(swap);
        }
        draft_path_for(
            self.path.as_deref()?,
            &self.draft_tag,
            self.copies_dir.as_deref(),
        )
    }

    /// Stand in for another yumete — **a test's way of being two sessions**.
    /// Digits only, or [`read_draft`] will not find what this writes.
    #[cfg(test)]
    pub fn pretend_to_be_session(&mut self, digits: &str) {
        debug_assert!(digits.chars().all(|c| c.is_ascii_digit()) && !digits.is_empty());
        self.draft_tag = digits.to_string();
    }

    /// Write the recovery copy.
    ///
    /// Written atomically like a save, so a crash *during* the recovery write
    /// cannot destroy the copy the last one left.
    pub fn write_swap(&mut self) -> io::Result<()> {
        let Some(swap) = self.session_swap_path() else {
            // Nowhere to write is nothing owed. Without this the idle wake-up
            // (#383) would fire every interval for the rest of the session on a
            // buffer that can never have a copy kept beside it.
            self.swapped_at = Some(self.revision);
            return Ok(());
        };
        // **空的草稿不是草稿**。
        //
        // 没有名字的那一份打過字又清空了——`is_modified` 照樣是真，於是每一趟
        // 都往盤上寫一個 **0 字節**的檔；下一次開編輯器它就報「有 1 份没存的草稿」，
        // 而 `:recover` 取回來的是一張白紙。
        //
        // Warning: **只管没有名字的那一份**。一份**有名字**的稿子被清空是一次真的改動
        // ——那正是最該留一份副本的時候（「我把整章删了」），刪掉它就是幫倒忙。
        if self.path.is_none() && self.rope.len_chars() == 0 {
            self.clear_swap();
            self.swapped_at = Some(self.revision);
            return Ok(());
        }
        // Warning: **pid 會重用，而這個名字是用 pid 綴的**。
        // 重啓之後 pid 從小號重發，於是「我的名字」偶爾正好是上一回崩掉、**還没
        // 人撿**的那一份草稿。無條件往那個名字寫的話，崩的那一回的字當場没了
        // ——而狀態欄還掛着 `[draft]` 說「有一份等你撿」，再崩一次撿回來的是自己。
        // #305 那條「不許蓋掉没人撿的草稿」不能靠「名字不會撞」成立。
        //
        // 撞上了就說明**原主人一定走了**（這個號現在是我的），所以把那一份挪到旁
        // 邊一個空名字上，照舊端出來。不改自己的名字：名字裏那個 pid 正是別的
        // session 用來看「這一份的主人還在不在」的（見 `owner_still_running`）。
        if self.pending_swap.as_deref() == Some(swap.as_path()) {
            if let Some(aside) = draft_moved_aside(&swap) {
                if fs::rename(&swap, &aside).is_ok() {
                    self.pending_swap = Some(aside);
                }
            }
        }
        // The manuscript is the model for the copy's permissions — see
        // `write_atomically_like`. A scratch buffer has no manuscript, and
        // there the umask is the only answer there is.
        let like = self.path.clone();
        self.write_body(&swap, like.as_deref(), false, false)?;
        self.wrote_at = Some(swap);
        self.swapped_at = Some(self.revision);
        // Only true of the canonical name: writing beside somebody's draft
        // does not make it ours to remove.
        self.owns_swap = self.pending_draft.is_none();
        Ok(())
    }

    /// Whether a crash right now would take something the recovery copy does
    /// not have (#383).
    ///
    /// `is_modified` is about the **document**: it is true while a save would
    /// change the file. This is about the **copy**: it goes false the
    /// moment one is written and true again on the next edit, which is what
    /// lets the loop stop waking up when there is nothing left to insure.
    pub fn draft_is_stale(&self) -> bool {
        self.is_modified() && self.swapped_at != Some(self.revision)
    }

    /// Remove the recovery copy, if it is this session's to remove.
    ///
    /// A copy this session never wrote is somebody's unrecovered work — a
    /// crashed session's, or a second yumete's — and quitting is not a reason
    /// to throw it away. 面板上的「丟棄恢復文件」是唯一那麽說的一格。
    pub fn clear_swap(&mut self) {
        // This session's own copy, wherever it put it — never the draft it
        // found on arrival, which belongs to whoever has not recovered it yet.
        if let Some(mine) = self.wrote_at.take() {
            let _ = fs::remove_file(mine);
        }
        if self.owns_swap {
            self.pending_draft = None;
            self.pending_swap = None;
        }
    }

    /// Remove the recovery copy whoever wrote it — the writer said to.
    pub fn discard_swap(&mut self) {
        for gone in [
            self.pending_swap.take(),
            self.wrote_at.take(),
            self.swap_path(),
        ]
        .into_iter()
        .flatten()
        {
            let _ = fs::remove_file(gone);
        }
        self.pending_draft = None;
        // Nothing is out there now, so this session writes the next one, and
        // writes it under the canonical name again.
        self.owns_swap = true;
    }

    /// The recovered draft waiting for this buffer, read when it was opened.
    pub fn recovered_draft(&self) -> Option<&str> {
        self.pending_draft.as_deref()
    }

    /// **那一份草稿是什麼時候的，檔是什麼時候存的**。
    ///
    /// 別人那一份是**不看時間**就端出來的（故意的，`read_draft` 的 `someone_elses`：
    /// 没人救過的活不該漏掉），所以開檔那一問不能一律說「比文件新」——一份兩小時前
    /// 的草稿也會被說成新的，人照那句話按 `y` 就是用舊字換掉正文。兩個時間都說出來，
    /// 新舊由讀者自己看。檔還没存過的時候回 `None`。
    pub fn draft_and_file_times(&self) -> Option<(String, Option<String>)> {
        let at = self.pending_swap.as_ref()?;
        let draft = fs::metadata(at).and_then(|m| m.modified()).ok()?;
        let file = self
            .path
            .as_ref()
            .and_then(|p| fs::metadata(p).and_then(|m| m.modified()).ok())
            .map(crate::clock::when);
        Some((crate::clock::when(draft), file))
    }

    /// Take the draft over: this session's text is what the copy should hold
    /// from now on. Called once the writer has loaded it.
    pub fn adopt_draft(&mut self) {
        // Warning: **別刪還活着的那一個進程的保險**。見
        // [`owner_still_running`]：A 打了字没存、B 開同一個檔按下恢復，A 那一份
        // 草稿就從盤上没了，而 A 只要不再敲鍵就不會重寫——那段字一份都不剩。
        // 撿它的文字是對的，刪它不是。
        // Warning: **收下了就把那一份刪掉**。按 pid 分了家，自己永遠寫自己那個名字，
        // 蓋不到它；不刪的話那一份會一直被當成「還没人撿的草稿」，每次開檔都再問一
        // 遍。自己這一份照舊留着——它是現在的保險。
        if let Some(theirs) = self.pending_swap.take() {
            if !owner_still_running(&theirs) {
                let _ = fs::remove_file(theirs);
            }
        }
        self.pending_draft = None;
        self.owns_swap = true;
    }

    /// Save the buffer to its bound file.
    ///
    /// The write is atomic: the contents are written to a temporary file in the
    /// same directory and then renamed over the target, so a crash mid-write
    /// cannot leave a half-written document. Clears the modified flag on success.
    /// Returns [`io::ErrorKind::NotFound`] if the buffer has no bound path.
    pub fn save(&mut self, finish: bool) -> io::Result<()> {
        self.save_forcing(false, finish)
    }

    /// The same, and `force` writes over a file that has changed since it was
    /// read (`:w!`).
    ///
    /// **The one silent way to lose a day's work.** A file open in yumete and
    /// changed underneath it — by git, by a sync folder, by `:!sed -i`, by the
    /// same file open in another editor — must not be written over without a
    /// word, the other version simply gone. So the file is stamped when
    /// it is read and when it is written, and a stamp that no longer matches
    /// stops the save and says so. `:e!` is how you take the other version;
    /// `:w!` is how you keep yours.
    /// `finish` ＝ 缺的那個行尾補不補（`[editor] insert_final_newline`）。
    pub fn save_forcing(&mut self, force: bool, finish: bool) -> io::Result<()> {
        // Warning: **鎖住的那一份，連寫都不寫**。只鎖繩子——`insert`/`remove`/
        // `replace`/`undo`/`redo` 五支都攔着——而存檔這一支不問的話，三種後果，
        // 都實測過：
        //
        // ① `--readonly` 開着、一個字没改，`:w` 照樣把檔重寫一遍（inode 都換了）
        //    ——而重寫那一下順手 `clear_swap()`，**把別人的救命稿刪了**。
        // ② 先改、再 `:readonly` (on)、再 `:w`：改動照樣落盤。面板那一句
        //    `readonly.on-with-unsaved` 明說「還有没存的改動」，然後放它過去。
        // ③ `--help` 上寫着「Open locked: nothing this run opens can be typed
        //    into」，而那只對內存成立。
        //
        // `force`（`:w!`）不開這道鎖：那個驚嘆號說的是「外面改過了，用我的」，
        // 和「這一份鎖着」是兩件事。解鎖的話屏幕上一直寫着——`:readonly` (off)。
        if self.readonly {
            return Err(io::Error::other(say!("readonly.refused")));
        }
        let path = self
            .path
            .clone()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "buffer has no file name"))?;
        if !force && self.changed_underneath() {
            return Err(io::Error::other(say!("buffer.changed-outside")));
        }
        Buffer::room_for(&path, force)?;
        self.write_atomically(&path, finish)?;
        self.on_disk = self.encoding;
        self.seen = stamp_of(&path);
        let tail = tail_for(&self.rope, self.ending, finish);
        let written = digest_of_written(&self.rope, tail);
        self.read_as = Some(written);
        self.beyond_the_file = false;
        let wrote_over = self.pristine.digest;
        // The tail is a function of the text and the ending, both in the
        // fingerprint, so the text alone is what to remember; when nothing is
        // added the digest is the one just taken.
        self.take_pristine(tail.is_empty().then_some(written));
        self.saves += 1;
        // The states ahead on the redo stack come after the saved one on the
        // line, whenever their steps were first taken.
        for step in &mut self.history.redo {
            step.saves = self.saves;
        }
        self.version_due = Some((self.rope.clone(), wrote_over));
        // The document *is* the recovery copy now — but only ours goes; a draft
        // the writer has not looked at yet still holds text this file does not.
        self.clear_swap();
        Ok(())
    }

    /// Bind the buffer to `path` and save it (the `:w <path>` / save-as case).
    ///
    /// The rebinding is undone if the save fails: a buffer pointing at a path
    /// that could not be written is one whose every later save and every later
    /// recovery write fails too, silently, while the only copy of the text is
    /// in memory.
    pub fn save_as<P: Into<PathBuf>>(
        &mut self,
        path: P,
        force: bool,
        finish: bool,
    ) -> io::Result<()> {
        // `old_path` 只為了失敗時放回去；舊名字那一份救命稿不必在這裏管——
        // `save_forcing` 末尾的 `clear_swap` 拿的是 `wrote_at`，而那時它指的
        // 正是舊名字底下自己寫的那一份（按 pid 分家）。
        let old_path = self.path.clone();
        let old_owns = self.owns_swap;
        let old_seen = self.seen.take();
        let old_read_as = self.read_as.take();
        let target: PathBuf = path.into();
        // **Room first, then the overwrite question.** A folder is not a file
        // that `:w!` will write over, and saying it was sent the writer to a
        // bang that could never work. The two never both apply: a target that
        // exists has a parent that exists, so `room_for` passes it straight
        // through unless the target *is* the folder.
        if let Err(why) = Buffer::room_for(&target, force) {
            self.seen = old_seen;
            self.read_as = old_read_as;
            return Err(why);
        }
        // Writing over a file that is already there is a decision, not a
        // typo's consequence: `:w other.md` must not replace it without a word.
        if !force && target.exists() {
            self.seen = old_seen;
            self.read_as = old_read_as;
            return Err(io::Error::other(say!("buffer.file-already-exists")));
        }
        self.path = Some(target);
        // A new name, so no copy of ours is out there under it yet — and no
        // stamp either: the stamps described the *old* file, and leaving them
        // made every save-as look like a file that had changed underneath.
        self.owns_swap = false;
        match self.save_forcing(true, finish) {
            Ok(()) => {
                // A guess gives way to a name that says: a scratch saved as
                // `草稿.typ` is Typst from now on.
                let named = self.path.as_deref().and_then(|p| p.file_name());
                let said = named.and_then(|n| crate::syntax::from_extension(&n.to_string_lossy()));
                if let Some(syntax) = said.filter(|_| self.syntax_guessed && !self.syntax_by_hand) {
                    self.syntax = syntax;
                    self.syntax_guessed = false;
                }
                Ok(())
            }
            Err(err) => {
                self.path = old_path;
                self.owns_swap = old_owns;
                self.seen = old_seen;
                self.read_as = old_read_as;
                Err(err)
            }
        }
    }

    /// **The file was renamed on disk, and the buffer goes with it**
    /// (`:file-rename`). The text, its undo history and whether it is
    /// modified stay exactly as they were: a rename moves the file, it does
    /// not save it.
    ///
    /// The stamps are taken again from the new name — a rename keeps the
    /// file's time, a copy across file systems does not, and a stale stamp
    /// would make the next `:w` ask about a change nobody made.
    ///
    /// **This session's recovery copy follows**: written afresh under the
    /// new name first, and the one under the old name removed only once that
    /// worked, so there is no moment without one. A draft another session
    /// left beside the old name is not this buffer's to move.
    pub fn moved_to(&mut self, path: PathBuf) {
        self.seen = stamp_of(&path);
        self.path = Some(path);
        let named = self.path.as_deref().and_then(|p| p.file_name());
        let said = named.and_then(|n| crate::syntax::from_extension(&n.to_string_lossy()));
        if let Some(syntax) = said.filter(|_| !self.syntax_by_hand) {
            self.syntax = syntax;
            self.syntax_guessed = false;
        }
        let Some(old_copy) = self.wrote_at.take() else {
            return;
        };
        match self.write_swap() {
            Ok(()) if self.wrote_at.as_ref() != Some(&old_copy) => {
                let _ = fs::remove_file(&old_copy);
            }
            Ok(()) => {}
            Err(_) => self.wrote_at = Some(old_copy),
        }
    }

    /// Write this buffer's text to another file, **staying bound to its own**.
    ///
    /// This is what `:w <path>` has always claimed to do and did not: it called
    /// [`Buffer::save_as`], which rebinds, so a writer who took a copy of a
    /// chapter found every later `:w` going to the copy while the chapter sat
    /// frozen at the version before it. Rebinding is `:write-as`, which says so.
    ///
    /// The buffer's own state — its path, its stamps, its recovery copy, and
    /// whether it is modified — is untouched, because none of it is about this
    /// file. Exactly as in vi.
    /// Warning: **鎖住的時候一份都不許寫出去**，同 `:export!`（`files.rs`）：不擋的話，
    /// `--readonly` 開着的時候 `:w! 別的檔` 照樣把內容寫出去，蓋掉一個毫不相干的檔。鎖說的是「這一輪
    /// 不寫盤」，不是「這一輪不改這一個檔」。
    pub fn write_copy(&self, path: &Path, force: bool, finish: bool) -> io::Result<()> {
        if self.readonly {
            return Err(io::Error::other(say!("readonly.refused")));
        }
        Buffer::room_for(path, force)?;
        if !force && path.exists() {
            return Err(io::Error::other(say!("buffer.file-already-exists")));
        }
        self.write_atomically(path, finish)
    }

    /// [`Self::write_copy`] for a copy that the buffer's encoding cannot hold:
    /// in UTF-8, or with `&#NNNN;` for what it cannot. The
    /// buffer is left as it is.
    pub fn write_copy_spilling(
        &self,
        path: &Path,
        force: bool,
        finish: bool,
        references: bool,
    ) -> io::Result<()> {
        if self.readonly {
            return Err(io::Error::other(say!("readonly.refused")));
        }
        Buffer::room_for(path, force)?;
        if !force && path.exists() {
            return Err(io::Error::other(say!("buffer.file-already-exists")));
        }
        if !references {
            return self.write_body(path, None, false, finish);
        }
        let mut text = self.rope.to_string();
        text.push_str(tail_for(&self.rope, self.ending, finish));
        let bytes = crate::encoding::encode(
            self.encoding,
            &crate::encoding::with_references(self.encoding, &text),
        );
        write_bytes_atomically_like(path, None, self.copies_dir.as_deref(), |file| {
            file.write_all(&bytes)
        })
    }

    /// **父目錄不在就不寫**，`force`（`:w!`）＝ 把它建出來。
    ///
    /// 一路落到 `File::create` 上的話，在一個没有 `.yumete/` 的項目裏
    /// `ye .yumete/config.toml` 再 `:w`，狀態欄回的是一句光禿禿的
    /// `No such file or directory (os error 2)`——哪個檔、哪一級不在、怎麼辦，
    /// 三件事一件都没說。
    ///
    /// 兩家參考都是「拒絕」：helix 的話連出路一起說（`document.rs`：「can't save
    /// file, parent directory does not exist (use :w! to create it)」），vim 至少
    /// 把檔名說出來（`E212`）。這裏照 helix——`:w!` 本來就是「照我說的辦」。
    ///
    /// Warning: **救命稿那條路不走這一支。** 它的父目錄就是文檔自己的目錄，本來
    /// 就在；而一份草稿不該有權力替人建目錄。
    ///
    /// Warning: **A folder is not a target, with or without the bang.** `:w 某目錄`
    /// must not answer 「那個文件已經存在——`:w!` 才蓋掉它」 (a folder called a
    /// file, and a bang that could never work), nor `:w! 某目錄` drop the raw
    /// `Is a directory (os error 21)` into a Chinese status bar. Helix
    /// 25.07.1 says that OS error for both (measured); the refusal here is the
    /// same refusal, in this editor's own words.
    fn room_for(path: &Path, force: bool) -> io::Result<()> {
        if path.is_dir() {
            return Err(io::Error::other(say!("buffer.target-is-a-folder")));
        }
        let Some(parent) = path.parent().filter(|one| !one.as_os_str().is_empty()) else {
            return Ok(());
        };
        if parent.is_dir() {
            return Ok(());
        }
        match force {
            true => fs::create_dir_all(parent),
            // Warning: **說的是他打的那個路徑，不是絕對路徑。** 狀態欄那一行很貴
            // ——整條 `/private/tmp/claude-501/…/proj/.yumete` 把後半句
            // 「使用 :w! …」整個擠出了屏幕，而那半句纔是出路。同語言服務器那一
            // 條的理由（`server.rs`：「不寫目錄——狀態欄那一行很貴」）。
            false => {
                let shown = std::env::current_dir()
                    .ok()
                    .and_then(|here| parent.strip_prefix(here).ok())
                    .unwrap_or(parent);
                Err(io::Error::other(say!(
                    "buffer.no-such-path",
                    shown.display()
                )))
            }
        }
    }

    /// Write the rope to `path` atomically via a temporary file + rename.
    fn write_atomically(&self, path: &Path, finish: bool) -> io::Result<()> {
        self.write_atomically_like(path, None, finish)
    }

    /// The same, but taking its permissions from `like` when `path` itself has
    /// none to take.
    ///
    /// Warning: **This is what keeps a 0600 manuscript's recovery copy at 0600.**
    /// `write_bytes_atomically` copies the permissions of the file it is
    /// replacing — right for `:w`, useless for a swap, which does not exist
    /// the first time it is written and so takes the umask: 0644. Every
    /// keystroke since the last save then sits in a world-readable
    /// `.日記.md.yumete` beside a diary the writer chmod'd shut.
    fn write_atomically_like(
        &self,
        path: &Path,
        like: Option<&Path>,
        finish: bool,
    ) -> io::Result<()> {
        if self.encoding != crate::encoding::UTF_8 {
            return self.write_legacy(path, like, finish);
        }
        self.write_body(path, like, self.marked, finish)
    }

    /// **The file in the encoding it came in**. Every character
    /// is checked before anything touches the disk: one the encoding cannot
    /// hold stops the save, and the error carries where it is
    /// ([`crate::encoding::Unencodable`]) for the front end to ask what to do.
    fn write_legacy(&self, path: &Path, like: Option<&Path>, finish: bool) -> io::Result<()> {
        let mut text = self.rope.to_string();
        text.push_str(tail_for(&self.rope, self.ending, finish));
        if let Some(found) = crate::encoding::unencodable(self.encoding, &text) {
            return Err(io::Error::other(found));
        }
        let bytes = crate::encoding::encode(self.encoding, &text);
        write_bytes_atomically_like(path, like, self.copies_dir.as_deref(), |file| {
            file.write_all(&bytes)
        })
    }

    /// The write itself. `mark` says whether the BOM the file arrived with goes
    /// back on — true for the document, **false for a recovery copy**.
    ///
    /// Warning: The copy mirrors the *rope*, and the rope has no BOM: `open` strips
    /// it and remembers it in `marked`. A copy that carried one was a copy that
    /// could never equal the document, so `read_draft` offered a stale draft
    /// for every BOM file forever — and `:recover`, which pushes the copy's
    /// bytes straight into the buffer, made `\u{feff}` the first character of
    /// the manuscript. The next `:w` then wrote a second BOM in front of it.
    /// `finish` ＝ 缺的那個行尾補不補（`[editor] insert_final_newline`）。
    ///
    /// Warning: **救命稿永遠 `false`**：那一份是繩子的一張照片，`read_draft` 拿它和繩
    /// 子逐字比（`rope == &draft[..]`）——補一個換行進去，它就永遠不等於繩子，於是每
    /// 開一次檔都提一份根本沒有改動的「搶救稿」。
    fn write_body(
        &self,
        path: &Path,
        like: Option<&Path>,
        mark: bool,
        finish: bool,
    ) -> io::Result<()> {
        write_bytes_atomically_like(path, like, self.copies_dir.as_deref(), |file| {
            // **The mark the file arrived with goes back on** (#310). Three
            // bytes, and for prose nobody would miss them — but a `.csv` is
            // read by somebody else's program, and Excel takes their absence
            // to mean the file is not UTF-8, which turns 田中 into mojibake in
            // a file the writer never touched. Opening a file and saving it is
            // not an edit, and it should not be one on disk either.
            if mark {
                file.write_all(BOM.as_bytes())?;
            }
            for chunk in self.rope.chunks() {
                file.write_all(chunk.as_bytes())?;
            }
            // **一存就以行尾結尾**（照 vim）。
            //
            // vim 的模型是「每一行都以行尾結束」，而它**只有 `:set binary` 時**纔保住
            // 「原檔沒有末尾換行」這件事（`:h 'endofline'`：「When writing a file and
            // this option is off **and the 'binary' option is on**, no <EOL> will be
            // written」）。實測 nvim：`printf foo > a.txt` 之後開了就 `:wq`，一個字沒
            // 改，出來的是 `foo\n`。
            //
            // 補的是**這個檔自己的行尾**，和 vim 一樣：dos 檔補 `\r\n`、unix 檔補
            // `\n`（見 [`Buffer::ending`]）。
            //
            // Warning: **空的不補。** nvim 也不補：0 位元組的檔開了再存還是 0 位元組，
            // 盤上沒有的檔 `:wq` 建出來也是 0 位元組。一個只有行尾的檔和一個空檔是兩
            // 件事。
            //
            // 老檔案也一樣：按下 `:w` 就預期文檔會變，只要檔不是空的，`:w` 都會加行尾。
            // §309 的「逐位元組往返」因此只管 CRLF 與混行尾兩條。
            let tail = tail_for(&self.rope, self.ending, finish);
            if !tail.is_empty() {
                file.write_all(tail.as_bytes())?;
            }
            Ok(())
        })
    }

    /// This buffer's own settings ([`Local`]).
    pub fn local(&self) -> &Local {
        &self.local
    }

    /// What its own indentation says ([`Guessed`]).
    pub fn guessed(&self) -> Guessed {
        self.guessed
    }

    /// What was typed for it by hand ([`Typed`]).
    pub fn typed_mut(&mut self) -> &mut Typed {
        &mut self.typed
    }

    pub fn guessed_mut(&mut self) -> &mut Guessed {
        &mut self.guessed
    }

    pub fn local_mut(&mut self) -> &mut Local {
        &mut self.local
    }

    /// What the `.editorconfig` files over it said when last read.
    pub fn editorconfig(&self) -> &crate::editorconfig::Said {
        &self.editorconfig
    }

    pub fn editorconfig_mut(&mut self) -> &mut crate::editorconfig::Said {
        &mut self.editorconfig
    }

    /// **Take what the `.editorconfig` files say**, in place of what they
    /// said before. The line ending and the charset are a new file's only:
    /// a file with text in it keeps the bytes it was read in, and is never
    /// converted on its way back.
    ///
    /// **A charset is the next save's, not the disk's**: an empty file on
    /// disk was read in the encoding it was opened in, and the check for a
    /// change made outside reads it again in that one until the save.
    ///
    /// What was typed by hand ([`Typed`]) stays over what they say.
    pub fn take_editorconfig(&mut self, mut said: crate::editorconfig::Said) {
        if self.typed.indent_width {
            said.indent_width = None;
        }
        if self.typed.tab_spaces {
            said.tab_spaces = None;
        }
        let fresh = self.rope.len_bytes() == 0 && !self.is_modified();
        if fresh && (said.ending.is_some() || said.charset.is_some()) {
            if let Some(ending) = said.ending {
                self.ending = ending;
            }
            if let Some((encoding, marked)) = said.charset {
                self.encoding = encoding;
                self.marked = marked;
            }
            // Nothing typed yet, so nothing to save.
            self.take_pristine(None);
        }
        self.editorconfig = said;
    }

    /// The line-count changes since the last call, oldest first (see
    /// `line_edits`).
    pub fn take_line_edits(&mut self) -> Vec<(usize, usize, usize, bool)> {
        std::mem::take(&mut self.line_edits)
    }

    /// The line ending this file is written with (#309).
    ///
    /// What the editor uses when it adds a line of its own, so that one `o` in
    /// a CRLF manuscript does not leave it with two kinds of line in it. What
    /// was already in the file is never rewritten: the rope holds the bytes
    /// that were read, mixed endings and all, and that is what makes reading
    /// and writing a file back an exact round trip.
    /// **The one line ending every break here has**, or `None` when it has
    /// both, as vim reads a file: `dos` when every line ends in CRLF, else
    /// `unix`, the carriage returns then part of the lines. A text with no
    /// break counts as LF.
    pub fn uniform_ending(&self) -> Option<&'static str> {
        if let Some((revision, answer)) = self.uniform_at.get() {
            if revision == self.revision {
                return answer;
            }
        }
        let (mut crlf, mut lf, mut last) = (false, false, 0u8);
        for chunk in self.rope.chunks() {
            for &b in chunk.as_bytes() {
                if b == b'\n' {
                    match last == b'\r' {
                        true => crlf = true,
                        false => lf = true,
                    }
                }
                last = b;
            }
        }
        let answer = match (crlf, lf) {
            (true, true) => None,
            (true, false) => Some("\r\n"),
            (false, _) => Some("\n"),
        };
        self.uniform_at.set(Some((self.revision, answer)));
        answer
    }

    /// **這個檔是帶 BOM 來的嗎** —— `:export` 問它。
    ///
    /// 散文裏那三個字節没人在意，`.csv` 裏它是下一個程序判定 UTF-8 的依據。
    pub fn marked(&self) -> bool {
        self.marked
    }

    pub fn ending(&self) -> &'static str {
        self.ending
    }

    /// The version `:history` opened last for this file.
    pub fn history_seen(&self) -> Option<&crate::versions::Seen> {
        self.history_seen.as_ref()
    }

    pub fn set_history_seen(&mut self, seen: crate::versions::Seen) {
        self.history_seen = Some(seen);
    }

    /// The encoding this file is written back in.
    pub fn encoding(&self) -> &'static crate::encoding::Encoding {
        self.encoding
    }

    /// The encoding the file on disk is in, which `:encoding` does not
    /// change until the next save: what its other copies (the change bar's
    /// committed one, `:diff`'s) are read in.
    pub fn encoding_on_disk(&self) -> &'static crate::encoding::Encoding {
        self.on_disk
    }

    /// Write it back in `encoding` from the next save on (`:encoding big5`,
    /// helix's command, vim's `:set fenc`). The text stays as it is; the
    /// bytes a save writes do not, so the buffer is modified until it is
    /// saved or the encoding goes back (see `Fingerprint`).
    pub fn set_encoding(&mut self, encoding: &'static crate::encoding::Encoding) {
        self.encoding = encoding;
    }

    /// A short, human-readable name for status lines: the file name, or
    /// `[scratch]` for an unnamed buffer.
    pub fn display_name(&self) -> String {
        if let Some(label) = &self.label {
            return label.clone();
        }
        match &self.path {
            Some(p) => p
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| p.to_string_lossy().into_owned()),
            None => "[scratch]".to_string(),
        }
    }

    /// **Each buffer's name, told apart from the others' it is listed with**:
    /// [`Self::display_name`], and where two files share a name, the
    /// shortest tail of each path that no other of them ends in —
    /// `ch01/index.md` beside `ch02/index.md`, `a/x/index.md` beside
    /// `b/x/index.md` — as VS Code and Sublime Text name their tabs.
    ///
    /// Only for a list read side by side (the tab bar, `Space b`, the
    /// buffers sidebar): one name on its own, as on the status line, has
    /// nothing to be told apart from. A buffer with a label of its own, or
    /// with no file, keeps its name.
    pub fn names_told_apart(buffers: &[&Buffer]) -> Vec<String> {
        // Each file's path from its name upward, for the tails to be compared.
        let tails: Vec<Option<Vec<&std::ffi::OsStr>>> = buffers
            .iter()
            .map(|b| match (&b.label, &b.path) {
                (None, Some(path)) => {
                    Some(path.components().rev().map(|c| c.as_os_str()).collect())
                }
                _ => None,
            })
            .collect();
        let names: Vec<String> = buffers.iter().map(|b| b.display_name()).collect();
        (0..buffers.len())
            .map(|i| {
                let Some(mine) = &tails[i] else {
                    return names[i].clone();
                };
                let rivals: Vec<&Vec<&std::ffi::OsStr>> = (0..buffers.len())
                    .filter(|&j| j != i && names[j] == names[i])
                    .filter_map(|j| tails[j].as_ref())
                    .filter(|theirs| *theirs != mine)
                    .collect();
                if rivals.is_empty() {
                    return names[i].clone();
                }
                // A path that is all tail of another's is shown whole.
                let keep = (2..=mine.len())
                    .find(|&k| rivals.iter().all(|theirs| theirs.get(..k) != mine.get(..k)))
                    .unwrap_or(mine.len());
                mine[..keep]
                    .iter()
                    .rev()
                    .collect::<PathBuf>()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }

    /// Read-only access to the underlying rope, for the editing layers to come.
    pub fn rope(&self) -> &Rope {
        &self.rope
    }

    // ---- Undo / redo (Feature #11) ----------------------------------------

    /// Record the current contents as an undo point, with the cursor to return
    /// to, and drop anything that was undone.
    ///
    /// `ropey` clones are shallow (reference-counted nodes), so snapshotting the
    /// whole document per undo group is inexpensive.
    pub fn snapshot(&mut self, cursor: usize) {
        self.snapshot_with(cursor, None);
    }

    /// [`Self::snapshot`], keeping every selection to come back to.
    pub fn snapshot_with(
        &mut self,
        cursor: usize,
        selections: Option<crate::selection::Selections>,
    ) {
        // Inside a group the first announcement is the only one: everything
        // after it is the same command still running.
        if self.history.grouping {
            return;
        }
        // Cheap to hold: a ropey clone shares its structure, so an announced
        // point that is never earned costs a pointer.
        self.history.pending = Some(EditSnapshot {
            rope: self.rope.clone(),
            folds: self.folds.clone(),
            cursor,
            selections,
            far: None,
            at: SystemTime::now(),
            saves: self.saves,
            visual: self.visual_now(),
            marks: self.marks_now(),
            lands: None,
            light: false,
        });
    }

    /// [`Self::snapshot_with`], as a light point (`EditSnapshot::light`).
    pub fn snapshot_light(
        &mut self,
        cursor: usize,
        selections: Option<crate::selection::Selections>,
    ) {
        self.snapshot_with(cursor, selections);
        if let Some(point) = self.history.pending.as_mut() {
            point.light = true;
        }
    }

    /// Whether the step an undo just took went back to a light point, so
    /// `u` has not yet reached where the typing began.
    pub fn undid_a_light_point(&self) -> bool {
        self.history.redo.last().is_some_and(|point| point.light)
    }

    /// Whether the next redo goes on to a light point, which `C-r` passes
    /// over after the step before it.
    pub fn redo_is_light(&self) -> bool {
        self.history.redo.last().is_some_and(|point| point.light)
    }

    /// Say where vim's `u` and `C-r` come back to for the announced point,
    /// as a line and a byte column (`EditSnapshot::lands`).
    pub fn land_pending_at(&mut self, lands: (usize, usize)) {
        if let Some(point) = self.history.pending.as_mut() {
            point.lands = Some(lands);
        }
    }

    /// Where vim's next `u` comes back to, as a line and a byte column,
    /// when the change kept one (`EditSnapshot::lands`).
    pub fn undo_lands(&self) -> Option<(usize, usize)> {
        self.history.undo.last().and_then(|point| point.lands)
    }

    /// The same for the next redo.
    pub fn redo_lands(&self) -> Option<(usize, usize)> {
        self.history.redo.last().and_then(|point| point.lands)
    }

    /// Say where the change on top of the undo stack left the cursors, for a
    /// redo to come back to. Does nothing after an undo or a redo.
    pub fn settle_after(&mut self, cursor: usize, selections: crate::selection::Selections) {
        if !self.history.fresh {
            return;
        }
        if let Some(top) = self.history.undo.last_mut() {
            top.far = Some((cursor, Some(selections)));
        }
    }

    /// **Say where the change really begins**, before anything was typed:
    /// `A` announces its undo point and then moves to the line's
    /// end, and helix's `u` comes back to that end, where the typing began —
    /// so the announced point takes the selections as they stand now. Does
    /// nothing once the point is earned, or when none is announced.
    pub fn retarget_pending(&mut self, cursor: usize, selections: crate::selection::Selections) {
        if let Some(point) = self.history.pending.as_mut() {
            point.cursor = cursor;
            point.selections = Some(selections);
            point.lands = None;
        }
    }

    /// [`Self::retarget_pending`] for the one cursor vim's `u` comes back
    /// to, the selections kept as they were announced.
    pub fn retarget_pending_cursor(&mut self, cursor: usize) {
        if let Some(point) = self.history.pending.as_mut() {
            point.cursor = cursor;
            point.lands = None;
        }
    }

    /// Where the change the next redo makes began: the cursor its undo
    /// point kept, for vim's rule of where a redo lands.
    pub fn redo_began_at(&self) -> Option<usize> {
        self.history
            .redo
            .last()
            .and_then(|next| next.far.as_ref().map(|far| far.0))
    }

    /// Stop announcing undo points until [`Self::end_undo_group`], and say what
    /// the setting was — a group opened inside a group is still one group.
    /// **撤銷棧上現在有幾個點**。
    ///
    /// `R` 動一個檔的時候記下這個數，撤回的時候比一次：對不上就是這個檔**後來又
    /// 改過**，那一步撤銷不再是那次替換，而是讀者自己寫的東西。IntelliJ 攔的是同
    /// 一件事（「The following files affected by this action have been already
    /// changed」）。
    ///
    /// Warning: **數的是**掙到的**那些**，不是報過的。一個報了而正文没動的點不在這條
    /// 棧上（見 `History::pending`），所以「按了一個鍵而什麼都没改」不算改過。
    pub fn undo_depth(&self) -> usize {
        self.history.undo.len()
    }

    pub fn begin_undo_group(&mut self) -> bool {
        std::mem::replace(&mut self.history.grouping, true)
    }

    /// Put back what [`Self::begin_undo_group`] answered.
    pub fn end_undo_group(&mut self, was: bool) {
        self.history.grouping = was;
    }

    /// Drop the steps `redo` would take: after a change was taken back
    /// because it was wrong, redoing it must not bring it back.
    pub fn forget_redo(&mut self) {
        self.history.redo.clear();
    }

    /// Turn an announced undo point into a real one, now that the text has
    /// moved. Called from the two places that move it.
    fn earn_snapshot(&mut self) {
        self.history.fresh = true;
        if let Some(mut point) = self.history.pending.take() {
            // Stamped when it is earned: that is when the change happens.
            point.at = SystemTime::now();
            point.saves = self.saves;
            self.history.undo.push(point);
            self.history.redo.clear();
        }
    }

    /// Step back one undo point, returning the cursor position it was taken at,
    /// or `None` when there is nothing left to undo.
    pub fn undo(&mut self, cursor: usize) -> Option<usize> {
        self.undo_with(cursor, None).map(|(at, _)| at)
    }

    /// [`Self::undo`], handing back every selection that point kept.
    pub fn undo_with(
        &mut self,
        cursor: usize,
        selections: Option<crate::selection::Selections>,
    ) -> Option<(usize, Option<crate::selection::Selections>)> {
        // Read-only means the text does not move, and going *back* is still
        // moving it (Feature #213). The editor refuses first, with a reason.
        if self.readonly {
            return None;
        }
        // A point nobody earned is not a place to go back to.
        self.history.pending = None;
        let prev = self.history.undo.pop()?;
        self.history.fresh = false;
        // The redo goes back to where the change left the cursors, when that
        // was said; the cursor alone stays this one, for vim's rule.
        let selections = match &prev.far {
            Some((_, Some(after))) => Some(after.clone()),
            _ => selections,
        };
        self.history.redo.push(EditSnapshot {
            far: Some((prev.cursor, prev.selections.clone())),
            at: prev.at,
            saves: prev.saves,
            lands: prev.lands,
            light: prev.light,
            ..self.here(cursor, selections)
        });
        self.revision += 1;
        self.edit = None;
        self.journal = None;
        let before = std::mem::replace(&mut self.rope, prev.rope);
        self.note_lines_changed(&before);
        self.mark_lines_stepped(&before);
        self.restore_folds(&prev.folds, &before);
        if prev.visual.is_some() {
            self.last_selection = prev.visual;
        }
        self.named_marks.extend(prev.marks);
        Some((prev.cursor.min(self.rope.len_chars()), prev.selections))
    }

    /// Step forward one undo point, returning the cursor position to restore.
    pub fn redo(&mut self, cursor: usize) -> Option<usize> {
        self.redo_with(cursor, None).map(|(at, _)| at)
    }

    /// [`Self::redo`], handing back every selection that point kept.
    pub fn redo_with(
        &mut self,
        cursor: usize,
        selections: Option<crate::selection::Selections>,
    ) -> Option<(usize, Option<crate::selection::Selections>)> {
        if self.readonly {
            return None;
        }
        let next = self.history.redo.pop()?;
        self.history.fresh = false;
        // The undo after this goes back to where the cursors were before the
        // change, as the first undo did.
        let back = match next.far.clone() {
            Some(before) => before,
            None => (cursor, selections),
        };
        self.history.undo.push(EditSnapshot {
            far: Some((next.cursor, next.selections.clone())),
            at: next.at,
            saves: next.saves,
            lands: next.lands,
            light: next.light,
            ..self.here(back.0, back.1)
        });
        self.revision += 1;
        self.edit = None;
        self.journal = None;
        let before = std::mem::replace(&mut self.rope, next.rope);
        self.note_lines_changed(&before);
        self.mark_lines_stepped(&before);
        self.restore_folds(&next.folds, &before);
        if next.visual.is_some() {
            self.last_selection = next.visual;
        }
        self.named_marks.extend(next.marks);
        Some((next.cursor.min(self.rope.len_chars()), next.selections))
    }

    /// The buffer as it stands, as a snapshot.
    fn here(
        &self,
        cursor: usize,
        selections: Option<crate::selection::Selections>,
    ) -> EditSnapshot {
        EditSnapshot {
            rope: self.rope.clone(),
            folds: self.folds.clone(),
            cursor,
            selections,
            far: None,
            at: SystemTime::now(),
            saves: self.saves,
            visual: self.visual_now(),
            marks: self.marks_now(),
            lands: None,
            light: false,
        }
    }

    /// The marks an undo point keeps: those that go with their line, as
    /// vim's undo keeps its lowercase marks.
    fn marks_now(&self) -> std::collections::BTreeMap<char, NamedMark> {
        self.named_marks
            .iter()
            .filter(|(_, mark)| mark.goes_with_line)
            .map(|(&name, &mark)| (name, mark))
            .collect()
    }

    /// The Visual selection as an undo point keeps it: the one a running
    /// key holds, or the last one.
    fn visual_now(&self) -> Option<LastSelection> {
        self.held_selections.last().copied().or(self.last_selection)
    }

    /// **Every state on the undo line, oldest first, and which one the
    /// buffer is in** — `:history`'s unsaved block. The line is straight: a
    /// new edit drops what was undone, so this is the whole of it.
    ///
    /// Cheap: a rope clone shares its structure.
    pub fn undo_line(&self) -> (Vec<UndoState>, usize) {
        let undo = &self.history.undo;
        let redo = &self.history.redo;
        let ropes = undo
            .iter()
            .map(|u| &u.rope)
            .chain([&self.rope])
            .chain(redo.iter().rev().map(|r| &r.rope));
        // A state's time and count are on the step into it: the undo point
        // below it, or the redo point that holds it.
        let steps = undo
            .iter()
            .map(|u| (u.at, u.saves))
            .chain(redo.iter().rev().map(|r| (r.at, r.saves)));
        let starts = std::iter::once(None).chain(steps.map(Some));
        let line = ropes
            .zip(starts)
            .map(|(rope, start)| UndoState {
                rope: rope.clone(),
                at: start.map(|(at, _)| at),
                saves: start.map_or(0, |(_, saves)| saves),
            })
            .collect();
        (line, undo.len())
    }

    /// **Say when each state on the undo line began**, oldest first from the
    /// second state: `:history` groups them by minute, and a test cannot wait
    /// a minute.
    #[cfg(test)]
    pub(crate) fn stamp_undo_line(&mut self, times: &[SystemTime]) {
        let history = &mut self.history;
        let steps = history.undo.iter_mut().chain(history.redo.iter_mut().rev());
        for (step, at) in steps.zip(times) {
            step.at = *at;
        }
    }

    /// Whether `rope` is the text last read or saved — what a save of it
    /// would leave the buffer: clean. The length answers most of them
    /// without hashing.
    pub fn is_the_file(&self, rope: &Rope) -> bool {
        !self.beyond_the_file
            && rope.len_bytes() == self.pristine.bytes
            && digest_of(rope) == self.pristine.digest
    }

    /// **How many steps back (negative) or forward reach the state nearest
    /// `span` before or after this one** — helix's `jump_duration_backward` /
    /// `_forward` over a history that is a line. A state's time
    /// is when the change that made it was made. The oldest state has none:
    /// a target before the first change goes all the way back to it.
    pub fn steps_for_span(&self, span: std::time::Duration, back: bool) -> isize {
        let undo = &self.history.undo;
        let redo = &self.history.redo;
        let k = undo.len();
        let last = k + redo.len();
        // The times of states 1 ..= last, oldest first.
        let times: Vec<SystemTime> = undo
            .iter()
            .map(|u| u.at)
            .chain(redo.iter().rev().map(|r| r.at))
            .collect();
        let Some(&first) = times.first() else {
            return 0;
        };
        let now = match k {
            0 => first,
            k => times[k - 1],
        };
        let target = match back {
            true => now.checked_sub(span),
            false => now.checked_add(span),
        };
        let j = match target {
            None if back => 0,
            None => last,
            Some(t) if t < first => 0,
            Some(t) => match times.binary_search(&t) {
                Ok(n) => n + 1,
                Err(n) if n >= times.len() => last,
                // Between states n and n + 1: the nearer, ties to the later.
                Err(n) => {
                    let before = t.duration_since(times[n - 1]).unwrap_or_default();
                    let after = times[n].duration_since(t).unwrap_or_default();
                    match before < after {
                        true => n,
                        false => n + 1,
                    }
                }
            },
        };
        j as isize - k as isize
    }
}

/// The byte-order mark some Windows editors write at the head of a UTF-8 file.
///
/// Stripped on open and not written back. Kept, it becomes an invisible first
/// character of the first paragraph — `gg` parks the cursor on a character that
/// is not there, and it takes a 縱 slot of its own on the vertical page.
/// **改動表最多記幾條**（`g;`/`g,`）。一百，同 vim 的預設（`:h changelist`）。
const CHANGES: usize = 100;

const BOM: &str = "\u{feff}";

/// Which line ending this text is written with — the one the editor adds when
/// it adds a line (#309).
///
/// **The commonest one wins, and a tie goes to CRLF.** A file is nearly always
/// all of one kind; where it is not, somebody's tool has already mixed them
/// and the question is only which to join. Counted over the whole text rather
/// than off the first line, because a manuscript whose first paragraph came
/// from somewhere else is exactly the case this is for.
fn dominant_ending(rope: &Rope) -> &'static str {
    let mut crlf = 0usize;
    let mut lf = 0usize;
    let mut last = 0u8;
    // Warning: **走塊裏的位元組，別走 `rope.chars()`**。答案逐字相同
    // ——換行和回車都是 ASCII，不會是別的字的一截——而每一個字過一次樹是貴的：量
    // 過，3.91 GB 的檔上 5.34 秒對 0.96 秒。開一個檔走兩趟這種掃描（這一支和
    // `units_in_rope`），佔了 17 秒裏的十秒。
    for chunk in rope.chunks() {
        for &b in chunk.as_bytes() {
            if b == b'\n' {
                match last == b'\r' {
                    true => crlf += 1,
                    false => lf += 1,
                }
            }
            last = b;
        }
    }
    match crlf >= lf && crlf > 0 {
        true => "\r\n",
        false => "\n",
    }
}

/// Read `bytes` as the text of `path`, or say — in words a writer can act on —
/// why it could not be read.
/// Fill `into` as far as the file goes, answering how many bytes that was.
///
/// `Read::read` is allowed to answer short, and the first call on a file very
/// often does — so 「讀三個位元組看看是不是 BOM」 cannot be one `read`.
fn read_up_to(reader: &mut impl io::Read, into: &mut [u8]) -> io::Result<usize> {
    let mut got = 0;
    while got < into.len() {
        match reader.read(&mut into[got..])? {
            0 => break,
            n => got += n,
        }
    }
    Ok(got)
}

/// Manuscripts in this part of the world are often Big5 or GB18030, and
/// "stream did not contain valid UTF-8" tells their author nothing about what
/// to do next.
fn not_utf8(err: io::Error, path: &Path) -> io::Error {
    if err.kind() != io::ErrorKind::InvalidData {
        return err;
    }
    io::Error::new(
        io::ErrorKind::InvalidData,
        say!("encoding.refused", path.display()),
    )
}

/// `bytes` read back in `encoding`: UTF-8 as [`decode`] reads it, any other
/// strictly, as the file was opened.
fn decode_in<'a>(
    bytes: &'a [u8],
    path: &Path,
    encoding: &'static crate::encoding::Encoding,
) -> io::Result<std::borrow::Cow<'a, str>> {
    if encoding == crate::encoding::UTF_8 {
        return decode(bytes, path);
    }
    crate::encoding::decode_strict(encoding, bytes)
        .map(std::borrow::Cow::Owned)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                say!(
                    "encoding.not-in",
                    path.display(),
                    crate::encoding::name(encoding)
                ),
            )
        })
}

fn decode<'a>(bytes: &'a [u8], path: &Path) -> io::Result<std::borrow::Cow<'a, str>> {
    let text = std::str::from_utf8(bytes).map_err(|_| {
        not_utf8(
            io::Error::new(io::ErrorKind::InvalidData, "not utf-8"),
            path,
        )
    })?;
    Ok(match text.strip_prefix(BOM) {
        Some(stripped) => std::borrow::Cow::Borrowed(stripped),
        None => std::borrow::Cow::Borrowed(text),
    })
}

/// **The recovery copy's ending**: its own word, so the
/// ignore line people write first, `*.yumete-swp`, can never take the
/// project's `.yumete/` folder or `.yumete.toml` with it — `*.yumete` did.
/// The changing part comes before it, as Kate's `.file.kate-swp`, so one
/// pattern covers every copy.
pub const DRAFT_ENDING: &str = ".yumete-swp";

/// **The ending of a file being written** — a save's temporary file, a
/// settings write — removed by the write itself and left only by a crash in
/// the middle of one.
pub const TEMP_ENDING: &str = ".yumete-tmp";

/// Where a session writes the recovery copy of `path`: in `dir`, the data
/// directory's `drafts/`, under the file's whole path with every separator
/// written `%` (Neovim's swap names), the session's number after it (#305):
/// `/home/me/ch1.md` → `%home%me%ch1.md.4321.yumete-swp`. The whole path,
/// because two books both have a `ch1.md`.
///
/// With no `dir` — nobody said where the data directory is — beside the file:
/// `.ch1.md.4321.yumete-swp`.
fn draft_path_for(path: &Path, tag: &str, dir: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = dir {
        return Some(dir.join(format!("{}.{tag}{DRAFT_ENDING}", copy_stem(path))));
    }
    let name = path.file_name()?.to_string_lossy();
    let dir = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    Some(dir.join(format!(".{name}.{tag}{DRAFT_ENDING}")))
}

/// **A path as people write it**: Windows answers `canonicalize` with the
/// verbatim form, `\\?\C:\book\ch1.md` or `\\?\UNC\host\share\…`, which is
/// the same file as `C:\book\ch1.md` or `\\host\share\…`. Shown to a
/// reader, or made into a file name (`?` is not allowed in one), it is the
/// plain form. Any other path is as it was.
pub fn plain_spelling(path: &Path) -> String {
    let full = path.to_string_lossy();
    if let Some(share) = full.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{share}");
    }
    full.strip_prefix(r"\\?\").unwrap_or(&full).to_string()
}

/// **A file's whole path as one file name**, separators and the drive's
/// colon written `%`.
///
/// Warning: **a file name has 255 bytes**, and a deep path of 漢字 needs more.
/// A path that does not fit keeps its tail — the file's own name, which is
/// what a reader looking in the directory recognises — behind a hash of the
/// whole path, so two long paths with one tail still get two names. The hash
/// is FNV-1a, spelled out here: the name has to come out the same in every
/// version, which `std`'s hasher does not promise.
fn copy_stem(path: &Path) -> String {
    let stem: String = plain_spelling(path)
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':') {
                '%'
            } else {
                c
            }
        })
        .collect();
    // Room for `.`, the session's number (moved aside, three digits more:
    // see `draft_moved_aside`) and the ending.
    let room = 255 - 1 - 16 - DRAFT_ENDING.len();
    if stem.len() <= room {
        return stem;
    }
    let hash = stem.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)
    });
    let head = format!("{hash:016x}");
    let mut from = stem.len() - (room - head.len());
    while !stem.is_char_boundary(from) {
        from += 1;
    }
    format!("{head}{}", &stem[from..])
}

/// The session's number in a recovery copy of the file called `name`, beside
/// it, in either older spelling: `.ch1.md.4321.yumete-swp`, or
/// `.ch1.md.yumete.4321`. Digits only, so a file the writer keeps beside the
/// chapter is never mistaken for a copy.
fn draft_tag<'a>(file: &'a str, name: &str) -> Option<&'a str> {
    let tag = match file.strip_suffix(DRAFT_ENDING) {
        Some(rest) => rest.strip_prefix(&format!(".{name}."))?,
        None => file.strip_prefix(&format!(".{name}.yumete."))?,
    };
    (!tag.is_empty() && tag.chars().all(|c| c.is_ascii_digit())).then_some(tag)
}

/// The session's number in a copy in the copies directory whose name begins
/// `stem` (see [`copy_stem`]), digits only.
fn copy_tag<'a>(file: &'a str, stem: &str) -> Option<&'a str> {
    let tag = file
        .strip_suffix(DRAFT_ENDING)?
        .strip_prefix(stem)?
        .strip_prefix('.')?;
    (!tag.is_empty() && tag.chars().all(|c| c.is_ascii_digit())).then_some(tag)
}

/// The session's number in any recovery copy's name, of whichever spelling.
fn any_copy_tag(file: &str) -> Option<&str> {
    let tag = match file.strip_suffix(DRAFT_ENDING) {
        Some(base) => base.rsplit('.').next()?,
        None => file.rsplit_once(".yumete.")?.1,
    };
    (!tag.is_empty() && tag.chars().all(|c| c.is_ascii_digit())).then_some(tag)
}

/// A temporary file beside `target` for a write to it: `.ch1.md.4321-<nanos>.yumete-tmp`.
pub fn temp_path_for(target: &Path) -> PathBuf {
    let dir = match target.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tail = format!(".{}-{nanos}{TEMP_ENDING}", std::process::id());
    // The name is only a reader's clue, and a file name has 255 bytes: a
    // long one is cut so the temporary still fits, or a file that saved in
    // 0.15.0 would say "File name too long".
    let mut name = name.trim_start_matches('.').to_string();
    let room = 255usize.saturating_sub(1 + tail.len());
    if name.len() > room {
        let mut cut = room;
        while !name.is_char_boundary(cut) {
            cut -= 1;
        }
        name.truncate(cut);
    }
    dir.join(format!(".{name}{tail}"))
}

/// The recovery copy's old name, `chapter.md` → `.chapter.md.yumete`: read,
/// never written.
fn swap_path_for(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_string_lossy();
    let dir = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    Some(dir.join(format!(".{name}.yumete")))
}

/// The draft waiting for `path`, if there is one worth offering.
///
/// Only when the recovery copy differs from the document *and* is not older
/// than it. A copy older than the file is the residue of a session that ended
/// properly, and one identical to the file has nothing to recover. "Not older"
/// rather than "newer" on purpose: a file system that stamps whole seconds can
/// give a copy and the save that followed it the same time, and being offered a
/// draft one does not need costs nothing, while not being offered one costs the
/// work.
/// Whether a process with this id is running (and is not this one).
fn process_is_running(pid: i32) -> bool {
    if pid <= 0 || pid as u32 == std::process::id() {
        return false;
    }
    #[cfg(unix)]
    {
        // Signal 0 only asks; EPERM means it exists under another user.
        let answer = unsafe { libc::kill(pid, 0) };
        answer == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
    }
    #[cfg(not(unix))]
    {
        false
    }
}

fn read_draft(
    path: &Path,
    rope: &Rope,
    tag: &str,
    dir: Option<&Path>,
) -> Option<(String, PathBuf)> {
    let swap = swap_path_for(path)?;
    // Every copy a session kept in the copies directory under a name of its
    // own (`%home%me%ch1.md.4321.yumete-swp`, see
    // [`Buffer::session_swap_path`]), and the spellings older versions left
    // beside the file: `.ch1.md.4321.yumete-swp`, `.ch1.md.yumete.4321`, and
    // the plain `.ch1.md.yumete` from before #305. A copy left by a session
    // that crashed is the only place its work is, wherever it is and
    // whatever it is called.
    let mut found: Vec<(std::time::SystemTime, String, PathBuf)> = Vec::new();
    let document = path.file_name()?.to_string_lossy().into_owned();
    let mine = draft_path_for(path, tag, dir)?;
    let mut consider = |at: PathBuf| {
        let Ok(draft) = fs::read_to_string(&at) else {
            return;
        };
        // An old copy may carry the document's BOM, which the rope does not —
        // so it could never compare equal, and recovering
        // it would put `\u{feff}` at the head of the manuscript. Strip it on
        // the way in: the copy is a picture of the rope, not of the file.
        let draft = draft.strip_prefix(BOM).unwrap_or(&draft).to_string();
        if rope == &draft[..] {
            return;
        }
        let Ok(stamped) = fs::metadata(&at).and_then(|m| m.modified()) else {
            return;
        };
        // **別人那一份，存檔時間說明不了什麼**，不然會丟字。
        //
        // 「比盤上那一份新纔算數」這條規矩對的是**自己**這一輪的草稿：存過檔之
        // 後它就只是一份舊照片。可每個進程現在各有一份草稿（#305），而別的進程
        // 崩掉留下的那一份是**没人救過的活兒**——按存檔時間判的話，我這邊按一次
        // `:w`，它就永遠不再被提起，既不在開檔那一問裏，也不在 `:recover` 裏：A 崩
        // 了、B 存了檔，`.a.md.yumete.<pidA>` 還躺在盤上，而編輯器答「這個文件没有
        // 搶救稿」。
        // 「別人那一份」＝ 帶 pid 後綴、而那個 pid 不是我。不帶後綴的那一個是
        // #305 之前的老名字，不是別人的，照舊按時間判。
        let someone_elses = at != swap && at != mine;
        // **A copy whose yumete is still running is not left behind**:
        // offering it as a crashed run's work would let `d` delete a
        // live session's only copy, and that session, unchanged since, did not
        // write it again. It is that session's to keep; it gets offered once
        // the process is gone.
        let suffix = at
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .and_then(|n| any_copy_tag(&n).map(str::to_string));
        if someone_elses
            && suffix
                .as_deref()
                .and_then(|d| d.parse::<i32>().ok())
                .is_some_and(process_is_running)
        {
            return;
        }
        let worth = someone_elses
            || match fs::metadata(path).and_then(|m| m.modified()) {
                Ok(saved) => stamped >= saved,
                // No document on disk at all: everything in the copy is unrecovered.
                Err(_) => true,
            };
        if worth {
            found.push((stamped, draft, at));
        }
    };
    consider(swap.clone());
    if let Some(dir) = swap.parent() {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let this = entry.file_name();
                let this = this.to_string_lossy();
                if draft_tag(&this, &document).is_some() {
                    consider(entry.path());
                }
            }
        }
    }
    if let Some(dir) = dir {
        let stem = copy_stem(path);
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let this = entry.file_name();
                if copy_tag(&this.to_string_lossy(), &stem).is_some() {
                    consider(entry.path());
                }
            }
        }
    }
    // The newest, when a crash left more than one: it is the one with the most
    // in it, and the others stay on disk to be found rather than being spent.
    found.sort_by_key(|(when, _, _)| *when);
    found.pop().map(|(_, draft, at)| (draft, at))
}

impl TextStore for Buffer {
    fn line_count(&self) -> usize {
        self.rope.len_lines()
    }

    fn char_count(&self) -> usize {
        self.rope.len_chars()
    }

    fn line(&self, index: usize) -> Option<String> {
        if index >= self.rope.len_lines() {
            return None;
        }
        let mut s = self.rope.line(index).to_string();
        // Strip a single trailing line break ("\n" or "\r\n") for display.
        if s.ends_with('\n') {
            s.pop();
            if s.ends_with('\r') {
                s.pop();
            }
        }
        Some(s)
    }

    fn text(&self) -> String {
        self.rope.to_string()
    }
}

/// Write `text` to `path` whole, or not at all — the way a save is written.
///
/// Public because an export is a write too, and it was using `fs::write`,
/// which truncates first: a failure in the middle left a half file where a
/// chapter had been.
pub fn write_file_atomically(path: &Path, text: &str) -> io::Result<()> {
    write_binary_atomically(path, text.as_bytes())
}

/// The same for bytes that are not text: an EPUB is a zip.
pub fn write_binary_atomically(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_bytes_atomically(path, |file| file.write_all(bytes))
}

/// [`write_bytes_atomically`], taking the new file's permissions from `like`
/// when `path` has none of its own yet (see [`Buffer::write_atomically_like`]),
/// and keeping a spare copy of the old bytes in `spare` when one is needed
/// and cannot stand beside the file ([`write_in_place`]).
fn write_bytes_atomically_like(
    path: &Path,
    like: Option<&Path>,
    spare: Option<&Path>,
    write: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> io::Result<()> {
    write_bytes_with_model(path, like, spare, write)
}

/// **Which file a write to `path` would actually replace.**
///
/// Spelling is not identity. `main.typ`, `./main.typ`, `/一/長/路/main.typ` and
/// a symlink pointing at it are one manuscript, and a guard that compares
/// `PathBuf`s says they are four different ones — which is how `:export typst
/// draft.typ` came to write an export over the book `draft.typ` was a link to.
///
/// Resolved the way `write_bytes_atomically` resolves it: the file itself
/// when it exists, through every link; otherwise its directory resolved and its
/// own name kept, so a target that does not exist yet still compares equal
/// however it was spelled. A path whose directory does not exist either is
/// returned as it came — there is nothing to resolve it against, and a write
/// there is going to fail anyway.
pub fn write_target(path: &Path) -> PathBuf {
    if let Ok(real) = fs::canonicalize(path) {
        return real;
    }
    let dir = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    match (fs::canonicalize(&dir), path.file_name()) {
        (Ok(dir), Some(name)) => dir.join(name),
        _ => path.to_path_buf(),
    }
}

/// NTFS's answer to「這是不是同一個檔案」: the volume it is on and its index
/// within that volume — Windows's `dev`/`ino`, under other names.
///
/// It has to be asked of an **open handle** (`GetFileInformationByHandle`),
/// which is why this is not `fs::metadata`: the standard library reads the
/// same structure but keeps the two fields behind an unstable trait, and a
/// text editor is not a reason to ask a writer for a nightly compiler.
///
/// `FILE_FLAG_BACKUP_SEMANTICS` so that a directory can be opened too, and no
/// sharing restriction, because opening a file the writer is also editing
/// elsewhere must not be what stops them saving it.
#[cfg(windows)]
fn file_identity(path: &Path) -> Option<(u32, u32, u32)> {
    use std::os::windows::fs::OpenOptionsExt as _;
    use std::os::windows::io::AsRawHandle as _;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS,
    };

    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
        .ok()?;
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the handle is live for the length of the call — `file` is not
    // dropped until this function returns — and `info` is a fully-owned,
    // correctly-sized structure of exactly the type the call writes.
    let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle() as _, &mut info) };
    if ok == 0 {
        return None;
    }
    Some((
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ))
}

/// Whether two paths name the **same file on disk**, links and all.
///
/// `write_target` answers for spellings of a path; this answers for a hard
/// link, which is not a spelling — it is a second name for one file, and no
/// amount of resolving makes the two paths equal. Both must exist, or there is
/// nothing to compare and the answer is no.
pub fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (fs::metadata(a), fs::metadata(b)) {
            (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
            _ => false,
        }
    }
    #[cfg(windows)]
    {
        match (file_identity(a), file_identity(b)) {
            (Some(a), Some(b)) => a == b,
            _ => false,
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (a, b);
        false
    }
}

/// The one place a file is replaced.
///
/// Whole or not at all, **durable** (the data is fsynced before the rename and
/// the directory entry after it, so a power cut cannot leave a chapter of
/// zeroes), through a symlink rather than over it, and keeping the file's own
/// permissions.
fn write_bytes_atomically(
    path: &Path,
    write: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> io::Result<()> {
    write_bytes_with_model(path, None, None, write)
}

fn write_bytes_with_model(
    path: &Path,
    like: Option<&Path>,
    spare: Option<&Path>,
    write: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> io::Result<()> {
    // Through the link, not over it: a chapter that is a symlink into a sync
    // folder must not become a regular file here, with everything downstream
    // reading the stale copy it pointed at.
    //
    // Warning: **指不到東西的連結要拒掉，不許退回原路**。`canonicalize` 在目標不存在
    // 的時候是失敗的，退回連結自己的路徑的話，重命名把臨時檔蓋在**連結上面**：連結没了，變成一個普通檔，
    // 字寫進了本地這一份，而所有照真路徑讀的人什麽都看不見，狀態欄照舊說「存了」。
    // 真會發生的那一幕：章節連到一個外置卷或者同步目錄，而那個目錄這會兒没掛上。
    // 連結還在、目標不在，就說出來——這不是編輯器該替人決定的事。
    let path = match fs::canonicalize(path) {
        Ok(real) => real,
        Err(_) if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) => {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                say!("buffer.link-points-nowhere", path.display().to_string()),
            ));
        }
        Err(_) => path.to_path_buf(),
    };
    let dir = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    // **A file marked read-only stays read-only.** The rename replaces the
    // directory entry, so the mode on the file itself never stops it — the
    // writer has to. `chmod 444 稿子.md` is somebody saying 「這份不要動」, and
    // the editor answered `ok` and replaced it.
    if let Ok(from) = fs::metadata(&path) {
        if from.permissions().readonly() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                say!("buffer.file-is-read-only"),
            ));
        }
    }
    // **A file with a second hard link is written in place** (#312).
    // The rename below gives the path a new file, so the other name went on
    // holding the old text, and the attributes on the file (Finder tags,
    // ownership) stayed behind with it. Measured: nvim, vim and helix all keep
    // the link and the attributes for such a file, and all three still rename
    // an ordinary one, which is what this does too.
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if fs::metadata(&path).is_ok_and(|m| m.nlink() > 1) {
            return write_in_place(&path, &[dir.as_path()], write);
        }
    }
    let tmp = temp_path_for(&path);
    let created = fs::File::create(&tmp);
    // **A folder that takes no new file leaves the file itself to write
    // to.** The user may write the file and not make one beside it (a
    // shared folder, a mount that gives out single files), so the text goes
    // in place, its old bytes kept outside the folder until the new ones
    // are on disk: where the recovery copies are kept, which no restart
    // clears, or in the temporary folder for a write that has no such
    // place.
    #[cfg(unix)]
    if created
        .as_ref()
        .is_err_and(|err| err.kind() == io::ErrorKind::PermissionDenied)
        && fs::metadata(&path).is_ok_and(|m| m.is_file())
    {
        let temporary = std::env::temp_dir();
        let places: Vec<&Path> = spare.into_iter().chain([temporary.as_path()]).collect();
        return write_in_place(&path, &places, write);
    }
    #[cfg(not(unix))]
    let _ = spare;
    // Every way out of the write leaves the directory as it found it, not only
    // the rename: a disk-full `:w` on a 9.6 MB novel must not leave a temporary
    // file beside the manuscript, once per attempt.
    let written = (|| -> io::Result<()> {
        let mut file = created?;
        // The manuscript's own permissions, kept: `File::create` takes the
        // umask, so a 0600 diary came back 0644. When the target does not
        // exist yet — a recovery copy's first write — the caller may name the
        // file to copy them from instead.
        let model = fs::metadata(&path)
            .ok()
            .or_else(|| like.and_then(|p| fs::metadata(p).ok()));
        if let Some(from) = model {
            let mut how = from.permissions();
            // Warning: **抄權限，但不抄「只讀」。** 抄過去的話，一份 0444 的稿子會讓它
            // 的搶救副本也成 0444——而**下一輪**寫那份副本時上面那道只讀閘就攔住
            // 自己，`PermissionDenied`，此後這一場的每一次 autosave 都失敗。那句
            // 提示只說一次（`swap_warned`），全屏編輯器裏下一個按鍵就蓋掉了，於是
            // 幾個鐘頭裏只有最初五秒那一幀是保過的。
            //
            // 只讀的稿子照樣打得開、`:readonly` (off) 照樣寫得動（寫的時候另有一道
            // 閘問人），而副本是**我們自己**的東西，没有理由跟着只讀。
            // Warning: **只補「自己」那一位，不許用 `set_readonly(false)`。** 那一支在
            // Unix 上是 `mode |= 0o222`——**把寫權限一併給了組和其他人**：一份
            // 0o600 的日記，它的搶救副本會是 0o622。
            // `a_recovery_copy_is_as_private_as_the_manuscript` 當場逮到
            // （那條測試就是為這件事寫的）。clippy 也有一條
            // `permissions_set_readonly_false` 說同一件事。
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                how.set_mode(how.mode() | 0o200);
            }
            #[cfg(not(unix))]
            #[allow(clippy::permissions_set_readonly_false)]
            how.set_readonly(false);
            let _ = file.set_permissions(how);
        }
        write(&mut file)?;
        file.flush()?;
        // A flush only empties this process's buffer. With the rename durable
        // and the blocks not, a power cut just after `:w` leaves zeroes — and
        // the recovery copy has already been deleted by then.
        file.sync_all()
    })();
    if let Err(err) = written.and_then(|()| fs::rename(&tmp, &path)) {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    if let Ok(dir) = fs::File::open(&dir) {
        let _ = dir.sync_all();
    }
    Ok(())
}

/// **A write that failed halfway and could not put the old text back**:
/// `at` is the one whole copy of it left. The error a save answers with
/// then, so whoever shows it can show where the copy is in full.
#[derive(Debug)]
pub struct OldTextKept {
    pub at: PathBuf,
}

impl std::fmt::Display for OldTextKept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&say!("buffer.in-place-lost", self.at.display().to_string()))
    }
}

impl std::error::Error for OldTextKept {}

/// Overwrite `path` itself rather than replace it, keeping its old bytes in
/// a spare copy until the new ones are on disk — vim's `backupcopy=yes`.
/// The copy goes in the first of `places` that takes it.
///
/// **The file is opened for writing before anything is copied**: one that
/// will not open was never touched, the error is the system's with the
/// file's name before it, and nothing is left anywhere.
///
/// Warning: **Not atomic, which is why the copy exists**, and why it is on disk,
/// its folder's entry with it, before the file is cut. A failure halfway
/// leaves a cut-short file under the writer's own name; the old bytes are
/// then copied back. Only when that fails as well is the copy left where it
/// is, and the error names it ([`OldTextKept`]), since it is the one whole
/// version left; every other way out removes it. A file with more than one
/// hard link takes this road, and one in a folder that takes no new file;
/// Unix only.
#[cfg(unix)]
fn write_in_place(
    path: &Path,
    places: &[&Path],
    write: impl FnOnce(&mut fs::File) -> io::Result<()>,
) -> io::Result<()> {
    use std::io::Seek as _;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .open(path)
        .map_err(|err| {
            let name = path.file_name().unwrap_or(path.as_os_str());
            io::Error::new(err.kind(), format!("{}: {err}", name.to_string_lossy()))
        })?;
    let aside = spare_copy_of(path, places)?;
    let mut overwrite = |fill: &mut dyn FnMut(&mut fs::File) -> io::Result<()>| -> io::Result<()> {
        file.set_len(0)?;
        file.seek(io::SeekFrom::Start(0))?;
        fill(&mut file)?;
        file.flush()?;
        file.sync_all()
    };
    let mut write = Some(write);
    let written = overwrite(&mut |file| match write.take() {
        Some(write) => write(file),
        None => Ok(()),
    });
    let Err(err) = written else {
        let _ = fs::remove_file(&aside);
        return Ok(());
    };
    let restored = overwrite(&mut |file| io::copy(&mut fs::File::open(&aside)?, file).map(|_| ()));
    match restored {
        Ok(()) => {
            let _ = fs::remove_file(&aside);
            Err(err)
        }
        Err(_) => Err(io::Error::new(err.kind(), OldTextKept { at: aside })),
    }
}

/// **The bytes of `path` copied whole into the first of `places` that takes
/// them**, under a name of this write's own, for the writer alone to read,
/// and on disk with the folder's entry for it before this answers. A copy
/// that could not be finished is removed.
#[cfg(unix)]
fn spare_copy_of(path: &Path, places: &[&Path]) -> io::Result<PathBuf> {
    use std::os::unix::fs::OpenOptionsExt as _;
    let named = temp_path_for(path);
    let name = named.file_name().unwrap_or(named.as_os_str());
    let mut last = io::Error::from(io::ErrorKind::NotFound);
    for place in places {
        let aside = place.join(name);
        let copied = (|| -> io::Result<()> {
            let mut to = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&aside)?;
            let kept = io::copy(&mut fs::File::open(path)?, &mut to).and_then(|_| to.sync_all());
            if kept.is_err() {
                let _ = fs::remove_file(&aside);
            }
            kept
        })();
        match copied {
            Ok(()) => {
                if let Ok(folder) = fs::File::open(place) {
                    let _ = folder.sync_all();
                }
                return Ok(aside);
            }
            Err(err) => last = err,
        }
    }
    Err(last)
}

/// 給一份撞了名字的草稿找一個空名字，**而且還要找得回來**。
///
/// `read_draft` only takes a copy whose number is all digits, so the name it
/// moves to is digits too: three more after the pid, longer than any real
/// pid, so `owner_still_running` reads it as 「the owner has gone」, which is
/// the truth. `.ch1.md.4321.yumete-swp` → `.ch1.md.4321000.yumete-swp`.
fn draft_moved_aside(swap: &Path) -> Option<PathBuf> {
    let name = swap.file_name()?.to_string_lossy().into_owned();
    let (base, ending) = match name.strip_suffix(DRAFT_ENDING) {
        Some(base) => (base.to_string(), DRAFT_ENDING),
        None => (name.clone(), ""),
    };
    let (stem, tag) = base.rsplit_once('.')?;
    for n in 0..1000u32 {
        let candidate = swap.with_file_name(format!("{stem}.{tag}{n:03}{ending}"));
        if !candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

/// **那一份草稿的主人還在跑嗎**。
///
/// 草稿的名字帶着寫它的那個進程：有檔名的是 `.卷一.md.<pid>.yumete-swp`（舊名
/// `.卷一.md.yumete.<pid>`），没檔名的是 `scratch-<pid>-<序號>.yumete-swp`。崩掉的那一回留下的没人收，**可還活着的那一個
/// 進程留下的是它此刻唯一的保險**——它打了字還没存，而只要它不再敲鍵就不會重寫
/// （`draft_is_stale` 是假的）。收下草稿與撿孤兒兩條路都不許無條件把那個檔刪掉。
///
/// Warning: **pid 會重用**，所以這一問偶爾會把一個不相干的進程當成主人、於是
/// 多留一份草稿在盤上。多留一份只是下次開檔多問一句；刪錯一份是把字丟了。
pub(crate) fn owner_still_running(draft: &std::path::Path) -> bool {
    match owner_pid(draft) {
        Some(pid) => pid_is_running(pid),
        None => false,
    }
}

/// 草稿的名字裏那個 pid——認不出來、或者那個號不可能是另一個 yumete，就没有。
///
/// 名字怎麼拼與怎麼問是**兩件事**，所以分成兩支：下面問的那一半每個平臺一種寫
/// 法，而這一半是同一個。
fn owner_pid(draft: &std::path::Path) -> Option<u32> {
    let name = draft.file_name()?.to_string_lossy().into_owned();
    let tag = match name.strip_prefix("scratch-") {
        Some(rest) => rest.split('-').next().unwrap_or(""),
        None => match name.strip_suffix(DRAFT_ENDING) {
            Some(base) => base.rsplit('.').next().unwrap_or(""),
            None => name.rsplit('.').next().unwrap_or(""),
        },
    };
    let pid = tag.parse::<u32>().ok()?;
    // 頭幾個號是系統自己的（unix 的 init／launchd 是 1，Windows 的 System 是 4），
    // 永遠不會是一個 yumete；自己那一份走的是別的路。
    match pid <= 1 || pid == std::process::id() {
        true => None,
        false => Some(pid),
    }
}

/// **這個號此刻還在跑嗎**——unix 那一種問法。
///
/// `kill(pid, 0)` 不發信號，只問「這個號還在不在、我夠不夠格發」：回 0 是在，
/// `EPERM` 是在而不歸我管（照樣算在），`ESRCH` 纔是不在。
#[cfg(unix)]
pub(crate) fn pid_is_running(pid: u32) -> bool {
    // SAFETY: `kill` with signal 0 reads the process table and sends nothing.
    match unsafe { libc::kill(pid as i32, 0) } {
        0 => true,
        _ => std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM),
    }
}

/// **這個號此刻還在跑嗎**——Windows 那一種問法。
///
/// 没有信號可借，所以是「開個把手，問它退了没有」：`OpenProcess` 要的權限是
/// `PROCESS_QUERY_LIMITED_INFORMATION`（最小的那一檔，別人的進程也開得了），
/// 回空就看 errno——`ERROR_ACCESS_DENIED`（5）是「在而不歸我管」，與 unix 那邊
/// 的 `EPERM` 同一回事，照樣算在。開得了就 `GetExitCodeProcess`：`STILL_ACTIVE`
/// 纔算在跑。
///
/// Warning: **這一支不是一句 `false`**：那樣的話「還活着的另一個 yumete 留下的草稿
/// 不許當無主的」在 Windows 上整個不成立——兩個 yumete 開着，各自把對方的救命稿報
/// 成「上次没存好」，收下來就把對方正在打的字蓋掉。
///
/// Warning: **`STILL_ACTIVE` 是 259，而一個進程也可以拿 259 退出。** 真撞上就是多
/// 留一份草稿——與上面 pid 重用那一條同一個方向，而那是安全的那一邊。
#[cfg(windows)]
pub(crate) fn pid_is_running(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: 只開一個查詢用的把手，問完就關。
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        const ACCESS_DENIED: i32 = 5;
        return std::io::Error::last_os_error().raw_os_error() == Some(ACCESS_DENIED);
    }
    let mut code: u32 = 0;
    // SAFETY: `handle` 剛開出來，`code` 是一個真的 `u32`。
    let asked =
        unsafe { windows_sys::Win32::System::Threading::GetExitCodeProcess(handle, &mut code) };
    // SAFETY: 同一個把手，開出來之後一次。
    unsafe { CloseHandle(handle) };
    asked != 0 && code == STILL_ACTIVE as u32
}

/// 別的平臺問不出來，照舊當作「主人走了」。
#[cfg(not(any(unix, windows)))]
pub(crate) fn pid_is_running(_pid: u32) -> bool {
    false
}

/// **Which lines a replacement of `was` by `now` really changed**: whole
/// lines alike at the start are skipped, and lines alike at the end are not
/// counted. `(lines skipped, lines taken, lines put)`, or `None` when the
/// line count does not change.
fn lines_changed(was: &str, now: &str) -> Option<(usize, usize, usize)> {
    let a: Vec<&str> = was.split_inclusive('\n').collect();
    let b: Vec<&str> = now.split_inclusive('\n').collect();
    let head = a
        .iter()
        .zip(&b)
        .take_while(|(x, y)| x == y && x.ends_with('\n'))
        .count();
    let most = a.len().min(b.len()) - head;
    let tail = (0..most)
        .take_while(|&i| a[a.len() - 1 - i] == b[b.len() - 1 - i])
        .count();
    let breaks = |lines: &[&str]| lines.iter().filter(|l| l.ends_with('\n')).count();
    let taken = breaks(&a[head..a.len() - tail]);
    let put = breaks(&b[head..b.len() - tail]);
    (taken != put).then_some((head, taken, put))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **A file's indent unit is guessed as helix guesses it**
    /// (`auto_detect_indent_style`): from the increases, tabs weighing
    /// double, and `None` when no unit stands out.
    #[test]
    fn the_indent_unit_is_guessed_from_the_increases() {
        let guess = |text: &str| guess_indent(&Rope::from_str(text));
        assert_eq!(
            guess("fn a() {\n    if b {\n        c();\n    }\n}\n"),
            Some(IndentUnit::Spaces(4))
        );
        assert_eq!(
            guess("fn a() {\n\tif b {\n\t\tc();\n\t}\n}\n"),
            Some(IndentUnit::Tab)
        );
        assert_eq!(
            guess("- a\n  - b\n    - c\n- d\n  - e\n"),
            Some(IndentUnit::Spaces(2)),
            "a Markdown list"
        );
        assert_eq!(guess("one line\n\nanother line\n"), None, "prose");
        assert_eq!(
            guess("prose\n    four\nprose\n  two\nprose\n"),
            None,
            "one stray line of each width"
        );
        assert_eq!(
            guess("a\n    b\nc\n    d\nc\n    d\ne\n  f\n"),
            Some(IndentUnit::Spaces(4)),
            "under 66% for the next"
        );
        assert_eq!(
            guess("a\n\n    b\n      \n        c\n"),
            Some(IndentUnit::Spaces(4)),
            "blank lines passed over"
        );
        assert_eq!(
            guess("\u{3000}\u{3000}段落\n\u{3000}\u{3000}段落\n"),
            None,
            "an ideographic space is not an indent"
        );
        assert_eq!(guess(""), None);
        let late = format!("{}a\n    b\n", "x\n".repeat(1000));
        assert_eq!(guess(&late), None, "the first thousand lines");
    }

    /// A rewrite the clock cannot see is still a rewrite.
    ///
    /// `changed_underneath` answers from (length, mtime) because that costs one
    /// `stat` and is right almost every time. It is **wrong** when a file is
    /// rewritten to the same length inside one mtime granularity — the kernel's
    /// timer tick on Linux, two whole seconds on exFAT, which is how a USB
    /// stick is formatted. Both CI Linux runners caught this in
    /// `auto_reload_takes_a_clean_buffer…`, where 「第一版」 and 「第二版」 are
    /// the same number of bytes.
    ///
    /// It matters beyond a missed reload: the same answer is what stops `:w`
    /// writing over a file somebody else changed.
    /// **`$TMPDIR`，照編輯器的說法拼**。
    ///
    /// `Buffer::open` 解析軟鏈接，而 macOS 的 `std::env::temp_dir()` 回的是
    /// `/var/folders/…`——`/private/var/folders/…` 的鏈接。測試拿前者作比較就永遠對不
    /// 上，而它對不上的正是「一份檔只許有一個名字」那一條。
    fn tmp() -> std::path::PathBuf {
        let dir = std::env::temp_dir();
        std::fs::canonicalize(&dir).unwrap_or(dir)
    }

    #[test]
    fn saving_into_a_directory_that_is_not_there_says_so_and_w_bang_makes_it() {
        let dir = tmp().join(format!("yumete-noroom-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("fixture dir");
        // `.yumete` 不存在。
        let path = dir.join(".yumete").join("config.toml");

        fs::write(dir.join("在.md"), "").expect("seed");
        let mut b = Buffer::open(dir.join("在.md")).expect("open");
        let why = b
            .save_as(path.clone(), false, true)
            .expect_err("父目錄不在，存不了");
        let said = why.to_string();
        assert!(said.contains(".yumete"), "說得出是哪一級不在：{said}");
        assert!(said.contains(":w!"), "說得出怎麼辦：{said}");
        assert!(!path.exists(), "什麼都没寫下去");

        // `:w!` 建出來並存下去。
        b.save_as(path.clone(), true, true).expect("`:w!` 建得出來");
        assert!(path.is_file(), "存到了 {}", path.display());

        let _ = fs::remove_dir_all(&dir);
    }

    /// **文件夾不是存檔的去處，帶不帶 `!` 都一樣**。
    ///
    /// `:w 某目錄` 不許答 [`say!`]`("buffer.file-already-exists")`——把目錄叫成文件，
    /// 還指一條 `:w!` 的路，而那條路落到 `File::create` 上，回的是一句英文的
    /// `Is a directory (os error 21)`。helix 25.07.1 兩種都說後面那一句（用 pty 量過）。
    #[test]
    fn a_folder_is_never_somewhere_to_save() {
        let dir = tmp().join(format!("yumete-saveondir-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("已有的")).expect("fixture dirs");
        fs::write(
            dir.join("在.md"),
            "那年冬天。
",
        )
        .expect("seed");

        let target = dir.join("已有的");
        let mut b = Buffer::open(dir.join("在.md")).expect("open");
        for force in [false, true] {
            for said in [
                b.save_as(target.clone(), force, true)
                    .expect_err("存不進文件夾"),
                b.write_copy(&target, force, true)
                    .expect_err("抄不進文件夾"),
            ]
            .map(|why| why.to_string())
            {
                assert!(said.contains("文件夾"), "說得出那是個文件夾：{said}");
                assert!(!said.contains("os error"), "不漏系統那句英文：{said}");
                assert!(!said.contains(":w!"), "没有一條 `:w!` 的出路可指：{said}");
            }
            assert!(target.is_dir(), "文件夾原樣還在");
            assert_eq!(b.path(), Some(dir.join("在.md").as_path()), "名字没被改掉");
        }

        let _ = fs::remove_dir_all(&dir);
    }

    /// **兩種算法要給同一個數**。開檔記的那個 digest 現在是逐塊算
    /// 的（[`digest_of`]，不物化整份正文），而存檔前後比的那幾處算的是
    /// [`digest`]。不一樣的話，「這個檔在盤上被别人改過了嗎」每次都答錯。
    #[test]
    fn the_two_digests_agree() {
        for text in [
            "",
            "一",
            "那年冬天，雪下得早。\n山路斷了。\n",
            &"字".repeat(100_000),
        ] {
            assert_eq!(
                digest(text),
                digest_of(&Rope::from_str(text)),
                "逐塊算的和整份算的要一樣：{} 個字節",
                text.len()
            );
        }
    }

    #[test]
    fn a_same_length_rewrite_in_the_same_tick_is_still_seen() {
        let dir = tmp().join(format!("yumete-racy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("fixture dir");
        let path = dir.join("同步中.md");
        fs::write(&path, "第一版\n").expect("write");

        let b = Buffer::open(&path).expect("open");
        assert!(!b.changed_underneath(), "nothing has happened yet");

        // The same length, and — the point of the test — **the same mtime**,
        // forced, so this holds on a file system of any granularity.
        let when = fs::metadata(&path)
            .expect("stat")
            .modified()
            .expect("mtime");
        fs::write(&path, "第二版\n").expect("rewrite");
        let f = fs::File::options().write(true).open(&path).expect("reopen");
        f.set_times(fs::FileTimes::new().set_modified(when))
            .expect("set mtime");
        drop(f);
        assert_eq!(
            fs::metadata(&path)
                .expect("stat")
                .modified()
                .expect("mtime"),
            when,
            "the fixture only means something if the stamps really match"
        );

        assert!(
            b.changed_underneath(),
            "a rewrite the stamp cannot see is the one that overwrites a manuscript"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// A BOM file's recovery copy holds the rope, not the file.
    ///
    /// `open` strips the BOM into `marked`; written back into the copy, it
    /// would keep the copy from ever comparing equal to the document (so every
    /// BOM file would be offered a stale draft forever) and `:recover`, which
    /// pushes the copy's bytes into the buffer, would make `\u{feff}` the
    /// first character of the manuscript — with a second BOM written in front
    /// of it on the next `:w`. #310's mark belongs on the document alone.
    #[test]
    fn a_recovery_copy_carries_no_byte_order_mark() {
        // Warning: Not `yumete-bom-…`: `a_byte_order_mark_is_not_the_first_character_of_the_book`
        // already owns that name and removes the directory when it finishes.
        // Two tests, one process id, one directory — green alone, red in the
        // suite, and the failure lands in whichever of them is slower.
        let dir = tmp().join(format!("yumete-bomswap-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("fixture dir");
        let path = dir.join("bom.md");
        fs::write(&path, format!("{BOM}那年冬天。\n")).expect("write");

        let mut b = Buffer::open(&path).expect("open");
        assert_eq!(b.text(), "那年冬天。\n", "the rope never holds the mark");
        b.insert(b.text().chars().count(), "雪停了。\n")
            .expect("edit");
        b.write_swap().expect("swap");
        let swap = b.wrote_at.clone().expect("a copy was written");
        let copy = fs::read_to_string(&swap).expect("read");
        assert!(
            !copy.starts_with(BOM),
            "the copy must mirror the rope: {copy:?}"
        );
        assert_eq!(copy, "那年冬天。\n雪停了。\n");

        // …and the document still gets its mark back.
        b.save(true).expect("save");
        assert!(fs::read_to_string(&path).expect("read").starts_with(BOM));

        // A copy identical to the document is not offered as a draft — the
        // check that a stray BOM would defeat.
        let clean = Buffer::open(&path).expect("reopen");
        clean
            .write_body(&swap, None, false, false)
            .expect("rewrite the copy");
        assert!(
            Buffer::open(&path).expect("reopen").pending_draft.is_none(),
            "a copy equal to the file has nothing to recover"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// A recovery copy of a 0600 manuscript is 0600 too.
    ///
    /// `write_bytes_atomically` copies the permissions of the file it replaces,
    /// which is the right answer for `:w` and no answer at all for a swap: it
    /// does not exist the first time, so `File::create` took the umask and the
    /// copy came out 0644. Every keystroke since the last save then sat in a
    /// world-readable file beside a diary the writer had chmod'd shut.
    #[cfg(unix)]
    #[test]
    fn a_recovery_copy_is_as_private_as_the_manuscript() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tmp().join(format!("yumete-perm-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("fixture dir");
        let manuscript = dir.join("日記.md");
        fs::write(&manuscript, "那年冬天。\n").expect("write");
        fs::set_permissions(&manuscript, fs::Permissions::from_mode(0o600)).expect("chmod");

        let swap = dir.join(".日記.md.yumete");
        let _ = fs::remove_file(&swap);
        write_bytes_with_model(&swap, Some(&manuscript), None, |f| f.write_all(b"draft"))
            .expect("swap");
        let mode = fs::metadata(&swap).expect("stat").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "the copy leaked what the manuscript hid");

        // Without a model it is the umask's business, and that is fine — a
        // scratch buffer has no manuscript to be as private as.
        let loose = dir.join(".scratch.yumete");
        let _ = fs::remove_file(&loose);
        write_bytes_with_model(&loose, None, None, |f| f.write_all(b"draft")).expect("swap");
        assert!(fs::metadata(&loose).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    /// #312: a file with a second hard link is written in place, so the other
    /// name sees the save; a write that fails puts the old bytes back.
    #[cfg(unix)]
    #[test]
    fn a_hard_linked_file_is_written_in_place() {
        use std::os::unix::fs::MetadataExt;
        let dir = tmp().join(format!("yumete-hardlink-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("fixture dir");
        let chapter = dir.join("chapter.md");
        let other = dir.join("linked.md");
        fs::write(&chapter, "old\n").expect("write");
        fs::hard_link(&chapter, &other).expect("link");
        let inode = fs::metadata(&chapter).expect("stat").ino();

        write_bytes_atomically(&chapter, |f| f.write_all(b"new\n")).expect("save");
        assert_eq!(fs::read_to_string(&other).expect("read"), "new\n");
        assert_eq!(fs::metadata(&chapter).expect("stat").ino(), inode);
        assert_eq!(fs::metadata(&chapter).expect("stat").nlink(), 2);

        // Half a write, then a failure: the old bytes come back.
        let failed = write_bytes_atomically(&chapter, |f| {
            f.write_all(b"ha")?;
            Err(io::Error::other("disk full"))
        });
        assert!(failed.is_err());
        assert_eq!(fs::read_to_string(&other).expect("read"), "new\n");
        let mut left: Vec<_> = fs::read_dir(&dir)
            .expect("list")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["chapter.md", "linked.md"], "a copy was left behind");
        let _ = fs::remove_dir_all(&dir);
    }

    /// A file the writer marked read-only is not replaced, and no temporary
    /// file is left beside it.
    #[cfg(unix)]
    /// §5.2.3 ⑤: the lock answers rather than returning in silence.
    #[test]
    fn a_locked_buffer_says_no_instead_of_saying_nothing() {
        let mut b = Buffer::from_text("原文");
        b.set_readonly(true);
        assert_eq!(b.insert(0, "改"), Err(ReadOnly));
        assert_eq!(b.remove(0..1), Err(ReadOnly));
        assert_eq!(b.replace(0..2, "全換"), Err(ReadOnly));
        assert_eq!(b.text(), "原文");
        assert!(!b.is_modified(), "a refused edit is not a change");
        // And unlocking it makes every one of them go through again.
        b.set_readonly(false);
        assert_eq!(b.replace(0..2, "改寫"), Ok(()));
        assert_eq!(b.text(), "改寫");
    }

    /// The reason `replace` exists: `remove` then `insert` are two answers, and
    /// a caller that reads only the first can leave the range gone and the
    /// text unwritten. One call, one answer, both halves or neither.
    #[test]
    fn replace_is_one_edit_and_not_two() {
        let mut b = Buffer::from_text("第一行\n第二行\n");
        let was = b.revision();
        assert_eq!(b.replace(4..7, "改過的"), Ok(()));
        assert_eq!(b.text(), "第一行\n改過的\n");
        assert_eq!(b.revision(), was + 1, "one edit, one revision");
    }

    /// **分組裏存了一次檔，走回那一格帶回來的是後來的內容**。
    ///
    /// 分組裏不報撤回點，於是改了一串字而撤回棧一格没動——那一串裏夾着的那次
    /// 存檔之後還有改動。`u` 再 `U` 回到那一格帶回來的是**後來的內容**，按撤回棧
    /// 的深度認乾淨就會說「乾淨」：`[+]` 不寫、`:q` 不問、救命稿不寫。
    #[test]
    fn a_save_inside_an_undo_group_leaves_no_clean_point() {
        let dir = tmp().join(format!("yumete-groupsave-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("章.md");
        fs::write(&path, "原來\n").unwrap();
        let mut b = Buffer::open(&path).unwrap();

        // 先在組外改一下，掙到一個真的撤回點（深度 0 → 1）。
        b.snapshot(0);
        b.insert(0, "甲").unwrap();

        // 一組之內：改一下、存檔、再改一下。深度一格不動。
        let was = b.begin_undo_group();
        b.insert(0, "乙").unwrap();
        b.save_forcing(false, true).unwrap();
        assert!(!b.is_modified(), "剛存完是乾淨的");
        b.insert(0, "丙").unwrap();
        b.end_undo_group(was);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "乙甲原來\n",
            "盤上是存檔那一刻那份"
        );

        // 走開再走回那個深度——帶回來的是「丙」那一版，和盤上不一樣。
        b.undo(0).unwrap();
        b.redo(0).unwrap();
        assert_ne!(
            b.rope().to_string(),
            fs::read_to_string(&path).unwrap(),
            "緩衝區和盤上本來就不一樣"
        );
        assert!(b.is_modified(), "不一樣就得說不一樣");
        fs::remove_dir_all(&dir).ok();
    }

    /// **救回來的草稿，撤到棧底也不算乾淨**。
    ///
    /// 那段字從一個崩掉的 session 來，盤上没有任何一份和它一樣。棧底不是「和盤上
    /// 一樣」的那個位置，所以 `mark_modified` 要把那個位置一起作廢。
    #[test]
    fn a_recovered_draft_has_no_clean_point_to_go_back_to() {
        let mut b = Buffer::from_text("崩掉之前寫的那一段\n");
        b.mark_modified();
        assert!(b.is_modified());
        b.snapshot(0);
        b.insert(0, "又").unwrap();
        assert!(b.is_modified());
        b.undo(0).unwrap();
        assert_eq!(b.rope().to_string(), "崩掉之前寫的那一段\n");
        assert!(b.is_modified(), "撤回到棧底，那一段還是没有一份在盤上");
    }

    /// **`:w` 之後按一下 `u`，緩衝區不許說自己是乾淨的**，會丟字。
    ///
    /// 每一個撤回點記着「拍它的時候改過没有」，而存檔之前拍的那些點記的都是
    /// `false`。於是改一個字、`:w`、按 `u`：屏幕回到原樣、盤上是改過的那一版、
    /// 狀態欄不寫 `[+]`、`:q` 一聲不吭就退出去——而救命稿也不寫，它問的也是這
    /// 一句。
    #[test]
    fn undoing_past_a_save_is_not_clean() {
        let dir = tmp().join(format!("yumete-cleanpoint-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("章.md");
        fs::write(&path, "原來這樣\n").unwrap();
        let mut b = Buffer::open(&path).unwrap();
        assert!(!b.is_modified());

        // 改一個字、存檔：乾淨。
        b.snapshot(0);
        b.insert(0, "新").unwrap();
        assert!(b.is_modified());
        b.save_forcing(false, true).unwrap();
        assert!(!b.is_modified(), "剛存完是乾淨的");

        // 按 `u`：屏幕回到原樣，而**盤上不是**——這就是没存的改動。
        b.undo(0).unwrap();
        assert_eq!(b.rope().to_string(), "原來這樣\n");
        assert!(b.is_modified(), "撤回到存檔之前，盤上那一份已經不是這個了");

        // 再 `U` 回去，又和盤上一樣了。
        b.redo(0).unwrap();
        assert!(!b.is_modified(), "走回存檔那個位置，就又乾淨了");

        // 撤回之後再改一個字：那個位置從此走不回去，永遠是髒的。
        b.undo(0).unwrap();
        b.snapshot(0);
        b.insert(0, "別").unwrap();
        assert!(b.is_modified());
        b.undo(0).unwrap();
        assert!(b.is_modified(), "分了叉，没有一個位置和盤上一樣");
        fs::remove_dir_all(&dir).ok();
    }

    /// A file with nothing typed into it yet, for the clean-or-not tests.
    fn clean_fixture(name: &str, text: &str) -> (std::path::PathBuf, Buffer) {
        let dir = tmp().join(format!("yumete-clean-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("page.md");
        fs::write(&path, text).unwrap();
        let buffer = Buffer::open(&path).unwrap();
        (dir, buffer)
    }

    /// **Typing a character and erasing it changes nothing**: the bytes a
    /// save would write are the ones the file holds, so `[+]` goes and `:q`
    /// lets the buffer go — the same answer `:diff` gives.
    #[test]
    fn typing_then_erasing_is_clean() {
        let (dir, mut b) = clean_fixture("erase", "first line\nsecond line\n");
        b.snapshot(0);
        b.insert(5, "x").unwrap();
        assert!(b.is_modified());
        b.snapshot(6);
        b.remove(5..6).unwrap();
        assert!(!b.is_modified(), "the text is the one read");

        // Same length, other text: modified, though the length gives no hint.
        b.replace(0..1, "F").unwrap();
        assert!(b.is_modified());
        b.replace(0..1, "f").unwrap();
        assert!(!b.is_modified());
        fs::remove_dir_all(&dir).ok();
    }

    /// Undo back to the save is clean whichever way the history went.
    #[test]
    fn undoing_back_to_the_save_is_clean_even_after_a_branch() {
        let (dir, mut b) = clean_fixture("branch", "one\n");
        b.snapshot(0);
        b.insert(0, "a").unwrap();
        b.undo(0).unwrap();
        assert!(!b.is_modified(), "undone to the text as read");
        // A branch: the redo of "a" is gone, and the read text is still reachable.
        b.snapshot(0);
        b.insert(0, "b").unwrap();
        assert!(b.is_modified());
        b.undo(0).unwrap();
        assert!(
            !b.is_modified(),
            "a branched history still comes back to the read text"
        );
        fs::remove_dir_all(&dir).ok();
    }

    /// **Another encoding is another file**, even with every character the
    /// same — also after the undo history has branched.
    #[test]
    fn an_encoding_change_with_the_same_text_is_a_change() {
        let (dir, mut b) = clean_fixture("enc", "同樣的字\n");
        b.set_encoding(crate::encoding::BIG5);
        assert!(b.is_modified(), "a save writes other bytes");
        b.set_encoding(crate::encoding::UTF_8);
        assert!(!b.is_modified(), "back to the encoding it is read in");

        b.snapshot(0);
        b.insert(0, "甲").unwrap();
        b.undo(0).unwrap();
        b.snapshot(0);
        b.insert(0, "乙").unwrap();
        b.undo(0).unwrap();
        assert!(!b.is_modified());
        b.set_encoding(crate::encoding::BIG5);
        assert!(
            b.is_modified(),
            "a branched history does not hide the encoding"
        );

        // Saved in Big5, the Big5 bytes are the clean ones.
        b.save_forcing(false, true).unwrap();
        assert!(!b.is_modified());
        b.set_encoding(crate::encoding::UTF_8);
        assert!(b.is_modified());
        fs::remove_dir_all(&dir).ok();
    }

    /// A recovered draft is modified whatever its text, until it is saved.
    #[test]
    fn a_recovered_draft_stays_modified_until_saved() {
        let (dir, mut b) = clean_fixture("draft", "on disk\n");
        b.mark_modified();
        assert!(
            b.is_modified(),
            "the same text as the file, and still no file holds this copy"
        );
        b.snapshot(0);
        b.insert(0, "x").unwrap();
        b.snapshot(1);
        b.remove(0..1).unwrap();
        assert!(b.is_modified());
        b.save_forcing(false, true).unwrap();
        assert!(!b.is_modified(), "saved: the file holds it");
        fs::remove_dir_all(&dir).ok();
    }

    /// **Somebody else's change to the file is not ours**: it neither dirties
    /// a clean buffer nor cleans one that typed the same thing.
    #[test]
    fn an_outside_change_neither_dirties_nor_cleans() {
        let (dir, mut b) = clean_fixture("outside", "mine\n");
        let path = dir.join("page.md");
        fs::write(&path, "theirs\n").unwrap();
        assert!(!b.is_modified(), "nothing typed here");

        b.snapshot(0);
        b.replace(0..4, "theirs").unwrap();
        assert_eq!(b.text(), fs::read_to_string(&path).unwrap());
        assert!(
            b.is_modified(),
            "the disk matching is no reason to drop the change"
        );
        b.undo(0).unwrap();
        assert!(!b.is_modified(), "back to the text as read");
        fs::remove_dir_all(&dir).ok();
    }

    /// **No hashing while the lengths differ**, on a buffer big enough for a
    /// hash per frame to show; equal lengths hash once per revision.
    #[test]
    fn modified_hashes_only_when_the_lengths_match() {
        let line = "a line of sample text for the length test\n";
        let mut b = Buffer::from_text(&line.repeat(200_000));
        let taken = || DIGESTS_TAKEN.with(|n| n.get());
        let before = taken();
        b.snapshot(0);
        b.insert(0, "xy").unwrap();
        for _ in 0..50 {
            assert!(b.is_modified());
        }
        b.remove(0..1).unwrap();
        assert!(b.is_modified());
        assert_eq!(taken(), before, "lengths differ: answered without a hash");

        b.remove(0..1).unwrap();
        for _ in 0..50 {
            assert!(!b.is_modified());
        }
        assert_eq!(
            taken(),
            before + 1,
            "one hash for the revision, then the cache"
        );
    }

    /// **鎖住的那一份，`:w` 連碰都不碰那個檔**。
    ///
    /// 只鎖繩子、存檔那一支不問的話：`--readonly` 開着、一個字没改，`:w` 照樣把檔
    /// 重寫一遍（inode 都換了），順手把救命稿刪了。
    #[test]
    fn a_locked_buffer_refuses_to_be_written_at_all() {
        let dir = tmp().join(format!("yumete-lockedsave-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("章.md");
        fs::write(&path, "原來這樣\n").unwrap();

        let mut buffer = Buffer::open(&path).unwrap();
        buffer.set_readonly(true);
        // 一個字没改也不許寫——重寫一遍會換掉 inode，也會刪掉救命稿。
        assert!(buffer.save_forcing(false, true).is_err(), "鎖着還寫得出去");
        // 驚嘆號不開這道鎖：它說的是「外面改過了，用我的」，不是「解鎖」。
        assert!(buffer.save_forcing(true, true).is_err(), "`:w!` 不是解鎖");
        assert_eq!(fs::read_to_string(&path).unwrap(), "原來這樣\n");

        // 解了鎖就寫得出去。
        buffer.set_readonly(false);
        buffer.replace(0..4, "改過了").unwrap();
        buffer.save_forcing(false, true).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "改過了\n");
        fs::remove_dir_all(&dir).ok();
    }

    /// Warning: **`set_readonly` and not the mode bits.** 0o444 is a unix
    /// sentence; the question — 「can a manuscript the filesystem is protecting
    /// be written over」 — is every platform's, and `std::fs` has one word for
    /// it (on Windows it is the read-only attribute).
    #[test]
    fn a_read_only_manuscript_is_not_written_over() {
        let locked = |path: &std::path::Path, yes: bool| {
            let mut perms = fs::metadata(path).unwrap().permissions();
            perms.set_readonly(yes);
            fs::set_permissions(path, perms).unwrap();
        };
        let dir = tmp().join(format!("yumete-ro-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("locked.md");
        fs::write(&path, "不要動\n").unwrap();
        locked(&path, true);

        let err = write_file_atomically(&path, "動了\n").expect_err("a read-only file is refused");
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(fs::read_to_string(&path).unwrap(), "不要動\n");
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.ends_with(TEMP_ENDING))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");

        locked(&path, false);
        fs::remove_dir_all(&dir).ok();
    }

    /// A write that cannot finish takes its temporary file with it.
    #[test]
    fn a_failed_write_leaves_nothing_behind() {
        let dir = tmp().join(format!("yumete-tmpclean-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ch1.md");
        fs::write(&path, "第一稿\n").unwrap();

        // The write itself fails: the closure gives up half way, as a full disk
        // does.
        let err = write_bytes_atomically(&path, |file| {
            file.write_all("半句".as_bytes())?;
            Err(io::Error::other("磁碟滿了"))
        })
        .expect_err("the write failed");
        assert_eq!(err.to_string(), "磁碟滿了");
        assert_eq!(fs::read_to_string(&path).unwrap(), "第一稿\n");
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.ends_with(TEMP_ENDING))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");

        fs::remove_dir_all(&dir).ok();
    }

    /// **A file written in place keeps its old bytes with the recovery
    /// copies while it is written**, for the writer alone to read, and no
    /// copy outlives the write but the one that is the last whole version:
    /// a write that fails halfway puts the old bytes back and removes it,
    /// and one that cannot put them back names where it is, whole.
    #[cfg(unix)]
    #[test]
    fn a_file_written_in_place_keeps_its_old_bytes_with_the_recovery_copies() {
        use std::os::unix::fs::PermissionsExt;
        // SAFETY: `geteuid` reads the process's own id and cannot fail.
        if unsafe { libc::geteuid() } == 0 {
            println!("skipped: root writes into any folder");
            return;
        }
        let dir = tmp().join(format!("yumete-spare-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let (shared, drafts) = (dir.join("shared"), dir.join("drafts"));
        fs::create_dir_all(&shared).unwrap();
        fs::create_dir_all(&drafts).unwrap();
        let name = format!("ferry-{}.md", std::process::id());
        let path = shared.join(&name);
        fs::write(&path, "the old ferry timetable\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        fs::set_permissions(&shared, fs::Permissions::from_mode(0o555)).unwrap();
        let spares = |place: &Path| -> Vec<PathBuf> {
            fs::read_dir(place)
                .unwrap()
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.to_string_lossy().contains(&name))
                .collect()
        };

        // Written: the copy was whole, private and in the drafts folder
        // while the file was being written, and is gone after.
        write_bytes_with_model(&path, None, Some(&drafts), |file| {
            let kept = spares(&drafts);
            assert_eq!(kept.len(), 1, "one spare copy: {kept:?}");
            assert_eq!(
                fs::read_to_string(&kept[0]).unwrap(),
                "the old ferry timetable\n"
            );
            assert_eq!(
                fs::metadata(&kept[0]).unwrap().permissions().mode() & 0o777,
                0o600
            );
            file.write_all(b"the new ferry timetable\n")
        })
        .expect("written in place");
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "the new ferry timetable\n"
        );
        assert!(spares(&drafts).is_empty());

        // Failed halfway: the old bytes are back, and no copy is left.
        let err = write_bytes_with_model(&path, None, Some(&drafts), |file| {
            file.write_all(b"half a li")?;
            Err(io::Error::other("the disk is full"))
        })
        .expect_err("the write failed");
        assert_eq!(err.to_string(), "the disk is full");
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "the new ferry timetable\n"
        );
        assert!(spares(&drafts).is_empty());

        // Failed, and the copy cannot be read back: it is the one whole
        // version left, it stays, and the error names it in full.
        let err = write_bytes_with_model(&path, None, Some(&drafts), |file| {
            file.write_all(b"half a li")?;
            for kept in spares(&drafts) {
                fs::set_permissions(kept, fs::Permissions::from_mode(0o000))?;
            }
            Err(io::Error::other("the disk is full"))
        })
        .expect_err("the write failed");
        let kept = err
            .get_ref()
            .and_then(|e| e.downcast_ref::<OldTextKept>())
            .expect("the error says where the old text is");
        assert_eq!(spares(&drafts), std::slice::from_ref(&kept.at));
        assert!(
            err.to_string().contains(&kept.at.display().to_string()),
            "{err}"
        );
        fs::set_permissions(&kept.at, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(
            fs::read_to_string(&kept.at).unwrap(),
            "the new ferry timetable\n"
        );
        fs::remove_file(&kept.at).unwrap();

        // A write with no drafts folder of its own uses the temporary one,
        // and one whose drafts folder is gone does too.
        let gone = dir.join("no-such-folder");
        for spare in [None, Some(gone.as_path())] {
            write_bytes_with_model(&path, None, spare, |file| {
                assert_eq!(spares(&std::env::temp_dir()).len(), 1);
                file.write_all(b"a third timetable\n")
            })
            .expect("written in place");
            assert!(spares(&std::env::temp_dir()).is_empty());
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), "a third timetable\n");

        fs::set_permissions(&shared, fs::Permissions::from_mode(0o755)).ok();
        fs::remove_dir_all(&dir).ok();
    }

    /// **A file that will not open for writing is never touched**: in a
    /// folder that takes no new file, or with a second name, the save asks
    /// the file first, and the answer is the system's with the file's name
    /// before it — not that its old text was lost — with no copy left in
    /// any folder.
    #[cfg(unix)]
    #[test]
    fn a_file_that_will_not_open_for_writing_is_never_touched() {
        use std::os::unix::fs::PermissionsExt;
        // SAFETY: `geteuid` reads the process's own id and cannot fail.
        if unsafe { libc::geteuid() } == 0 {
            println!("skipped: root opens any file for writing");
            return;
        }
        let dir = tmp().join(format!("yumete-unopened-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let (shared, drafts) = (dir.join("shared"), dir.join("drafts"));
        fs::create_dir_all(&shared).unwrap();
        fs::create_dir_all(&drafts).unwrap();
        let name = format!("tide-{}.md", std::process::id());
        let path = shared.join(&name);
        fs::write(&path, "the tide table\n").unwrap();
        fs::hard_link(&path, dir.join("second-name.md")).unwrap();
        // A write bit, and not this user's: the group's alone.
        fs::set_permissions(&path, fs::Permissions::from_mode(0o464)).unwrap();
        let left = |place: &Path| -> Vec<String> {
            fs::read_dir(place)
                .unwrap()
                .filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.contains(&name) && n.ends_with(TEMP_ENDING))
                .collect()
        };
        let check = |what: &str, spare: Option<&Path>| {
            let err = write_bytes_with_model(&path, None, spare, |file| file.write_all(b"new\n"))
                .expect_err(what);
            assert_eq!(err.kind(), io::ErrorKind::PermissionDenied, "{what}");
            assert!(
                err.to_string().starts_with(&format!("{name}: ")),
                "{what}: {err}"
            );
            assert!(
                err.get_ref()
                    .and_then(|e| e.downcast_ref::<OldTextKept>())
                    .is_none(),
                "{what}"
            );
            assert_eq!(fs::read_to_string(&path).unwrap(), "the tide table\n");
            for place in [&shared, &drafts, &std::env::temp_dir()] {
                assert!(left(place).is_empty(), "{what}: {:?}", left(place));
            }
        };
        // With a second name the file is written in place wherever it is.
        check("a file with two names", Some(&drafts));
        fs::remove_file(dir.join("second-name.md")).unwrap();
        fs::set_permissions(&shared, fs::Permissions::from_mode(0o555)).unwrap();
        check("a folder that takes no new file", Some(&drafts));
        check("the same, with no drafts folder", None);

        fs::set_permissions(&shared, fs::Permissions::from_mode(0o755)).ok();
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn scratch_buffer_is_empty_and_unnamed() {
        let b = Buffer::scratch();
        assert_eq!(b.path(), None);
        assert_eq!(b.char_count(), 0);
        // An empty document still reports one (empty) line.
        assert_eq!(b.line_count(), 1);
        assert_eq!(b.line(0).as_deref(), Some(""));
        assert_eq!(b.display_name(), "[scratch]");
        assert!(!b.is_modified());
    }

    #[test]
    fn from_text_splits_into_lines_without_trailing_newline() {
        let b = Buffer::from_text("第一行\n第二行\n");
        assert_eq!(b.line(0).as_deref(), Some("第一行"));
        assert_eq!(b.line(1).as_deref(), Some("第二行"));
        assert_eq!(b.text(), "第一行\n第二行\n");
    }

    #[test]
    fn insert_and_remove_mark_modified_and_edit_by_char_index() {
        let mut b = Buffer::from_text("你好世界");
        assert!(!b.is_modified());

        // Insert "，" (a char) after "你好" (index 2, in chars).
        b.insert(2, "，").expect("the fixture buffer is writable");
        assert_eq!(b.text(), "你好，世界");
        assert!(b.is_modified());

        // Remove the inserted comma again.
        b.remove(2..3).expect("the fixture buffer is writable");
        assert_eq!(b.text(), "你好世界");
    }

    #[test]
    fn save_writes_atomically_and_clears_modified() {
        let mut path = tmp();
        path.push(format!("yumete-buf-save-{}.txt", std::process::id()));

        let mut b = Buffer::open(&path).expect("open (creates empty buffer)");
        b.insert(0, "草稿\n")
            .expect("the fixture buffer is writable");
        assert!(b.is_modified());

        b.save(true).expect("save");
        assert!(!b.is_modified());
        assert_eq!(fs::read_to_string(&path).unwrap(), "草稿\n");

        fs::remove_file(&path).ok();
    }

    #[test]
    fn a_recovery_copy_survives_a_crash_and_is_cleared_by_a_save() {
        let dir = tmp().join(format!("yumete-swap-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("chapter.md");
        fs::write(&path, "第一稿\n").unwrap();

        let mut b = Buffer::open(&path).unwrap();
        b.insert(0, "改了：")
            .expect("the fixture buffer is writable");
        b.write_swap().unwrap();
        // 每個進程寫自己那一個名字（按 pid 分家）。
        let swap = b.recovery_copy().expect("a copy was written").to_path_buf();
        assert_eq!(
            swap.file_name().unwrap().to_string_lossy(),
            format!(".chapter.md.{}.yumete-swp", std::process::id())
        );
        assert!(swap.exists());

        // A fresh session over the same file finds the newer draft waiting.
        let reopened = Buffer::open(&path).unwrap();
        assert_eq!(reopened.recovered_draft(), Some("改了：第一稿\n"));

        // Saving makes the document the draft, so nothing is left to recover.
        b.save(true).unwrap();
        assert!(!swap.exists());
        assert!(Buffer::open(&path).unwrap().recovered_draft().is_none());

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn the_session_after_a_crash_still_keeps_a_draft() {
        // **The run that most needs a recovery copy is not left without one**
        // (#305). Refusing to write over a draft nobody has recovered is right;
        // refusing to write at all is not: crash once, reopen, work all day,
        // crash again — and the day is gone.
        let dir = tmp().join(format!("yumete-after-crash-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("chapter.md");
        fs::write(&path, "第一稿\n").unwrap();

        // A crash left this behind, newer than the document.
        let left = dir.join(".chapter.md.yumete");
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(&left, "崩潰前寫的\n").unwrap();

        let mut b = Buffer::open(&path).unwrap();
        assert_eq!(b.recovered_draft(), Some("崩潰前寫的\n"));
        b.insert(0, "今天的：").expect("writable");
        b.write_swap().unwrap();

        // The crashed session's work is untouched…
        assert_eq!(fs::read_to_string(&left).unwrap(), "崩潰前寫的\n");
        // …and this session's is on disk too, under a name of its own.
        let mine = dir.join(format!(".chapter.md.{}.yumete-swp", std::process::id()));
        assert!(mine.exists(), "this session keeps a draft of its own");
        assert_eq!(fs::read_to_string(&mine).unwrap(), "今天的：第一稿\n");

        // A save clears only what this session wrote.
        b.save(true).unwrap();
        assert!(!mine.exists());
        assert!(left.exists(), "somebody else's unrecovered work stays");

        fs::remove_dir_all(&dir).ok();
    }

    /// **打過字又清空的那一份不留草稿**。
    ///
    /// `is_modified` 照樣是真，只問它的話每一趟都寫一個 0 字節的檔，下一次開編輯器
    /// 就報「有 1 份没存的草稿」——而取回來的是一張白紙。
    #[test]
    fn an_empty_scratch_buffer_keeps_no_draft() {
        let dir = tmp().join(format!("yumete-blank-draft-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("fixture dir");
        let draft = dir.join("scratch-1-1.yumete");

        let mut b = Buffer::scratch();
        b.keep_drafts_at(draft.clone());
        b.insert(0, "一句話").expect("typed");
        b.write_swap().expect("swap");
        assert!(draft.exists(), "打了字就留一份：{draft:?}");

        // 清空它：草稿跟着走，盤上不留一個空檔。
        let all = b.text().chars().count();
        b.remove(0..all).expect("emptied");
        assert_eq!(b.text(), "", "真的空了");
        b.write_swap().expect("swap");
        assert!(!draft.exists(), "空了就不留：{draft:?}");

        // **有名字的那一份清空了仍舊留**——那是「我把整章删了」，最該留副本。
        let chapter = dir.join("ch1.md");
        fs::write(&chapter, "一章\n").expect("write");
        let mut named = Buffer::open(&chapter).expect("open");
        let all = named.text().chars().count();
        named.remove(0..all).expect("emptied");
        named.write_swap().expect("swap");
        assert!(
            named.wrote_at.as_ref().is_some_and(|p| p.exists()),
            "有名字的留着"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_sessions_on_one_chapter_do_not_overwrite_each_others_drafts() {
        // Ownership was a `bool` inside a process, and the second process
        // cannot see a field: both wrote the same path, and whichever ticked
        // last won (#305).
        let dir = tmp().join(format!("yumete-two-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("shared.md");
        fs::write(&path, "底稿\n").unwrap();

        let mut a = Buffer::open(&path).unwrap();
        a.pretend_to_be_session("900001");
        a.insert(0, "甲").expect("writable");
        a.write_swap().unwrap();

        // B opens while A's draft is already there.
        let mut b = Buffer::open(&path).unwrap();
        b.pretend_to_be_session("900002");
        b.insert(0, "乙").expect("writable");
        b.write_swap().unwrap();

        let ja = dir.join(".shared.md.900001.yumete-swp");
        let yi = dir.join(".shared.md.900002.yumete-swp");
        assert_eq!(
            fs::read_to_string(&ja).unwrap(),
            "甲底稿\n",
            "A's draft is still A's"
        );
        assert_eq!(fs::read_to_string(&yi).unwrap(), "乙底稿\n");

        // Warning: **而且 `:w` 只拿走自己那一份**。這是當初
        // 報上來的那條——甲按一下存檔，乙没存的工作連救命稿都没有了，實測 6/6。
        a.save(true).unwrap();
        assert!(!ja.exists(), "甲存檔，拿走的是甲自己那一份");
        assert_eq!(fs::read_to_string(&yi).unwrap(), "乙底稿\n", "乙的保險還在");

        fs::remove_dir_all(&dir).ok();
    }

    /// **A running yumete's copy is not offered**: a second
    /// session offered it as crashed work, and `d` deleted the live one's only
    /// copy. Here the parent process (the test runner) stands in for it.
    #[cfg(unix)]
    #[test]
    fn a_live_sessions_draft_is_not_offered() {
        let dir = tmp().join(format!("yumete-live-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ch.md");
        fs::write(&path, "底稿\n").unwrap();
        let alive = unsafe { libc::getppid() };
        fs::write(dir.join(format!(".ch.md.yumete.{alive}")), "活着那一份\n").unwrap();
        assert!(Buffer::open(&path).unwrap().recovered_draft().is_none());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_draft_kept_under_a_name_of_its_own_is_still_found() {
        // If the *second* session is the one that crashes, its copy is the only
        // place its work is — so recovery has to look past the canonical name.
        let dir = tmp().join(format!("yumete-pid-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ch.md");
        fs::write(&path, "底稿\n").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(dir.join(".ch.md.yumete.909999"), "第二個 session 的\n").unwrap();

        assert_eq!(
            Buffer::open(&path).unwrap().recovered_draft(),
            Some("第二個 session 的\n")
        );

        // A neighbour whose suffix is not a process id is not a recovery copy.
        fs::remove_file(dir.join(".ch.md.yumete.909999")).unwrap();
        fs::write(dir.join(".ch.md.yumete.bak"), "手裏留的一份\n").unwrap();
        assert!(Buffer::open(&path).unwrap().recovered_draft().is_none());

        fs::remove_dir_all(&dir).ok();
    }

    /// **別人崩掉留下的那一份，我存一次檔不該把它埋掉**，會丟字。
    ///
    /// 「比盤上那一份新纔算數」對的是自己這一輪的草稿；別的進程崩掉留下的是没
    /// 人救過的活兒，和我什麼時候存檔没有關係。
    #[test]
    fn another_sessions_draft_survives_my_save() {
        let dir = tmp().join(format!("yumete-others-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.md");

        // 別人（pid 999999）崩掉留下的一份，然後我這邊存了檔——檔比草稿新。
        fs::write(dir.join(".a.md.yumete.999999"), "甲的工作\n").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(&path, "盤上原文\n").unwrap();
        let buffer = Buffer::open(&path).unwrap();
        assert_eq!(
            buffer.recovered_draft(),
            Some("甲的工作\n"),
            "別人那一份照舊提得出來"
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_stale_recovery_copy_is_not_offered() {
        let dir = tmp().join(format!("yumete-stale-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("note.txt");

        // A copy written *before* the document is the residue of a session that
        // ended properly; the file on disk is the newer text.
        fs::write(dir.join(".note.txt.yumete"), "舊的\n").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(&path, "新的\n").unwrap();
        assert!(Buffer::open(&path).unwrap().recovered_draft().is_none());

        // An unnamed buffer has nowhere to keep one, and asks for nothing.
        assert!(Buffer::scratch().swap_path().is_none());
        assert!(Buffer::scratch().write_swap().is_ok());

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_byte_order_mark_is_not_the_first_character_of_the_book() {
        let dir = tmp().join(format!("yumete-bom-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bom.txt");
        fs::write(
            &path,
            b"\xef\xbb\xbf\xe7\xac\xac\xe4\xb8\x80\xe6\xae\xb5\xe3\x80\x82",
        )
        .unwrap();

        // Kept, the mark is an invisible first character: `gg` parks the cursor
        // on something that is not there, and it takes a slot on the page.
        let b = Buffer::open(&path).unwrap();
        assert_eq!(b.text(), "第一段。");

        fs::remove_dir_all(&dir).ok();
    }

    /// **A Big5 manuscript opens as Big5, and goes back as Big5**, rather than
    /// being refused with a hint to convert it.
    #[test]
    fn a_big5_manuscript_opens_and_saves_as_it_came() {
        use crate::encoding::{BIG5, UTF_8};
        let dir = tmp().join(format!("yumete-big5-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("old.txt");
        let text =
            "清晨的霧氣還沒有散去，小鎮的石板路上已經有了行人。\r\n賣豆漿的攤子冒着熱氣。\r\n";
        let bytes = BIG5.encode(text).0.into_owned();
        fs::write(&path, &bytes).unwrap();

        let mut b = Buffer::open(&path).unwrap();
        assert_eq!(b.encoding(), BIG5);
        assert_eq!(b.text(), text);
        // Opening and saving is not an edit: the bytes come back as they were,
        // line endings and all.
        b.save_forcing(true, true).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
        assert!(
            !b.changed_underneath(),
            "what was written reads back the same"
        );

        // 简 has no Big5 code: the save stops before the disk is touched, and
        // says where.
        b.insert(0, "简").unwrap();
        let err = b.save(true).unwrap_err();
        let found = err
            .get_ref()
            .and_then(|e| e.downcast_ref::<crate::encoding::Unencodable>())
            .expect("the error says which character");
        assert_eq!(found.first, (1, 1, '简'));
        assert_eq!(fs::read(&path).unwrap(), bytes, "the file is untouched");

        // Saved as UTF-8 instead, it holds it.
        b.set_encoding(UTF_8);
        b.save(true).unwrap();
        assert!(String::from_utf8(fs::read(&path).unwrap())
            .unwrap()
            .starts_with("简清晨"));

        fs::remove_dir_all(&dir).ok();
    }

    /// **Notepad's 「Unicode」 file and a long EUC-KR one** open in their own
    /// encoding and an open-and-save gives back the same bytes, the UTF-16
    /// mark included.
    #[test]
    fn utf16_and_euc_files_open_and_save_as_they_came() {
        use crate::encoding::{EUC_KR, UTF_16LE};
        let dir = tmp().join(format!("yumete-utf16-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let utf16 = crate::encoding::encode(UTF_16LE, "清晨的雾气还没有散去。\r\nfirst line\r\n");
        let euc = EUC_KR
            .encode("아침 안개가 아직 걷히지 않았는데 작은 마을의 돌길에는 벌써 사람들이 걷고 있었다.\n")
            .0
            .into_owned();
        for (file, bytes, encoding) in [
            ("notepad.txt", utf16, UTF_16LE),
            ("old-ko.txt", euc, EUC_KR),
        ] {
            let path = dir.join(file);
            fs::write(&path, &bytes).unwrap();
            let mut b = Buffer::open(&path).unwrap();
            assert_eq!(b.encoding(), encoding, "{file}");
            assert!(!b.text().starts_with('\u{feff}'), "the mark is not text");
            b.save_forcing(true, true).unwrap();
            assert_eq!(fs::read(&path).unwrap(), bytes, "{file}");
            assert!(
                !b.changed_underneath(),
                "{file}: what was written reads back the same"
            );
        }
        fs::remove_dir_all(&dir).ok();
    }

    /// Two characters cannot be told apart: the writer is asked, and the
    /// error names the candidates. Told, it opens.
    #[test]
    fn a_file_too_short_to_tell_is_asked_about() {
        use crate::encoding::{Undecided, BIG5};
        let dir = tmp().join(format!("yumete-short-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("short.txt");
        // 「第一段」 in Big5.
        fs::write(&path, b"\xb2\xc4\xa4\x40\xacq").unwrap();
        let Err(err) = Buffer::open(&path) else {
            panic!("three characters were guessed");
        };
        let asked = err
            .get_ref()
            .and_then(|e| e.downcast_ref::<Undecided>())
            .expect("the writer is asked");
        assert!(asked.candidates.contains(&BIG5), "{:?}", asked.candidates);
        let b = Buffer::open_as(&path, Some(BIG5)).unwrap();
        assert_eq!(b.text(), "第一段");
        // A file that is none of the three is still refused.
        fs::write(&path, b"caf\xe9").unwrap();
        let Err(err) = Buffer::open(&path) else {
            panic!("Latin-1 was opened");
        };
        assert!(err
            .get_ref()
            .and_then(|e| e.downcast_ref::<Undecided>())
            .is_none());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn save_without_path_errors() {
        let mut b = Buffer::scratch();
        let err = b.save(true).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }
    /// **一份檔只許有一個名字**。
    ///
    /// `yumete src/main.rs` 存成 `src/main.rs` 的話，`lsp::uri_of` 只在前面貼
    /// `file://`——發給服務器的是 `file:///src/main.rs`，一個不存在的檔，於是整個
    /// LSP 靜靜地什麼都不說。
    #[test]
    fn a_file_opened_by_a_relative_path_still_knows_where_it_is() {
        let dir = tmp().join(format!("yumete-relpath-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).unwrap();
        fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();

        let here = std::env::current_dir().unwrap();
        std::env::set_current_dir(&dir).unwrap();
        let opened = Buffer::open("src/main.rs");
        std::env::set_current_dir(&here).unwrap();
        let buffer = opened.unwrap();

        let path = buffer.path().expect("有檔名");
        assert!(path.is_absolute(), "相對路徑要絕對化：{}", path.display());
        assert!(path.ends_with("src/main.rs"), "{}", path.display());
        assert!(
            crate::lsp::uri_of(path).contains("src/main.rs"),
            "發給服務器的 uri 要指得到那個檔"
        );
        assert!(
            !crate::lsp::uri_of(path).starts_with("file:///src/main.rs"),
            "從前發的是這個——一個根本不存在的檔"
        );

        fs::remove_dir_all(&dir).ok();
    }

    /// **pid 撞號不許蓋掉那一份没人撿的草稿**。
    ///
    /// 重啓之後 pid 從小號重發，於是這一輪的名字正好是上一回崩掉那一份的名字。
    #[test]
    fn a_reused_pid_moves_the_unclaimed_draft_aside_instead_of_writing_over_it() {
        let dir = tmp().join(format!("yumete-pidclash-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("f.md");
        fs::write(&file, "base text\n").unwrap();

        // 上一回崩掉那一份，名字綴的正好是**這一輪**的 pid。
        let first = Buffer::open(&file).unwrap();
        let clash = first.session_swap_path().unwrap();
        fs::write(&clash, "CRASHED WORK nobody has picked up\n").unwrap();

        // 這一輪開同一個檔：那一份被端出來（還没撿），然後打字、寫救命稿。
        let mut now = Buffer::open(&file).unwrap();
        assert_eq!(
            now.recovered_draft().map(str::to_string),
            Some("CRASHED WORK nobody has picked up\n".to_string())
        );
        let _ = now.insert(0, "NEW-");
        now.write_swap().unwrap();

        // 崩的那一回的字還在，只是換了個名字；而且還端得出來。
        assert!(
            fs::read_to_string(&clash).unwrap().starts_with("NEW-"),
            "自己那一份寫在原名上"
        );
        let moved = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .find(|p| fs::read_to_string(p).is_ok_and(|t| t.starts_with("CRASHED")));
        assert!(moved.is_some(), "没人撿的那一份被蓋掉了");
        assert_eq!(now.pending_swap.as_deref(), moved.as_deref());
        let again = Buffer::open(&file).unwrap();
        assert!(
            again.recovered_draft().is_some(),
            "挪過去之後下一次開檔還找得到"
        );

        fs::remove_dir_all(&dir).ok();
    }

    /// The recovery copy's name: the session's number, then
    /// `.yumete-swp`, so `*.yumete-swp` ignores every copy and nothing else.
    /// Copies under the two older names are still found; a file beside the
    /// chapter that only looks like one is not.
    #[test]
    fn recovery_copies_end_in_their_own_word_and_old_names_are_still_read() {
        let dir = tmp().join(format!("yumete-draftnames-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ch.md");
        fs::write(&path, "正文\n").unwrap();
        let mut b = Buffer::open(&path).unwrap();
        b.insert(0, "改").expect("writable");
        b.write_swap().unwrap();
        let name = b
            .recovery_copy()
            .unwrap()
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert_eq!(name, format!(".ch.md.{}.yumete-swp", std::process::id()));
        assert_eq!(
            draft_tag(&name, "ch.md"),
            Some(&*std::process::id().to_string())
        );
        assert_eq!(
            draft_tag(".ch.md.yumete.4321", "ch.md"),
            Some("4321"),
            "the older spelling"
        );
        assert_eq!(
            draft_tag(".ch.md.bak.yumete-swp", "ch.md"),
            None,
            "digits only"
        );
        assert_eq!(
            draft_tag(".other.md.4321.yumete-swp", "ch.md"),
            None,
            "another file's"
        );
        b.clear_swap();

        // A crashed session's copy under the new name is offered; so is one
        // under the old numbered name.
        for left in [".ch.md.999991.yumete-swp", ".ch.md.yumete.999992"] {
            let at = dir.join(left);
            fs::write(&at, "沒存的\n").unwrap();
            let again = Buffer::open(&path).unwrap();
            assert_eq!(again.recovered_draft(), Some("沒存的\n"), "{left}");
            fs::remove_file(&at).unwrap();
        }

        // A save's temporary file is named for the file and ends in its own word.
        let temp = temp_path_for(&path);
        let temp = temp.file_name().unwrap().to_string_lossy();
        assert!(
            temp.starts_with(".ch.md.") && temp.ends_with(TEMP_ENDING),
            "{temp}"
        );
        fs::remove_dir_all(&dir).ok();
    }

    /// **還活着的那個進程留下的草稿不許刪**。
    #[test]
    fn a_draft_whose_owner_is_still_running_is_not_an_orphan() {
        use std::path::Path;
        let me = std::process::id();
        // 自己不算「別人還在跑」——自己那一份走的是別的路。
        assert!(!owner_still_running(Path::new(&format!(
            ".a.md.yumete.{me}"
        ))));
        // **起一個真的子進程，問它，殺掉它，再問一次。**
        //
        // Warning: **不問 `getppid`**：那是 unix 獨有的問法，Windows 上這一半就驗不
        // 到。用一個兩邊都能起、而且**兩個方向都驗**的寫法：活着要說活着，收屍之後
        // 要說走了。
        //
        // 子進程是一個等在 stdin 上的殼（unix 的 `sh`、Windows 的 `cmd`）：管子在
        // 我們手裏不關，它就一直等，所以問得到。
        let shell = match cfg!(windows) {
            true => "cmd",
            false => "sh",
        };
        let mut child = std::process::Command::new(shell)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("一個等在 stdin 上的殼");
        let pid = child.id();
        assert!(
            owner_still_running(Path::new(&format!(".a.md.yumete.{pid}"))),
            "pid {pid} 明明在跑"
        );
        assert!(
            owner_still_running(Path::new(&format!("scratch-{pid}-3.yumete"))),
            "没檔名那一種的名字也要認得出 pid"
        );
        // The current names, the number before the ending.
        assert!(owner_still_running(Path::new(&format!(
            ".a.md.{pid}.yumete-swp"
        ))));
        assert!(owner_still_running(Path::new(&format!(
            "scratch-{pid}-3.yumete-swp"
        ))));
        let _ = child.kill();
        let _ = child.wait();
        assert!(
            !owner_still_running(Path::new(&format!(".a.md.yumete.{pid}"))),
            "收過屍了就不是「還在跑」"
        );
        // 認不出 pid 的名字、以及 #305 之前的老名字，照舊當「主人走了」。
        assert!(!owner_still_running(Path::new(".a.md.yumete")));
        assert!(!owner_still_running(Path::new("scratch-nope-1.yumete")));
    }

    /// A file name near the 255-byte limit still saves: the temporary's
    /// name is cut to fit (found in the review before 0.16.0).
    #[test]
    fn a_long_file_name_still_has_a_temporary_that_fits() {
        for name in ["a".repeat(250) + ".md", "\u{5377}".repeat(80) + ".md"] {
            let temp = temp_path_for(&std::path::Path::new("/tmp").join(&name));
            let len = temp.file_name().unwrap().len();
            assert!(len <= 255, "{len}");
            assert!(temp.to_string_lossy().ends_with(TEMP_ENDING));
        }
        let dir = std::env::temp_dir().join(format!("yumete-long-name-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a".repeat(225) + ".md");
        write_file_atomically(&path, "x\n").expect("saved");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "x\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// **A copy in the drafts directory is named for the file's whole
    /// path**, separators written `%`, so two books' `ch1.md` never share
    /// one; a path too long for one file name keeps its tail behind a hash.
    /// The verbatim form Windows gives a canonical path makes the same name
    /// as the plain one: `?` cannot be in a file name.
    #[test]
    fn a_verbatim_windows_path_names_its_copy_as_the_plain_one() {
        assert_eq!(
            plain_spelling(Path::new(r"\\?\C:\Users\a\ch1.md")),
            r"C:\Users\a\ch1.md"
        );
        assert_eq!(
            plain_spelling(Path::new(r"\\?\UNC\host\share\ch1.md")),
            r"\\host\share\ch1.md"
        );
        assert_eq!(
            plain_spelling(Path::new("/home/a/ch1.md")),
            "/home/a/ch1.md"
        );
        assert_eq!(
            copy_stem(Path::new(r"\\?\C:\Users\a\ch1.md")),
            copy_stem(Path::new(r"C:\Users\a\ch1.md"))
        );
    }

    #[test]
    fn a_copy_in_the_drafts_directory_is_named_for_the_whole_path() {
        let dir = Path::new("/drafts");
        let at = draft_path_for(Path::new("/home/a/book/ch1.md"), "4321", Some(dir)).unwrap();
        assert_eq!(at, dir.join("%home%a%book%ch1.md.4321.yumete-swp"));
        let other = draft_path_for(Path::new("/home/a/notes/ch1.md"), "4321", Some(dir)).unwrap();
        assert_ne!(at, other);
        assert_eq!(
            copy_stem(Path::new(r"C:\Users\a\ch1.md")),
            "C%%Users%a%ch1.md"
        );
        let stem = copy_stem(Path::new("/home/a/book/ch1.md"));
        assert_eq!(
            copy_tag("%home%a%book%ch1.md.4321.yumete-swp", &stem),
            Some("4321")
        );
        assert_eq!(
            copy_tag("%home%a%book%ch1.md.bak.yumete-swp", &stem),
            None,
            "digits only"
        );
        assert_eq!(
            copy_tag("%home%a%book%ch1.md.x.4321.yumete-swp", &stem),
            None,
            "another file's"
        );
        assert_eq!(
            any_copy_tag("%home%a%book%ch1.md.4321.yumete-swp"),
            Some("4321")
        );
        assert_eq!(any_copy_tag(".ch1.md.yumete.4321"), Some("4321"));

        let deep: PathBuf = (0..40).fold(PathBuf::from("/"), |p, n| p.join(format!("第{n}卷")));
        let long = deep.join("終章.md");
        let name = draft_path_for(&long, "4294967295000", Some(dir)).unwrap();
        let name = name.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.len() <= 255, "{}", name.len());
        assert!(name.ends_with("終章.md.4294967295000.yumete-swp"), "{name}");
        let twin = deep.join("..").join("終章.md");
        assert_ne!(
            copy_stem(&long),
            copy_stem(&twin),
            "the hash tells two long paths apart"
        );
        assert_eq!(copy_tag(&name, &copy_stem(&long)), Some("4294967295000"));
    }
}
