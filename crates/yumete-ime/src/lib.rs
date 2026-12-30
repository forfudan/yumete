//! `yumete-ime` — the built-in Yume IME session (Feature #27, #31, #32).
//!
//! yumete embeds the `yume-core` engine directly, with no FFI, since both are
//! Rust. This crate wraps a `yume-core` [`Engine`] in an [`ImeSession`] that the
//! editor drives per keystroke while composing CJK in Insert mode, and loads a
//! scheme's compiled data tables from the data directory (Feature #32). It stays
//! UI-agnostic: it returns candidate and preedit data for the TUI to render.
//!
//! **Which files make up a data set is not decided here.** `yume_core::data_manifest`
//! is the one place that says so, precisely so every frontend stops keeping a
//! copy that quietly rots — see yume's `local/development.md` §4.1.1. This crate
//! walks that manifest, so when yume adds a table yumete picks it up with no
//! change beyond `scripts/build.sh`, which compiles the same list.
//!
//! Point yumete's data directory at the compiled artifacts (see
//! [`yumete_config::data_search_dirs`]); `scripts/build.sh` fills
//! `~/.local/share/yumete` from the sibling yume checkout. A data set built by an
//! older Yume will not load — the binary formats move with `yume-core` — so
//! recompile rather than copying an old `Resources` across. When the scheme's own
//! dictionary is missing the session still constructs but reports
//! [`ImeSession::available`] as `false`, so the editor falls back to plain input.

pub mod reading;
pub mod segment;
pub mod user_words;
#[cfg(test)]
mod user_words_tests;

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use yume_core::code_source::{self, SourceFiles};
use yume_core::commit_strategy::CommitOverrides;
use yume_core::data_manifest;
use yume_core::division::DivisionTable;
use yume_core::division_infer::CustomDivisions;
use yume_core::key_bindings::KeyAction;
use yume_core::lexicon::Lexicon;
use yume_core::zigen::ZigenTable;
use yume_core::{
    custom_scheme, scheme_slots, AnnotationTable, Charset, CodeTable, CommentFields,
    CommentProfile, Engine, FluencyTable, UnigramTable, NAMED_CHARSETS,
};

pub use reading::{LazyReader, YumeReader};
pub use segment::YumeSegmenter;
pub use user_words::{Deleted, Held, ReadFile, UserWordRoots, WordList, WordRow};
pub use yume_core::engine::WordDisplayPrefs;
pub use yume_core::SingleCharMode;
pub use yume_core::{CharsetFilterMode, CharsetSortMode};
pub use yumete_config::{AnnotationMode, InlinePreedit, PanelDisplay};
// A frontend that reads [`DataProblem`] has to be able to name its `kind`, and
// it has no yume-core of its own.
pub use yume_core::data_manifest::{DataFile, DataKind};
pub use yume_core::CommitStrategy;
pub use yume_core::DisplayMode;
// The key table and the lone-tap detector are yume's. Re-exported rather than
// re-modelled so the TUI drives the same state machine the other frontends do.
pub use yume_core::key_bindings::{FuncKey, ModifierTap};

/// One input scheme (方案), named by its tag.
///
/// **A tag, not a variant per scheme** (#169). The four 宇浩 schemes and 拼音
/// are what a build with no scheme files finds, but they are a fallback and not
/// a definition: a `schemes/<tag>.toml` in any data directory is a scheme too,
/// and yume-core ships 冰雪四拼 and 三拼 that way. The
/// tag is `&'static str` because the command table it feeds is `&'static`; a
/// found tag is leaked once, at discovery, and there are single digits of them.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Scheme(&'static str);

/// What [`discover`] found, or `None` while nothing has looked.
///
/// `None` and `Some(empty)` are different answers: the first means no directory
/// was ever scanned (a unit test, a `--help` run) and the built-in five stand;
/// the second means a directory was scanned and holds no scheme file, which is
/// most installs and also stands. Only a non-empty find replaces them.
static FOUND: std::sync::OnceLock<Vec<(&'static str, String)>> = std::sync::OnceLock::new();

/// One 自定義方案 the writer imported into yume, as [`discover_slots`] found it.
///
/// **Not a scheme file, and no manifest names it.** A 自定義方案 is compiled by
/// yume into a slot directory of its own — `custom.ytab`, `custom.yzg`, the
/// derived `custom.ycdv`, and `custom.yscm` for its parameters — and
/// `yume_core::data_manifest` answers nothing about it on purpose: the manifest
/// is the *factory* data set, and a slot is the writer's. So the tables are
/// named by absolute path (see [`slot_data_set`]) and the parameters come from
/// the slot's own manifest, the way yume's own frontends read them.
#[derive(Clone, Debug)]
struct Slot {
    /// `custom.a1b2c3d4` — `yume_core::scheme_slots::tag_for` decides the shape.
    tag: &'static str,
    /// The 方案名 the writer gave it, which is the only name it has: the tag is
    /// eight hex digits nobody chose.
    name: String,
    /// The slot directory, holding the four compiled artifacts.
    dir: PathBuf,
    /// The parameters `custom.yscm` holds — 最大碼長, 終止鍵, 反查引導鍵, the
    /// two 隱藏 ticks, and the rest. Kept from the scan rather than read again
    /// at load time: `scheme_slots::list` would not have listed the slot at
    /// all if this had not parsed, so a second read can only agree, and a
    /// scheme whose parameters went missing between the two would silently
    /// fall back to the engine's defaults — a 最大碼長 of the wrong length is
    /// not a thing a writer would ever guess at.
    manifest: custom_scheme::Manifest,
}

/// The 自定義方案 found, or `None` while nothing has looked.
static SLOTS: std::sync::OnceLock<Vec<Slot>> = std::sync::OnceLock::new();

/// Under a data directory, where yume keeps its slots.
///
/// Three, because yume keeps them in different places: macOS in `installed/`,
/// Windows in `data/custom/`, and an installation older than 方案管理
/// has a bare `custom/` holding one scheme with no slot directory at all (that
/// last is `scheme_slots::migrate`'s business, and it is listed here only so a
/// yumete that meets it before yume does still finds nothing rather than
/// finding the wrong thing).
const SLOT_ROOTS: [&str; 3] = ["installed", "data/custom", "custom"];

/// The slots found, or an empty list while nothing has looked.
fn slots() -> &'static [Slot] {
    SLOTS.get().map(Vec::as_slice).unwrap_or(&[])
}

/// The slot a scheme names, if it is one.
fn slot_of(scheme: Scheme) -> Option<&'static Slot> {
    slots().iter().find(|s| s.tag == scheme.0)
}

/// The schemes a build knows when no scheme file has been found.
const BUILT_IN: [Scheme; 5] = [
    Scheme::LINGMING,
    Scheme::XINGCHEN,
    Scheme::QINGYUN,
    Scheme::RIYUE,
    Scheme::PINYIN,
];

impl Scheme {
    /// 靈明 — the default shape scheme.
    pub const LINGMING: Scheme = Scheme("lingming");
    /// 星陳 — shape scheme.
    pub const XINGCHEN: Scheme = Scheme("xingchen");
    /// 卿雲 — shape scheme.
    pub const QINGYUN: Scheme = Scheme("qingyun");
    /// 日月 — shape scheme.
    pub const RIYUE: Scheme = Scheme("riyue");
    /// 拼音 — the phonetic, fluency-only scheme.
    pub const PINYIN: Scheme = Scheme("pinyin");

    /// **出廠那五家給人看的名字**。
    ///
    /// 和 [`Scheme::from_tag`] 認的那幾個中文名是同一組字。裝好的數據在手的時候
    /// `data_manifest::factory_scheme_name` 也答得出來——可問這一支的那個場合
    /// （`:yume-where` 報出廠自帶的碼表）**正是一臺什麼都沒裝的機器**，那一頭回
    /// 的是空。方案名是專名，各語言同形，所以擺在這裏不經過文案表。
    ///
    /// 使用者自己裝的方案不在此列：它的名字寫在它自己那個槽的 `custom.yscm` 裏。
    pub fn factory_name(self) -> Option<&'static str> {
        Some(match self {
            Scheme::LINGMING => "靈明",
            Scheme::XINGCHEN => "星陳",
            Scheme::QINGYUN => "卿雲",
            Scheme::RIYUE => "日月",
            Scheme::PINYIN => "宇浩拼音",
            _ => return None,
        })
    }

    /// Every scheme, in menu order: what was shipped, then what the writer
    /// imported.
    ///
    /// **自定義方案 come last, always**, however many there are — the same order
    /// yume's own ⌃⇧N cycle uses. They are appended rather than merged because
    /// they are found a different way and sorted by a different key: a factory
    /// scheme's place is its author's 系列 and index, a slot's is the moment it
    /// was created.
    pub fn all() -> Vec<Scheme> {
        let mut all: Vec<Scheme> = match FOUND.get() {
            Some(found) if !found.is_empty() => found.iter().map(|(tag, _)| Scheme(tag)).collect(),
            _ => BUILT_IN.to_vec(),
        };
        all.extend(slots().iter().map(|s| Scheme(s.tag)));
        all
    }

    /// The canonical scheme tag understood by `yume-core`.
    pub fn tag(self) -> &'static str {
        self.0
    }

    /// This scheme's display name (方案名), when the scheme file gave one.
    ///
    /// Empty for a built-in: the name of a built-in comes from the engine once
    /// its tables are loaded ([`ImeSession::scheme_name`]), which is a better
    /// answer than any table here because it is the one the panel shows.
    pub fn found_name(self) -> &'static str {
        // A slot's name is **not** optional the way a built-in's is: its tag is
        // eight hex digits, so a menu that falls back to the tag shows the
        // writer a row they cannot read.
        if let Some(slot) = slot_of(self) {
            return slot.name.as_str();
        }
        FOUND
            .get()
            .into_iter()
            .flatten()
            .find(|(tag, _)| *tag == self.0)
            .map(|(_, name)| name.as_str())
            .unwrap_or("")
    }

    /// Whether this scheme decodes through a reading table rather than a 碼表.
    ///
    /// Asked of the tag rather than matched on, because a found 音碼 scheme —
    /// 冰雪四拼 is the first — is not a variant anything here can name. A
    /// scheme file says so itself; without one, 拼音 is the only phonetic
    /// scheme a build ships.
    pub fn is_phonetic(self) -> bool {
        // A found scheme says so itself: its file carries `kind`, and reading
        // that is one lookup rather than an inference from which files it
        // happens to ship. Only a scheme yume-core has no file for falls
        // through to the inference below.
        if let Some(kind) = data_manifest::factory_scheme_kind(self.0) {
            return kind == "yinma";
        }
        if self.0 == "pinyin" {
            return true;
        }
        let files = data_manifest::for_scheme(self.0);
        files.iter().all(|f| f.kind != DataKind::Table)
            && files.iter().any(|f| f.kind == DataKind::Reading)
    }

    /// Parse a scheme from a tag (canonical, found, or a common legacy alias).
    pub fn from_tag(tag: &str) -> Option<Scheme> {
        let tag = tag.trim().to_ascii_lowercase();
        let canonical = match tag.as_str() {
            "ling" | "靈明" => "lingming",
            "xing" | "星陳" => "xingchen",
            "qing" | "卿雲" => "qingyun",
            "日月" => "riyue",
            "宇浩拼音" | "拼音" => "pinyin",
            other => other,
        };
        // `canonical` is lower-cased and a found tag need not be: comparing
        // raw would refuse `Snow-Sipin` while accepting `snow-sipin`.
        Scheme::all()
            .into_iter()
            .find(|s| s.0.eq_ignore_ascii_case(canonical))
    }

    /// The scheme to fall back on when nobody named one that exists.
    ///
    /// The **first installed** scheme, not 靈明 — a build that ships only 冰雪
    /// has no 靈明 to fall back to, and naming one that is not there is how a
    /// startup ends up with a scheme the menu cannot even show. `all()` is
    /// never empty (it is the built-in five when nothing was found), so the
    /// last resort here is unreachable rather than a real answer.
    pub fn first() -> Scheme {
        Scheme::all().first().copied().unwrap_or(Scheme::LINGMING)
    }

    /// The next scheme, cycling in menu order.
    ///
    /// A scheme that is not on the list — the one a `:yume-scheme` held across
    /// a directory that stopped shipping it — starts the cycle rather than
    /// continuing it, so ⌃⇧N lands on the first installed scheme instead of
    /// the second.
    pub fn next(self) -> Scheme {
        let all = Scheme::all();
        match all.iter().position(|&s| s == self) {
            Some(idx) => all[(idx + 1) % all.len()],
            None => all[0],
        }
    }
}

/// Scan `dirs` for scheme files and make what is there the scheme list (#169).
///
/// A scheme file is `<dir>/schemes/<tag>.toml`. Each is handed to yume-core,
/// which parses it, keeps the last one under a given tag (so a user directory
/// shadows the shipped file, the old Rime rule) and sorts the result into menu
/// order — 系列 first, then the scheme’s own index, then the name.
///
/// **Nothing found leaves everything alone**, deliberately: `factory_lists()`
/// in yume-core answers `Some(false)` for a tag that is *not* on a list that
/// exists, and refuses it. Registering a half-populated directory would take
/// away 拼音 from an install whose only scheme file happens to be 靈明's.
///
/// Called once, at startup, before the first line is drawn. Answers how many
/// were taken.
pub fn discover(dirs: &[PathBuf]) -> usize {
    if FOUND.get().is_some() {
        return FOUND.get().map(Vec::len).unwrap_or(0) + slots().len();
    }
    let mut files: Vec<PathBuf> = Vec::new();
    // Last directory first: `add_factory_scheme` lets a later file win, and the
    // search order runs from the most specific directory to the least.
    for dir in dirs.iter().rev() {
        let Ok(entries) = std::fs::read_dir(dir.join("schemes")) else {
            continue;
        };
        let mut here: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("toml"))
            })
            .collect();
        here.sort();
        files.extend(here);
    }
    let mut taken = 0;
    // **The carried schemes first**, so a file on disk, read after them, wins.
    if let Some(c) = CARRIED.get() {
        for name in (c.names)() {
            let Some(text) = name
                .strip_prefix("schemes/")
                .filter(|n| n.ends_with(".toml"))
                .and_then(|_| (c.file)(name))
                .and_then(|b| String::from_utf8(b).ok())
            else {
                continue;
            };
            if data_manifest::add_factory_scheme(&text) {
                taken += 1;
            }
        }
    }
    for file in &files {
        if let Ok(text) = std::fs::read_to_string(file) {
            if data_manifest::add_factory_scheme(&text) {
                taken += 1;
            }
        }
    }
    let list: Vec<(&'static str, String)> = match taken {
        0 => Vec::new(),
        _ => data_manifest::shipped_schemes()
            .into_iter()
            .map(|tag| {
                let name = data_manifest::factory_scheme_name(&tag).unwrap_or_default();
                (&*Box::leak(tag.into_boxed_str()), name)
            })
            .collect(),
    };
    // Nothing was taken — no file, or every file refused — so forget them
    // entirely rather than leaving yume-core with a list that half-answers.
    // A refused file is the dangerous half: yume-core would hold a list that
    // exists and is missing everything, and `factory_lists()` answers
    // `Some(false)` to every tag on it.
    if taken == 0 {
        data_manifest::reset_factory_schemes();
    }
    let len = list.len();
    let _ = FOUND.set(list);
    len + discover_slots(dirs)
}

/// Scan `dirs` for the 自定義方案 the writer imported into yume, and make what
/// is there part of the scheme list. Answers how many were found.
///
/// **A slot is not a scheme file, so the scan above cannot see it.** yume
/// compiles an imported 碼表 into a directory named by eight hex digits, under
/// one of [`SLOT_ROOTS`], and writes its parameters into a `custom.yscm` beside
/// the tables — not a `schemes/<tag>.toml`, and not in a form
/// `data_manifest::add_factory_scheme` would parse. So the two halves of yume's
/// scheme list are found two ways, and this is the second: `scheme_slots::list`
/// is the core's own answer to 「哪些槽位裝得起來」, including the test that a
/// half-written import stays invisible rather than showing as a nameless row.
///
/// Nothing is registered with yume-core. A slot's tag is deliberately *not* on
/// any factory list — `data_manifest::for_scheme` answers empty for it, which is
/// correct — and everything that would have come off the manifest comes off the
/// slot instead: its files from [`slot_data_set`], its parameters from its own
/// manifest at load time.
fn discover_slots(dirs: &[PathBuf]) -> usize {
    if SLOTS.get().is_some() {
        return slots().len();
    }
    let mut found: Vec<Slot> = Vec::new();
    for dir in dirs {
        for root in SLOT_ROOTS {
            let mut path = dir.clone();
            for part in root.split('/') {
                path.push(part);
            }
            for slot in scheme_slots::list(&path) {
                let tag = slot.tag();
                // The same slot reached twice — two data directories that are
                // the same place by different names, which `data_search_dirs`
                // already warns about — is one scheme, and the first way in
                // wins, because the search order runs from the most specific
                // directory to the least.
                if found.iter().any(|s| s.tag == tag) {
                    continue;
                }
                found.push(Slot {
                    tag: Box::leak(tag.into_boxed_str()),
                    name: slot.manifest.name.clone(),
                    dir: slot.dir,
                    manifest: slot.manifest,
                });
            }
        }
    }
    let len = found.len();
    let _ = SLOTS.set(found);
    len
}

/// A candidate as shown in the panel: the text plus its inline annotations.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Candidate {
    /// The candidate text (漢字 or word).
    pub text: String,
    /// The remaining-letters 下標 (completion hint), including a `␣` mark when an
    /// explicit Space is needed. Empty for an exact match.
    pub completion: String,
    /// The annotation, when a mode is on: the mode's fields, joined by
    /// [`ANNOTATION_SEPARATOR`]. [`Candidate::fields`] takes it apart.
    pub comment: String,
    /// The 陸臺港 (G/T/H) source tag, when applicable.
    pub source_tag: String,
    /// The 簡碼 (shortcut-code) hint (`=k` form), when applicable.
    pub simp_code: String,
}

/// What the engine joins an annotation's fields with (`AnnotationCommentator`'s
/// separator).
pub const ANNOTATION_SEPARATOR: &str = " · ";

impl Candidate {
    /// The annotation's fields, one each, so a panel too narrow for all of
    /// them can leave whole fields out rather than cut one in half.
    pub fn fields(&self) -> Vec<&str> {
        match self.comment.is_empty() {
            true => Vec::new(),
            false => self.comment.split(ANNOTATION_SEPARATOR).collect(),
        }
    }
}

/// **As many whole fields as fit in `room` cells**, joined as the engine
/// joins them, and `…` after them when some were left out.
///
/// Cut at a field, never inside one: `U+6C` says nothing, and the fields
/// come in the engine's order, 拆分 first, so what stays is what matters
/// most. When not even the first field fits, it is cut, with the `…`.
pub fn fit_fields(fields: &[&str], room: usize, width: impl Fn(&str) -> usize) -> String {
    let all = fields.join(ANNOTATION_SEPARATOR);
    if width(&all) <= room {
        return all;
    }
    let ellipsis = "…";
    let mut out = String::new();
    for field in fields {
        let next = match out.is_empty() {
            true => field.to_string(),
            false => format!("{out}{ANNOTATION_SEPARATOR}{field}"),
        };
        let tail = format!("{ANNOTATION_SEPARATOR}{ellipsis}");
        if width(&next) + width(&tail) > room {
            break;
        }
        out = next;
    }
    if out.is_empty() {
        // Not one whole field fits: the first, as far as it goes, never
        // between a character and a mark or selector that belongs to it.
        let mut cut = String::new();
        let mut more = String::new();
        for ch in fields.first().copied().unwrap_or("").chars() {
            let joins = matches!(ch as u32, 0x0300..=0x036F | 0x20D0..=0x20FF | 0xFE00..=0xFE0F | 0xE0100..=0xE01EF | 0x200D);
            if !joins && !more.is_empty() {
                if width(&more) + width(ellipsis) > room {
                    break;
                }
                cut.clone_from(&more);
            }
            more.push(ch);
        }
        if width(&more) + width(ellipsis) <= room {
            cut = more;
        }
        return format!("{cut}{ellipsis}");
    }
    format!("{out}{ANNOTATION_SEPARATOR}{ellipsis}")
}

/// The longest a code, or a word, can be and still fit a compiled table.
///
/// A row is written as `sharedLen:u8, suffixLen:u8, suffix, textLen:u8, text`,
/// so a field longer than this does not fit in the byte that has to say how
/// long it is.
const FITS: usize = u8::MAX as usize;

/// Drop the rows a code table cannot hold, and say how many.
///
/// **Looked at before the file is handed over, not after** (#344). `:yume-table` takes any path, and
/// a path is easy to get wrong: a file that is not a 碼表at all must not take the editor down.
/// Upstream clamps the length byte, so the crash is upstream's; what is left is the quieter half. A
/// truncated code matches nothing, so the row is a phantom: it is counted, it is indexed, and it can
/// never be typed. Weeding it here means the count the panel reports is the count that can answer,
/// and the front end has a number to say instead of loading a file full of nonsense without a word.
///
/// **Whitespace-separated fields, either order, either separator.** The format
/// auto-detects `text<TAB>code`, `code<SPACE>text` and their reverses, so this
/// does not try to work out which side is which — no real table has a field of
/// 255 bytes on either side, and a file that does is not one.
fn weed_overlong(text: &str) -> (Cow<'_, str>, usize) {
    // The common case by far, and a 碼表 is tens of megabytes: one scan says
    // there is nothing to weed, and the borrow means nothing was copied to
    // find that out.
    if !text
        .split_ascii_whitespace()
        .any(|field| field.len() > FITS)
    {
        return (Cow::Borrowed(text), 0);
    }
    let mut kept = String::with_capacity(text.len());
    let mut skipped = 0;
    for line in text.split_inclusive('\n') {
        match line
            .split_ascii_whitespace()
            .any(|field| field.len() > FITS)
        {
            true => skipped += 1,
            false => kept.push_str(line),
        }
    }
    (Cow::Owned(kept), skipped)
}

/// A live IME session wrapping a `yume-core` [`Engine`].
pub struct ImeSession {
    engine: Engine,
    scheme: Scheme,
    data_dirs: Vec<PathBuf>,
    available: bool,
    /// The annotation modes by name, in the engine's order. The
    /// engine knows them by index, as in yume; the names are ours.
    annotation_modes: Vec<AnnotationMode>,
    /// The mode the writer asked for, which is not always the one in force:
    /// a session with no 碼表 yet cannot annotate, and a scheme that cannot
    /// draw a mode falls to another. Kept so the next scheme gets the ask.
    annotation_wanted: Option<String>,
    /// Whether the 碼表 in use is this binary's rather than one found on disk.
    /// Worth knowing: a writer who has just installed a newer 靈明 and is still
    /// seeing the old candidates deserves to be told which one is answering.
    builtin: bool,
    /// The file a table of your own was read from, if it was.
    table_file: Option<PathBuf>,
    /// How many rows of that file were too long for the format to hold.
    ///
    /// Zero for every table that came from anywhere else. Kept because the
    /// alternative is a silent one: upstream truncates a row it cannot fit,
    /// so a file that is not a 碼表 loads without a word and answers with
    /// codes that match nothing.
    table_skipped: usize,
    /// Every entry of the data set that did not make it into the engine, and
    /// why (Feature #220). Kept rather than discarded because the interesting
    /// half of it is **silent**: a file that is there and that the core
    /// refuses looks exactly like a file that was never installed, and the
    /// writer sees neither — only annotations that stopped appearing.
    problems: Vec<DataProblem>,
    /// Whether the candidates get a panel of their own, or the page
    /// (Feature #211). A session's rather than a frame's, because it is the
    /// same question as [`Self::page_size`] — how this session offers what it
    /// has found — and the front end asks it once per frame.
    display: PanelDisplay,
    /// Where the composition in progress is shown, and what it says.
    /// Its own dial: the panel being drawn and the code being
    /// written into the text are two questions, and every one of the six
    /// combinations is a state somebody asks for.
    preedit: InlinePreedit,
    /// Whether yume has the keyboard at all — the **outer** switch, above
    /// 中/ABC (#290).
    ///
    /// 中文 and ABC are both yume holding the keys: one composes, the other
    /// passes ASCII through, and a lone-Shift tap crosses between them. This is
    /// the third state, where yume holds nothing and the keystrokes belong to
    /// whatever the system has — its own input method, most of all. The front
    /// end needs the distinction because the terminal flag that makes a bare
    /// Shift visible is the same flag that stops macOS's input method from
    /// composing: it can be held exactly while this is true.
    engaged: bool,
    /// **這扇窗畫得下一個候選嗎**，前端每一幀報一次。
    ///
    /// 頁的大小已經按窗口縮過了（`page_for_window`），可它最後那一下「至少一個」
    /// 是硬的——三行高的窗口上兩行框加一行編碼就把高度用完，一個候選都畫不出來，
    /// 而 `page_has(1)` 照樣答真。按 `1` 上屏的於是是一個從沒畫出來過的字。
    ///
    /// 記在這裏而不是記成一個全局：全局在測試裏是整個行程共用的，一個測試把它
    /// 撥成「畫不下」，隔壁正在驗選重的那一條就無緣無故紅了（實測中過）。
    panel_room: bool,
    /// 字集過濾、字集排序、整句字集軌, kept here so a scheme switch, which
    /// builds a new engine, keeps them.
    charsets: Charsets,
    /// 單字派, both copies, kept for the same reason.
    single_chars: SingleChars,
    /// Where the app's word lists and yumete's own are, once the front end
    /// has said. Kept apart from what was read: a session with no 碼表 yet
    /// reads nothing, and passes the roots on to the one that has.
    user_roots: Option<UserWordRoots>,
    /// What was read from them for this scheme, and what is learned.
    user_words: Option<user_words::UserWords>,
    /// Whether what is learned is written to yumete's own files (`[ime]
    /// learn`). Off, yumete only reads the Yume app's.
    learn: bool,
}

/// **字集過濾、字集排序與整句字集軌**, as Yume's own front ends
/// keep them. The defaults are Yume's: every character, common ones first,
/// and three lanes, so a 拼音 sentence stays in one script and the other
/// script is offered as a sentence of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Charsets {
    /// 字集過濾.
    pub filter: CharsetFilterMode,
    /// 字集排序. It orders a 形碼 scheme's candidates; 拼音's come from the
    /// sentence lattice in its own order, so it does nothing there.
    pub sort: CharsetSortMode,
    /// 整句字集軌, by yume's charset ids, first preferred.
    pub lanes: Vec<String>,
}

/// Yume's lanes, in Yume's order (`DEFAULT_FLUENCY_LANES`).
pub const LANES: [&str; 3] = ["tonggui", "tongfan", "tai"];

impl Default for Charsets {
    fn default() -> Self {
        Charsets {
            filter: CharsetFilterMode::All,
            sort: CharsetSortMode::Common,
            lanes: LANES.iter().map(|l| l.to_string()).collect(),
        }
    }
}

impl Charsets {
    /// From the config's words (`[ime] charset`, `charset_sort`, `lanes`); a
    /// word yume does not know keeps the default.
    pub fn from_words(filter: &str, sort: &str, lanes: &[String]) -> Self {
        let mut out = Charsets::default();
        if let Some(f) = CharsetFilterMode::from_str_tag(filter) {
            out.filter = f;
        }
        if let Some(s) = CharsetSortMode::from_str_tag(sort) {
            out.sort = s;
        }
        out.lanes = lanes.to_vec();
        out
    }

    /// Put lane `id` first; the others keep their order. A lane that was not
    /// on is turned on.
    pub fn put_first(&mut self, id: &str) {
        self.lanes.retain(|l| l != id);
        self.lanes.insert(0, id.to_string());
    }

    fn apply(&self, engine: &mut Engine) {
        engine.set_charset_filter_mode(self.filter);
        engine.set_charset_sort_mode(self.sort);
        engine.set_fluency_lanes(yume_core::parse_lane_spec(&self.lanes.join(",")));
    }
}

/// **單字派**: whether the candidates offer words, as Yume keeps it — two
/// copies, one for each kind of 上屏方式, and the words 主單副詞 still shows.
///
/// Two copies because the two ways of committing want opposite things. Typing
/// character by character (延遲, 唯一) there is no sentence lattice for a word
/// to be noise in, and typing a word's code is asking for the word; in 整句 a
/// word in the 碼表 is an edge that outweighs the characters it covers. So the
/// defaults are Yume's: 字詞同出 for the first, 嚴格單字 for the second.
///
/// A scheme that does not filter (拼音, `single_char_filter = false`) ignores
/// both, and so do 反查 and 詞首大寫. The user's own words show in every mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SingleChars {
    /// 逐字 — 延遲上屏 and 唯一上屏.
    pub char_by_char: SingleCharMode,
    /// 整句.
    pub sentence: SingleCharMode,
    /// 主單副詞偏好設置: which words 主單副詞 still shows. All off, as in Yume.
    pub word_show: WordDisplayPrefs,
}

impl Default for SingleChars {
    fn default() -> Self {
        SingleChars {
            char_by_char: SingleCharMode::Both,
            sentence: SingleCharMode::Strict,
            word_show: WordDisplayPrefs::default(),
        }
    }
}

impl SingleChars {
    /// From the config's words (`[ime] single_char`, `sentence_single_char`,
    /// `word_show`); a word yume does not know keeps the default.
    pub fn from_words(single: &str, sentence: &str, word_show: &[String]) -> Self {
        let mut out = SingleChars::default();
        if let Some(m) = SingleCharMode::from_str_tag(single) {
            out.char_by_char = m;
        }
        if let Some(m) = SingleCharMode::from_str_tag(sentence) {
            out.sentence = m;
        }
        let on = |w: &str| word_show.iter().any(|s| s == w);
        out.word_show = WordDisplayPrefs {
            show_two: on("two"),
            show_three: on("three"),
            show_four: on("four"),
            show_longer: on("longer"),
            show_whitelist: on("whitelist"),
        };
        out
    }

    /// The order a bare `:yume-single-char` steps through, Yume's ⌃⇧D:
    /// 字詞同出 → 主單副詞 → 嚴格單字.
    pub fn next(mode: SingleCharMode) -> SingleCharMode {
        match mode {
            SingleCharMode::Both => SingleCharMode::Primary,
            SingleCharMode::Primary => SingleCharMode::Strict,
            SingleCharMode::Strict => SingleCharMode::Both,
        }
    }

    fn of(engine: &Engine) -> Self {
        SingleChars {
            char_by_char: engine.single_char_mode(),
            sentence: engine.sentence_single_char_mode(),
            word_show: engine.word_prefs(),
        }
    }

    fn apply(&self, engine: &mut Engine) {
        engine.set_single_char_mode(self.char_by_char);
        engine.set_sentence_single_char_mode(self.sentence);
        engine.set_word_prefs(self.word_show);
    }
}

impl ImeSession {
    /// A session over `engine` for `scheme` with nothing else said: no data
    /// directories, no problems, not available, every display and learning
    /// setting at its start. Each constructor names only what it knows.
    fn over(engine: Engine, scheme: Scheme) -> Self {
        ImeSession {
            engine,
            scheme,
            data_dirs: Vec::new(),
            available: false,
            annotation_modes: yumete_config::factory_annotation_modes(),
            annotation_wanted: None,
            builtin: false,
            table_file: None,
            table_skipped: 0,
            problems: Vec::new(),
            display: PanelDisplay::default(),
            preedit: InlinePreedit::default(),
            panel_room: true,
            engaged: true,
            charsets: Charsets::default(),
            single_chars: SingleChars::default(),
            user_roots: None,
            user_words: None,
            learn: false,
        }
    }

    /// Build a session for `scheme`, loading its data tables from `data_dirs`
    /// (the first directory containing a given file wins). [`available`] is
    /// `false` when the scheme's essential table could not be loaded, but the
    /// engine is still constructed so the editor can degrade gracefully.
    ///
    /// [`available`]: ImeSession::available
    pub fn new(scheme: Scheme, data_dirs: Vec<PathBuf>) -> Self {
        // Nothing installed: the tables the binary carries stand in, file by
        // file (`locate`), so `builtin` says the essential one came from there.
        let (engine, available, problems, builtin) = build_engine(scheme, &data_dirs);
        ImeSession {
            data_dirs,
            available,
            builtin,
            problems,
            ..ImeSession::over(engine, scheme)
        }
    }

    /// A session over a code table read from a file of your own.
    ///
    /// **Any table yume-core can read**, which is more than yumete's own four:
    /// `load_text` auto-detects `text<TAB>code`, `code<SPACE>text` and their
    /// reverses, and strips a leading RIME YAML header — so a Rime
    /// `.dict.yaml` for 五筆, 倉頡, 粵拼 or 朙月拼音 works as it comes, and so
    /// does a table somebody typed by hand.
    ///
    /// The language layer still comes from the installed data where it is:
    /// this replaces the *spelling*, not the language.
    ///
    /// **The file is weeded first** (`weed_overlong`), and how much was
    /// weeded is kept for the front end to say — [`table_skipped`]. A file
    /// nothing survives is not a 碼表, and says so.
    ///
    /// [`table_skipped`]: ImeSession::table_skipped
    pub fn from_table_file(path: &Path) -> Result<Self, TableRefused> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| TableRefused::Unread(format!("{}: {e}", path.display())))?;
        let (text, skipped) = weed_overlong(&text);
        let mut table = CodeTable::new();
        table.load_text(&text);
        if table.count() == 0 {
            return Err(TableRefused::NoRows(path.to_path_buf()));
        }
        let dirs = yumete_config::data_search_dirs();
        let mut engine = Engine::new(CodeTable::new());
        let mut problems = Vec::new();
        for file in data_manifest::shared() {
            if !matches!(file.kind, DataKind::Table) {
                if let Err(problem) = load_data_file(&mut engine, &dirs, &file) {
                    problems.push(problem);
                }
            }
        }
        engine.set_table(Arc::new(table));
        // 靈明's rules are the ones yumete knows; a foreign table is driven by
        // them until it says otherwise, which for a shape scheme is right.
        engine.set_scheme_by_tag(Scheme::LINGMING.tag());
        SingleChars::default().apply(&mut engine);
        Ok(ImeSession {
            data_dirs: dirs,
            available: true,
            table_file: Some(path.to_path_buf()),
            table_skipped: skipped,
            problems,
            ..ImeSession::over(engine, Scheme::LINGMING)
        })
    }

    /// A session using `scheme`'s 碼表 **in the binary**, whatever is installed.
    ///
    /// 平常的次序是反過來的——裝好的那張贏過內嵌的那張，內嵌的只是沒裝時的退
    /// 路。這一支把次序倒過來，而它存在的理由是：裝好的那張可能壞了、可能比二
    /// 進制裏這張舊、也可能根本不是你要的那張。沒有它，想回到一張已知能用的
    /// 表，只能離開編輯器去磁碟上挪檔案。
    ///
    /// `None` ＝ 這個方案在這一份二進制裏沒有表。不寫死哪一個方案：多嵌一張就走得到。
    pub fn builtin(scheme: Scheme) -> Option<Self> {
        carries_scheme(scheme).then(|| Self::builtin_made(scheme))
    }

    /// Every file from the binary: with no directory to search, `locate`
    /// answers from the carried set alone.
    fn builtin_made(scheme: Scheme) -> Self {
        let (engine, available, problems, _) = build_engine(scheme, &[]);
        ImeSession {
            // This scheme only: the next one switched to is found as usual,
            // installed first.
            data_dirs: yumete_config::data_search_dirs(),
            available,
            builtin: true,
            problems,
            ..ImeSession::over(engine, scheme)
        }
    }

    /// Whether the 碼表 answering is the one in the binary.
    pub fn is_builtin(&self) -> bool {
        self.builtin
    }

    /// How many rows of a table of your own did not fit the format.
    ///
    /// Zero unless [`from_table_file`] read one and had to weed it. Asked by
    /// the front end so that `:yume-table` can say it out loud — see
    /// `weed_overlong` for why the silence would matter.
    ///
    /// [`from_table_file`]: ImeSession::from_table_file
    pub fn table_skipped(&self) -> usize {
        self.table_skipped
    }

    /// Every data file this session would load, as manifest-relative names.
    ///
    /// The shared 字料 plus whatever this scheme's own set names.
    /// `:yume-where` asks for it so the front end can say **which** files each
    /// search directory actually holds — 「7 個檔」 does not tell a reader
    /// whether the 語言模型 is among them, and that is usually the one they
    /// are missing.
    pub fn data_file_names(&self) -> Vec<String> {
        data_manifest::shared()
            .into_iter()
            .map(|f| f.file)
            .chain(own_data_set(self.scheme).into_iter().map(|f| f.file))
            .collect()
    }

    /// Where the 碼表 in use came from, for `:yume` to say; the front end
    /// puts it in words ([`TableSource`]).
    pub fn table_source(&self) -> Option<TableSource> {
        // Warning: **沒有碼表就回 `None`，不回一句中文**。這個 crate 沒有
        // 文案表，寫死一句「沒有碼表」的話在英文界面上也是中文，而且改一個字要動
        // 代碼。說這句話的是呼叫方（`yume.where.no-table`）。
        if !self.available {
            return None;
        }
        if let Some(path) = &self.table_file {
            return Some(TableSource::File(path.display().to_string()));
        }
        if self.builtin {
            return Some(TableSource::Builtin(builtin_version()));
        }
        // The manifest knows which file this scheme's 碼表 is — and for a
        // 自定義方案, which the manifest says nothing about, the slot does.
        // Either way, asking beats guessing at the name.
        Some(
            own_data_set(self.scheme)
                .into_iter()
                .find(|f| f.kind == DataKind::Table)
                .and_then(|f| find_file(&self.data_dirs, &f.file))
                .map(|path| TableSource::File(path.display().to_string()))
                .unwrap_or(TableSource::Installed),
        )
    }

    /// Build a session using [`yumete_config::data_search_dirs`].
    pub fn from_default_dirs(scheme: Scheme) -> Self {
        ImeSession::new(scheme, yumete_config::data_search_dirs())
    }

    /// **The `n` most frequent 漢字 by Yume's 詞頻表**, most frequent first;
    /// empty when the table is not loaded.
    ///
    /// A character's weight is the weights of every word it is in, added up:
    /// counted as a word alone, 国 would rank far below where a text uses it.
    ///
    /// **One script only**: the table counts 简体 and 繁體 alike, so 个 and 個
    /// would both be in the first five hundred. `simplified` leaves out what
    /// the 簡繁 table calls traditional, and otherwise what it calls
    /// simplified; with no such table nothing is left out.
    pub fn frequent_chars(&self, n: usize, simplified: bool) -> Vec<char> {
        let other_side = match simplified {
            true => "[簡]",
            false => "[繁]",
        };
        let table = self.engine.simp_trad();
        let mut weight: std::collections::HashMap<char, f64> = std::collections::HashMap::new();
        self.engine.unigram.for_each_with_prefix("", |word, w| {
            for c in word.chars().filter(|&c| yumete_cjk::is_han(c)) {
                *weight.entry(c).or_default() += w;
            }
        });
        let mut ranked: Vec<(char, f64)> = weight
            .into_iter()
            .filter(|(c, _)| {
                !table
                    .get(*c)
                    .is_some_and(|forms| forms.starts_with(other_side))
            })
            .collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        ranked.into_iter().take(n).map(|(c, _)| c).collect()
    }

    /// **The quickest code for `text` in the scheme's own table**, for the
    /// typing trainer's hint: the fewest keys, a candidate after the first
    /// costing one key more to pick; then the earlier candidate. Gives the
    /// code and the candidate's place (`0` for the first). `None` with no
    /// table loaded, or a text it has no code for.
    ///
    /// The place is the table's order, before the user's words and the
    /// adaptive order move it, so a hint can be one place off for a
    /// character the user has taught the engine.
    pub fn quickest_code(&self, text: &str) -> Option<(String, usize)> {
        if !self.available {
            return None;
        }
        let table = &self.engine.table;
        table
            .codes_for(text, false)
            .into_iter()
            .filter_map(|code| {
                let place = table.exact(&code).iter().position(|t| t == text)?;
                Some((code, place))
            })
            .min_by(|(a, i), (b, j)| {
                let cost = |code: &str, place: usize| code.chars().count() + usize::from(place > 0);
                cost(a, *i).cmp(&cost(b, *j)).then(i.cmp(j)).then(a.cmp(b))
            })
    }

    /// Just the language model: the word frequencies and the 詞彙表.
    ///
    /// These two files are **scheme-independent** — they are the language, not
    /// the input method — and they are what `w`, `b` and `e` walk by. So they
    /// are worth having from the first keystroke even in a session that never
    /// types a 漢字, while the 碼表 that would let you *type* one is not.
    ///
    /// The session is not `available`: no code table, so Insert types ASCII.
    pub fn language_only(scheme: Scheme) -> Self {
        let files = data_manifest::shared();
        Self::only(scheme, files, |kind| {
            matches!(kind, DataKind::Weights | DataKind::Lexicon)
        })
    }

    /// Just what a [`reader`](Self::reader) reads: the 字料層 and the 讀音表.
    ///
    /// The files are the ones a full load of `scheme` would read for those two
    /// kinds, in the same order, so a reading is the same whether it came from
    /// here or from the whole scheme. No 碼表 and no scheme selection: the
    /// session is not `available`, and nothing about Insert mode changes.
    pub fn readings_only(scheme: Scheme) -> Self {
        Self::only(scheme, data_set(scheme), |kind| {
            matches!(kind, DataKind::Annotations | DataKind::Reading)
        })
    }

    /// A session holding only the files of `files` whose kind `keep` takes.
    fn only(scheme: Scheme, files: Vec<DataFile>, keep: impl Fn(DataKind) -> bool) -> Self {
        let dirs = yumete_config::data_search_dirs();
        let mut engine = Engine::new(CodeTable::new());
        let mut problems = Vec::new();
        for file in files.into_iter().filter(|f| keep(f.kind)) {
            if let Err(problem) = load_data_file(&mut engine, &dirs, &file) {
                problems.push(problem);
            }
        }
        ImeSession {
            data_dirs: dirs,
            problems,
            ..ImeSession::over(engine, scheme)
        }
    }

    /// A session with no tables in it, and no intention of loading any here.
    ///
    /// What stands in while the real one is read on another thread. It is
    /// deliberately the *same* thing an uninstalled scheme produces — not
    /// available — so nothing downstream needs a third state to think about:
    /// Insert mode types plain ASCII, and that is all.
    pub fn empty(scheme: Scheme) -> Self {
        ImeSession::over(Engine::new(CodeTable::new()), scheme)
    }

    /// Wrap a pre-built engine. The session is marked available.
    #[cfg(test)]
    pub fn from_engine(engine: Engine, scheme: Scheme) -> Self {
        let single_chars = SingleChars::of(&engine);
        ImeSession {
            available: true,
            single_chars,
            ..ImeSession::over(engine, scheme)
        }
    }

    /// Build a session from an inline code table (`code text` / `text<TAB>code`
    /// lines), with no annotation or fluency data. Handy for a custom user table
    /// and for tests. The session is marked available.
    pub fn from_table_text(scheme: Scheme, table_text: &str) -> Self {
        let mut table = CodeTable::new();
        table.load_text(table_text);
        let mut engine = Engine::new(table);
        engine.set_scheme_by_tag(scheme.tag());
        SingleChars::default().apply(&mut engine);
        ImeSession {
            available: true,
            ..ImeSession::over(engine, scheme)
        }
    }

    /// Every entry of the data set that did not make it into the engine, and
    /// why (Feature #220).
    ///
    /// In the order they were tried, which is the manifest's — the shared
    /// files, then the scheme's own. That is a load order, not a ranking:
    /// `required` is a flag on the entry, not a place in the list. Most of it
    /// is [`DataFault::Missing`] on a normal install; see
    /// [`DataProblem::is_loud`] for the part worth showing.
    pub fn problems(&self) -> &[DataProblem] {
        &self.problems
    }

    /// Whether yume has the keyboard — see [`Self::engaged`] for the three
    /// states this is the outer half of.
    pub fn engaged(&self) -> bool {
        self.engaged
    }

    /// **鍵盤此刻在不在 yume 手裏**——`engaged` 與 `available` 的合取。
    ///
    /// Warning: **「挂上了」不等於「在用」。** 會話一建出來 `engaged` 就是 `true`，
    /// 而碼表是第一次切到中文纔載的，所以開機那一刻 `engaged() == true` 而屏幕上
    /// 一個字都沒有。`空格 空格` 只問 `engaged` 的話，開機第一下會讀成「開着」，去把
    /// 它關一次——於是要再按兩下纔開得起來。
    ///
    /// 這一句是前端判斷「yume 收不收這一鍵」用的同一句（四處），問的也是狀態欄那
    /// 一格畫不畫得出東西。要問「開着沒有」，問這一句。
    pub fn holding_the_keys(&self) -> bool {
        self.available() && self.engaged()
    }

    /// Take the keyboard, or hand it back.
    ///
    /// Handing it back does **not** change 中/ABC: coming back should come
    /// back to what you were typing in, and the language is what `:yume abc`
    /// and the lone-Shift tap are for.
    pub fn set_engaged(&mut self, engaged: bool) {
        self.engaged = engaged;
    }

    /// Whether the scheme's data tables loaded successfully.
    pub fn available(&self) -> bool {
        self.available
    }

    /// The active scheme.
    pub fn scheme(&self) -> Scheme {
        self.scheme
    }

    /// The active scheme's display name (方案名, e.g. `靈明`).
    ///
    /// **A session with no 碼表 answers from the scheme**, not the engine:
    /// the engine of a language-only session was never given a scheme, and
    /// the name it holds is a placeholder rather than the one asked for.
    pub fn scheme_name(&self) -> &str {
        if self.available {
            return self.engine.scheme_name();
        }
        match (self.scheme.factory_name(), self.scheme.found_name()) {
            (Some(name), _) => name,
            (None, "") => self.scheme.tag(),
            (None, found) => found,
        }
    }

    /// **The scheme's 系列 and author**, as its scheme file gives them;
    /// each empty when it gives none.
    pub fn scheme_credits(&self) -> (String, String) {
        let tag = self.scheme.tag();
        (
            data_manifest::factory_scheme_series(tag),
            data_manifest::factory_scheme_author(tag),
        )
    }

    /// **Another scheme's word lists, read from where this session reads
    /// its own**: a session for `scheme` from the same folders, the same
    /// word roots and the same `learn`, that nothing types into — so the
    /// words page can show a scheme without making it the one that types.
    /// `None` when that scheme's 碼表 is not there.
    pub fn word_lists_of(&self, scheme: Scheme) -> Option<ImeSession> {
        let mut other = ImeSession::new(scheme, self.data_dirs.clone());
        if !other.available {
            return None;
        }
        other.learn = self.learn;
        if let Some(roots) = self.user_roots.clone() {
            other.set_user_word_roots(roots);
        }
        Some(other)
    }

    /// 字集過濾、字集排序、整句字集軌 in force.
    pub fn charsets(&self) -> &Charsets {
        &self.charsets
    }

    /// Set them, now and for every scheme this session switches to.
    pub fn set_charsets(&mut self, charsets: Charsets) {
        charsets.apply(&mut self.engine);
        self.charsets = charsets;
    }

    /// 單字派, both copies.
    pub fn single_chars(&self) -> SingleChars {
        self.single_chars
    }

    /// Set them, now and for every scheme this session switches to.
    pub fn set_single_chars(&mut self, single_chars: SingleChars) {
        single_chars.apply(&mut self.engine);
        self.single_chars = single_chars;
    }

    /// Whether this scheme filters by 單字派 at all. 拼音 does not: its words
    /// come from the sentence lattice, and a filter would leave it nothing.
    pub fn single_char_applies(&self) -> bool {
        self.engine.single_char_filter()
    }

    /// Whether the 上屏方式 in force is 整句 — which copy of 單字派 answers.
    pub fn single_char_is_sentence(&self) -> bool {
        self.engine.active_is_sentence()
    }

    /// The 單字派 copy for the 上屏方式 in force.
    pub fn active_single_char(&self) -> SingleCharMode {
        self.engine.active_single_char_mode()
    }

    /// Set the copy for the 上屏方式 in force; the other stays.
    pub fn set_active_single_char(&mut self, mode: SingleCharMode) {
        self.engine.set_active_single_char_mode(mode);
        let word_show = self.single_chars.word_show;
        self.single_chars = SingleChars {
            word_show,
            ..SingleChars::of(&self.engine)
        };
    }

    /// **Where the Yume app's word lists and yumete's own are** — said once
    /// by the front end, and passed on to every session that replaces this
    /// one. Read for this scheme at once when it has a 碼表; a session typing
    /// from a table file of its own reads none, its codes being somebody
    /// else's.
    pub fn set_user_word_roots(&mut self, roots: UserWordRoots) {
        self.save_learning();
        self.user_roots = Some(roots);
        self.user_words = None;
        self.read_user_words();
    }

    fn read_user_words(&mut self) {
        let Some(roots) = self.user_roots.clone() else {
            return;
        };
        if !self.available || self.table_file.is_some() {
            return;
        }
        let tag = self.scheme.tag();
        self.user_words = Some(user_words::UserWords::load(
            &mut self.engine,
            roots,
            tag,
            self.learn,
        ));
    }

    /// **Whether what is learned is kept** (`[ime] learn`). Off — the default
    /// — nothing is written, and the engine's queues of new words are emptied
    /// unread; yumete's own files are read either way. Turning it off writes
    /// what was learned up to here first.
    pub fn set_learn(&mut self, on: bool) {
        self.learn = on;
        if let Some(words) = &mut self.user_words {
            words.set_learn(&mut self.engine, on);
        }
    }

    pub fn learn(&self) -> bool {
        self.learn
    }

    /// The lists the words page shows for this scheme.
    pub fn word_lists(&self) -> Vec<WordList> {
        self.user_words
            .as_ref()
            .map_or_else(Vec::new, |w| w.lists())
    }

    /// Every row of a list, yumete's and the Yume app's.
    pub fn word_rows(&self, list: WordList) -> Vec<WordRow> {
        self.user_words
            .as_ref()
            .map_or_else(Vec::new, |w| w.rows(list))
    }

    /// **Delete yumete's copy of a row**, in its file and in the engine at
    /// once. `None` when yumete holds nothing for it (a row of the app's).
    pub fn delete_own_row(&mut self, list: WordList, row: &WordRow) -> Option<Deleted> {
        let words = self.user_words.as_mut()?;
        words.delete(&mut self.engine, list, row)
    }

    /// Put back what [`Self::delete_own_row`] took. `false` when it was
    /// another scheme's.
    pub fn restore_own_row(&mut self, deleted: Deleted) -> bool {
        match &mut self.user_words {
            Some(words) => words.restore(&mut self.engine, deleted),
            None => false,
        }
    }

    /// Write what this session learned to yumete's own files: words, 調頻,
    /// 固頂. Cheap when nothing changed; the front end calls it on leaving
    /// Insert, on losing focus and on the way out.
    pub fn save_learning(&mut self) {
        if let Some(words) = &mut self.user_words {
            words.save(&mut self.engine);
        }
    }

    /// Read the word lists again if a file changed since — the app saved, or
    /// a file was edited by hand. Gives whether anything was read.
    pub fn refresh_user_words(&mut self) -> bool {
        match &mut self.user_words {
            Some(words) => words.refresh(&mut self.engine),
            None => false,
        }
    }

    /// The word-list files read for this scheme, the app's and yumete's own,
    /// with how many entries each held.
    pub fn user_files_read(&self) -> &[ReadFile] {
        self.user_words.as_ref().map_or(&[], |w| w.files_read())
    }

    /// The folders the word lists are looked for in, once the front end said.
    pub fn user_word_roots(&self) -> Option<&UserWordRoots> {
        self.user_roots.as_ref()
    }

    /// Remove a word from yumete's own 用户詞庫 — what it learned, never the
    /// app's. Gives how many lines went.
    #[cfg(test)]
    pub fn forget_own_word(&mut self, word: &str) -> usize {
        match &mut self.user_words {
            Some(words) => words.forget(&mut self.engine, word),
            None => 0,
        }
    }

    /// The lanes that decode right now: a filter other than every character
    /// keeps only the lanes that cover it, and a scheme may lock its own.
    pub fn active_lanes(&self) -> Vec<String> {
        self.engine
            .active_fluency_lanes()
            .iter()
            .map(|l| l.id.clone())
            .collect()
    }

    /// Switch to `scheme`, reloading its tables from the session's data
    /// directories. Returns [`available`](ImeSession::available) after the swap.
    pub fn set_scheme(&mut self, scheme: Scheme) -> bool {
        // The 上屏方式 is the writer's, not the scheme's: switching 方案 builds a
        // new engine, and a preference that evaporated when you tried another
        // scheme would look like a setting that does not stick.
        let chosen = self.commit_override();
        // The annotation too: a new engine starts with yume's modes and none
        // on, and the writer's mode went with the old one.
        let mode = self.annotation_wanted.clone();
        // 中/ABC and 輸入預測 live in the engine, and are the writer's too.
        let (chinese, prediction) = (self.is_chinese(), self.prediction_enabled());
        // What the old scheme learned goes to its own files before its engine goes.
        self.save_learning();
        // Warning: **換方案也要退得到出廠表**：`new` 與這一支走同一個
        // `build_engine`，內嵌的那一層在 `locate` 裏，兩條路不會分家。
        let (mut engine, available, problems, builtin) = build_engine(scheme, &self.data_dirs);
        self.charsets.apply(&mut engine);
        self.single_chars.apply(&mut engine);
        self.builtin = builtin;
        // 上一個方案若是從一個上傳的碼表載的，那個檔名不再說的是這一個。
        self.table_file = None;
        self.table_skipped = 0;
        self.engine = engine;
        self.scheme = scheme;
        self.available = available;
        self.problems = problems;
        self.set_commit_strategy(chosen);
        let modes = std::mem::take(&mut self.annotation_modes);
        self.set_annotation_modes(&modes);
        self.set_annotation(mode.as_deref());
        self.keep_engine_state(chinese, prediction);
        self.user_words = None;
        self.read_user_words();
        available
    }

    /// Put back 中/ABC and 輸入預測 on a new engine.
    fn keep_engine_state(&mut self, chinese: bool, prediction: bool) {
        if self.is_chinese() != chinese {
            self.engine.toggle_language();
        }
        self.engine.set_prediction_enabled(prediction);
    }

    /// **Take the writer's settings from the session this one replaces**
    /// (`:yume-builtin`, `:yume-installed`, the first scheme loaded): the
    /// page size, 字集, 單字派, annotation, 上屏方式, panel, preedit, 中/ABC and
    /// 輸入預測. A setting left behind looked like one that did not stick.
    ///
    /// The old session's learning is saved, and its word-list folders are
    /// this one's too, read for this scheme.
    pub fn carry_settings_from(&mut self, old: &mut ImeSession) {
        old.save_learning();
        self.set_learn(old.learn());
        self.set_page_size(old.page_size());
        self.set_charsets(old.charsets().clone());
        self.set_single_chars(old.single_chars());
        if let Some(roots) = old.user_roots.clone() {
            self.set_user_word_roots(roots);
        }
        self.carry_annotation_from(old);
        self.set_commit_strategy(old.commit_override());
        self.set_panel_display(old.panel_display());
        self.set_inline_preedit(old.inline_preedit());
        self.keep_engine_state(old.is_chinese(), old.prediction_enabled());
    }

    // ---- Per-keystroke input lifecycle ------------------------------------

    /// Feed one printable character to the engine.
    pub fn input(&mut self, ch: char) {
        self.engine.input(ch);
    }

    /// Space: commit the highlighted candidate (or the raw buffer if none).
    pub fn space(&mut self) {
        self.engine.space();
    }

    /// Enter: commit the raw buffer as-is.
    pub fn enter(&mut self) {
        self.engine.enter();
    }

    /// Backspace: remove the last buffer character. Returns `true` if the buffer
    /// was non-empty (so the host should swallow the key).
    pub fn backspace(&mut self) -> bool {
        self.engine.backspace()
    }

    /// Escape: clear the buffer and return to normal mode.
    pub fn escape(&mut self) {
        self.engine.escape();
    }

    /// Select the candidate at index `i` within the current page.
    pub fn select_in_page(&mut self, i: usize) {
        self.engine.select_in_page(i);
    }

    /// Press a modifier the user has bound — a lone Shift tap, today — and say
    /// whether the engine took it.
    ///
    /// The same two steps as [`Self::press_func`], and for the same reason:
    /// ask yume what the key *means* here, then let yume *do* it. Shift is not
    /// one thing. On an empty buffer its factory value is 中/英 toggle; while
    /// composing it is 「commit the raw code, then go English」, because the
    /// reason to reach for Shift mid-code is that this stretch is English —
    /// and the code already typed is text the writer meant. Calling
    /// `set_chinese(false)` straight would *clear* the buffer: a half-typed 拆分
    /// would disappear with no commit and no undo entry.
    ///
    /// `false` means the action is the frontend's to do (a panel to open, or a
    /// key whose own character the action needs — a modifier has none).
    pub fn press_modifier(&mut self, key: FuncKey) -> bool {
        let action = self.engine.key_action(key);
        self.engine.perform(action)
    }

    /// Press one of the keys the scheme binds to a function — `;` `'` `-` `=`
    /// `/` — and say whether the engine took it.
    ///
    /// The binding table is yume's, not yumete's: 靈明 puts 選二 on `;` and 選三
    /// on `'`, which a 形碼 writer presses hundreds of times a day; sent straight
    /// to the engine's punctuation path they would commit the first candidate
    /// and drop a `；` into the manuscript. Asking
    /// `key_action` also hands us the scheme-deference rule for free: a custom
    /// 碼表 that uses `-` as a code key gets its `-` back.
    ///
    /// `false` means the key is the host's — pass it on untouched.
    pub fn press_func(&mut self, ch: char) -> bool {
        let key = match ch {
            ';' => FuncKey::Semicolon,
            '\'' => FuncKey::Quote,
            '-' => FuncKey::Minus,
            '=' => FuncKey::Equal,
            '/' => FuncKey::Slash,
            _ => return false,
        };
        match self.engine.key_action(key) {
            // A code key of this scheme: it goes on the code (`/` is ㄥ in
            // a 注音 table), not to the page.
            KeyAction::Native if self.engine.key_taken_by_scheme(ch) => {
                self.engine.input(ch);
                true
            }
            KeyAction::Native => false,
            KeyAction::Noop => true,
            // yume's `/` while typing: the next annotation mode.
            KeyAction::CycleComment => {
                self.cycle_annotation();
                true
            }
            KeyAction::SelectSecond => {
                self.engine.select_second();
                true
            }
            KeyAction::SelectThird => {
                self.engine.select_third();
                true
            }
            KeyAction::PageUp => {
                self.engine.page_up();
                true
            }
            KeyAction::PageDown => {
                self.engine.page_down();
                true
            }
            // Everything else this key can mean — punctuation, number mode, a
            // manual split — the engine already implements on the key itself.
            _ => {
                self.engine.input(ch);
                true
            }
        }
    }

    /// Whether the engine takes `ch` **on a line whose punctuation is its
    /// syntax** — the `:` line, where `/` `:` `%` `|` `!` and `.` are what a
    /// command is written with, and a 「、」 in their place would only end in
    /// an error. `false` means the host commits whatever is highlighted and
    /// then types `ch` itself, as it is.
    ///
    /// The engine keeps what is its own here as anywhere: a letter, a key
    /// the scheme writes codes with (`/` in a 注音 table), the key that opens
    /// 快捷符號 on an empty buffer — the one road to 「，」 on this line — and,
    /// mid-code, the keys the scheme binds to a choice (靈明's 選二 on `;`, a
    /// page on `=`). What it does not get is a key whose work would be a
    /// full-width mark, or the annotation cycle on `/`: there `/` is the
    /// separator of `:s`, and `de/` writes `的/`.
    pub fn takes_on_a_command_line(&self, ch: char) -> bool {
        if ch.is_ascii_alphabetic() || self.engine.is_shortcut() {
            return true;
        }
        let code_key =
            self.engine.key_taken_by_scheme(ch) && self.engine.punctuation_override(ch).is_none();
        if !self.is_composing() {
            return Some(ch) == self.engine.shortcut_lead()
                || (code_key && self.engine.can_start_code(ch));
        }
        if code_key {
            return true;
        }
        let key = match ch {
            ';' => FuncKey::Semicolon,
            '\'' => FuncKey::Quote,
            '-' => FuncKey::Minus,
            '=' => FuncKey::Equal,
            _ => return false,
        };
        matches!(
            self.engine.key_action(key),
            KeyAction::SelectSecond
                | KeyAction::SelectThird
                | KeyAction::PageUp
                | KeyAction::PageDown
                | KeyAction::Noop
        )
    }

    /// Whether the *nth* candidate (1-based) is actually on the page shown.
    ///
    /// The page holds `page_size` candidates, which is configurable, and the
    /// last page is usually short — so a digit key is only a selection when
    /// there is something under it. yume-core owns this rule; asking it is how
    /// the panel and the keyboard stay in agreement about what the reader can
    /// see.
    pub fn page_has(&self, n: usize) -> bool {
        self.engine.page_has_index(n)
    }

    /// Previous candidate page.
    pub fn page_up(&mut self) {
        self.engine.page_up();
    }

    /// Next candidate page.
    pub fn page_down(&mut self) {
        self.engine.page_down();
    }

    /// Move the highlight by a signed offset (wrapping across pages).
    pub fn move_highlight(&mut self, delta: i64) {
        self.engine.move_highlight(delta);
    }

    /// Toggle 中/英 (Chinese ⇄ ASCII).
    pub fn toggle_language(&mut self) {
        self.engine.toggle_language();
    }

    // ---- State & display --------------------------------------------------

    /// Whether the engine is in Chinese mode (vs. pass-through ASCII).
    pub fn is_chinese(&self) -> bool {
        self.engine.is_chinese()
    }

    /// Whether there is an in-progress composition (a non-empty buffer).
    pub fn is_composing(&self) -> bool {
        !self.engine.buffer().is_empty()
    }

    /// **快捷符號模式** — the buffer is the lead key and nothing else.
    ///
    /// `;` on an empty buffer opens 宇浩's shortcut table: 26 letters each
    /// standing for a piece of punctuation, committed by pressing the letter.
    /// It is **not** a candidate list — there is no 選重, no paging, and the
    /// digits are not selections — so a front end that draws it as one is
    /// telling the reader to press the wrong keys. See [`Self::shortcut_rows`].
    ///
    /// Which key opens it is the scheme's business, not `;`'s: 冰雪 spends the
    /// semicolon on a code, and yume-core moves the lead key for it.
    pub fn is_shortcut(&self) -> bool {
        self.engine.is_shortcut()
    }

    /// The whole 快捷符號 table as `(按鍵, 上屏的文本)`, in the order it is
    /// drawn: the assigned letters `a`–`z` first, then the five fixed keys
    /// (`；，。￥` and `` ` ``) that cannot be reassigned.
    ///
    /// Empty when this is not 快捷符號 mode. The key comes off yume-core's own
    /// `Candidate::code`, which in this mode **is** the key to press — so the
    /// panel's labels and the keyboard cannot drift apart.
    pub fn shortcut_rows(&self) -> Vec<(String, String)> {
        if !self.is_shortcut() {
            return Vec::new();
        }
        self.engine
            .all_items()
            .into_iter()
            .map(|c| (c.code, c.text))
            .collect()
    }

    /// Whether 輸入預測 is on — the候選 that complete a code you have not
    /// finished typing.
    pub fn prediction_enabled(&self) -> bool {
        self.engine.prediction_enabled()
    }

    /// Turn 輸入預測 on or off.
    pub fn set_prediction_enabled(&mut self, on: bool) {
        self.engine.set_prediction_enabled(on);
    }

    /// The raw composing buffer.
    pub fn buffer(&self) -> &str {
        self.engine.buffer()
    }

    /// The preedit to display (segmented 整句 with separators, or the raw buffer).
    pub fn display_buffer(&self) -> String {
        self.engine.display_buffer()
    }

    /// Take and clear any committed text produced by the last action.
    ///
    /// What the engine learned with it — a new word, a shorter code, a pin —
    /// is taken too and kept (see [`user_words`]), so its queues do not grow.
    pub fn take_committed(&mut self) -> String {
        let text = self.engine.take_committed();
        match &mut self.user_words {
            Some(words) => words.collect(&mut self.engine),
            None => {
                self.engine.take_new_codes();
                self.engine.take_new_words();
                self.engine.take_new_pinyin_words();
            }
        }
        text
    }

    /// The current display mode (Latin / Normal / Raw / Reverse / Sentence /
    /// Unicode / Number).
    pub fn display_mode(&self) -> DisplayMode {
        self.engine.display_mode()
    }

    /// Whether the engine is in number mode.
    pub fn is_number(&self) -> bool {
        self.engine.is_number()
    }

    /// Whether the buffer is a `/`-led special command.
    pub fn is_special(&self) -> bool {
        self.engine.is_special()
    }

    /// Whether the buffer is a `z`-led reverse lookup.
    pub fn is_reverse(&self) -> bool {
        self.engine.is_reverse()
    }

    /// Whether the engine is in 整句 (sentence) mode.
    pub fn is_sentence(&self) -> bool {
        self.engine.is_sentence()
    }

    /// The highlight index within the current page.
    pub fn highlight(&self) -> usize {
        self.engine.highlight()
    }

    /// The current page index (0-based).
    pub fn page(&self) -> usize {
        self.engine.page()
    }

    /// The total number of candidate pages.
    pub fn page_count(&self) -> usize {
        self.engine.page_count()
    }

    /// The candidates on the current page, with their inline annotations.
    pub fn page_candidates(&self) -> Vec<Candidate> {
        let texts = self.engine.page_candidates();
        let completions = self.engine.page_completions();
        let comments = self.engine.page_comments();
        let tags = self.engine.page_source_tags();
        let simps = self.engine.page_simp_codes();
        texts
            .into_iter()
            .enumerate()
            .map(|(i, text)| Candidate {
                text,
                completion: completions.get(i).cloned().unwrap_or_default(),
                comment: comments.get(i).cloned().unwrap_or_default(),
                source_tag: tags.get(i).cloned().unwrap_or_default(),
                simp_code: simps.get(i).cloned().unwrap_or_default(),
            })
            .collect()
    }

    /// Everything the 拆分表 knows about one 字 — Feature #215.
    ///
    /// The candidate list can only afford one line, so what it shows is
    /// 拆分 and a code and nothing else. This is the same knowledge with the
    /// room to say all of it, as `(名, 值)` pairs a panel can draw.
    ///
    /// **兩層，而只有上面那一層要方案**。全息拆分表不分方案，
    /// 所以「這個字怎麼拆、怎麼讀、在哪幾個字集裏、碼位是多少」四行**沒載方案也
    /// 答得出**（`shared_divisions`）；方案拆分・編碼・分節編碼那三行要方案的
    /// 字根表，載了纔加在最上面。方案沒載的時候只畫拆分表那幾行。
    ///
    /// **拆分只畫一行**。核心交兩份：`decomposition` 是字根表編
    /// 碼時真用到的那幾個根（帶省略號），`own_decomposition` 是自定義碼表自己那
    /// 張拆分表的全串——後者只在字根表**編不出碼**的時候是獨一份的消息。兩個都在的時候
    /// 只取第一個，仍叫「方案拆分」。
    ///
    /// **A character with more than one 拆法 answers more than once.** 陸、臺、
    /// 港 disagree about a few thousand characters, and which one you are
    /// looking at is exactly the question this panel is opened to settle — so
    /// each source gets its own run of rows, headed by an empty value, rather
    /// than the first one winning silently.
    ///
    /// **Never empty**: a character always has a code point, and that is worth
    /// saying about a character the 拆分表 has never heard of: `空格 n` works on
    /// every character, symbols included. [`Lookup::divided`] is how the
    /// caller still tells 「a symbol, which has no 拆法」 from 「the table is
    /// not loaded」 — two different findings, and two different sentences.
    pub fn glosses(&self, ch: &str) -> Lookup {
        // 引擎手上那一份要麼是方案帶來的（字料層 ＋ 字根層），要麼根本没有——
        // 没有就回到那一份共享的，它答得出不靠方案的那幾行。
        let mine = self.engine.annotations();
        let table = match mine.is_empty() {
            true => shared_divisions(),
            false => mine,
        };
        let sources = table.sources_of(ch);
        let found = table.annotations_for(ch);
        let mut out = Vec::new();
        for (i, a) in found.iter().enumerate() {
            // The heading only earns its row when there is something to tell
            // apart: one 拆法 is the ordinary case and a lone「陸」above it is
            // a row spent saying nothing.
            if found.len() > 1 {
                let label = sources
                    .get(i)
                    .copied()
                    .map(source_tag)
                    .unwrap_or("ime.lookup.source.mainland");
                out.push((label, String::new()));
            }
            let division = match a.decomposition.is_empty() {
                true => &a.own_decomposition,
                false => &a.decomposition,
            };
            // **分隔符是空格**。核心用 `_` 串讀音、用 `-`
            // 接字集與區塊，那是**存**的寫法；讀的人看見的該是幾個並列的東西，
            // 而不是一個帶標點的長詞。核心是另一個倉的，所以改在這裏。
            let reading = a.reading.replace('_', " ");
            let charset = a.charset.replace('-', " ");
            for (name, value) in [
                ("ime.lookup.division", division),
                ("ime.lookup.code", &a.code),
                ("ime.lookup.segmented", &a.segmented),
                ("ime.lookup.full-division", &a.full_decomposition),
                ("ime.lookup.reading", &reading),
                ("ime.lookup.note", &a.note),
                ("ime.lookup.charset", &charset),
            ] {
                if !value.is_empty() {
                    out.push((name, value.clone()));
                }
            }
        }
        // The code point and its block are true of the *character*, not of a
        // 拆法 — so they are written once, at the end, and they are worked out
        // from the character itself rather than read off a table row. That is
        // what lets them stand under a symbol the table has never heard of.
        //
        // **一個字簇可以有好幾個碼位**：`🈚️` 是 U+1F21A ＋ U+FE0F，
        // 逐個寫 `U+`——`U+1F21A+FE0F` 讀起來像一個碼位加了條尾巴。
        let points: Vec<String> = ch.chars().map(yumete_cjk::blocks::codepoint).collect();
        if !points.is_empty() {
            out.push(("ime.lookup.codepoint", points.join(" ")));
        }
        // **A name to a row**: `SQUARED CJK UNIFIED IDEOGRAPH-7121` and
        // `VARIATION SELECTOR-16` joined on one line read as one long name.
        // A code point the standard leaves unnamed (a control, private use)
        // has no row rather than an empty one.
        for name in ch.chars().filter_map(yumete_cjk::blocks::name) {
            out.push(("ime.lookup.name", name));
        }
        // The bytes are grouped by code point, so where one ends is never a
        // matter of decoding them in one's head.
        if !ch.is_empty() {
            let bytes: Vec<String> = ch.chars().map(yumete_cjk::blocks::utf8_bytes).collect();
            out.push(("ime.lookup.utf8", bytes.join(" · ")));
        }
        // 區塊問的是**底字**：一個異體字選擇符自己在 Variation Selectors
        // Supplement 裏，而讀者要知道的是那個漢字在哪一區。同狀態欄那一格。
        //
        // 名字照英文寫，和狀態欄一致：Unicode 的區塊名本來就是
        // 標準英文術語，拿它去別處查也是查英文。
        if let Some(block) = ch.chars().next().and_then(yumete_cjk::blocks::block_of) {
            out.push(("ime.lookup.block", block.to_string()));
        }
        Lookup {
            rows: out,
            divided: !found.is_empty(),
        }
    }

    /// **查一個字答得出東西嗎**——`空格 n` 空手回來時，說的是「表裏沒有這個
    /// 字」還是「根本沒有表」。
    ///
    /// 不建表，只問在不在：換一次方案就問一次，而建那一張要解析 3.2 MB。
    pub fn chaifen_available(&self) -> bool {
        !self.engine.annotations().is_empty()
            || has_builtin_chaifen()
            || chaifen_on_disk().is_some()
    }

    /// Whether this scheme can annotate at all — 拼音 has no 拆分 layer.
    pub fn annotations_available(&self) -> bool {
        self.engine.comments_available()
    }

    /// **The annotation modes**, pushed to the engine as yume's
    /// front ends push theirs: one profile per mode, by index. A mode with
    /// no field is kept, so the indices stay put, but left out of the round.
    pub fn set_annotation_modes(&mut self, modes: &[AnnotationMode]) {
        let profiles = modes
            .iter()
            .map(|mode| {
                let fields = CommentFields::parse_names(&mode.fields.join(" "))
                    .unwrap_or(CommentFields::NONE);
                CommentProfile::new(fields, fields.any())
            })
            .collect();
        self.annotation_modes = modes.to_vec();
        self.engine.set_comment_profiles(profiles);
        // The engine re-checks the mode in force against the new list; ask
        // again for the one wanted, which may be drawable now.
        let wanted = self.annotation_wanted.clone();
        self.set_annotation(wanted.as_deref());
    }

    /// The modes, in the order `/` steps through them.
    pub fn annotation_modes(&self) -> &[AnnotationMode] {
        &self.annotation_modes
    }

    /// The mode the candidates are annotated in; `None` is off.
    ///
    /// A scheme with no 字根 layer (拼音) draws its own fields whatever the
    /// mode, and the engine's mode is only on or off there; the name is then
    /// the one asked for, so the round does not rename it.
    pub fn annotation(&self) -> Option<&str> {
        let at = self.engine.comment_mode()?;
        if self.scheme_owns_fields() {
            if let Some(wanted) = self.annotation_wanted.as_deref() {
                return self
                    .annotation_modes
                    .iter()
                    .find(|m| m.name == wanted)
                    .map(|m| m.name.as_str());
            }
        }
        self.annotation_modes.get(at).map(|m| m.name.as_str())
    }

    /// **The scheme draws its own fields, whatever the mode** (拼音): the
    /// engine's own rule (`Engine::scheme_owns_comment_fields`, which is
    /// private). Its annotation is on or off, and [`Self::annotation`] names
    /// the mode kept for the scheme that comes after it.
    pub fn scheme_owns_fields(&self) -> bool {
        self.engine.schema.kind == yume_core::SchemeKind::Yinma
            && !self.engine.schema.annotation_enabled
    }

    /// Switch to a mode by name, or off with `None`; answers the mode now in
    /// force. A mode this scheme cannot draw falls to the first it can, as
    /// the engine decides; a scheme that cannot annotate at all stays off.
    pub fn set_annotation(&mut self, name: Option<&str>) -> Option<&str> {
        self.annotation_wanted = name.map(str::to_string);
        let at = name.and_then(|name| self.annotation_modes.iter().position(|m| m.name == name));
        let at = at.filter(|_| self.engine.comments_available());
        self.engine.set_comment_mode(at);
        self.annotation()
    }

    /// The next mode, as `/` while typing: off, each mode that draws
    /// something, off again.
    pub fn cycle_annotation(&mut self) -> Option<&str> {
        if !self.engine.comments_available() {
            return self.annotation();
        }
        self.engine.cycle_comment_mode();
        // Under 拼音 the round is on and off: off is off, and on keeps the
        // mode asked for, for the scheme that comes back after it.
        let on = self.engine.comment_mode().is_some();
        match (self.scheme_owns_fields(), on) {
            (true, true) if self.annotation_wanted.is_some() => {}
            (true, true) => {
                self.annotation_wanted = self.annotation_modes.first().map(|m| m.name.clone())
            }
            _ => self.annotation_wanted = self.annotation().map(str::to_string),
        }
        self.annotation()
    }

    /// Take the modes and the mode in force from the session this one
    /// replaces (a scheme switch builds a new one).
    pub fn carry_annotation_from(&mut self, old: &ImeSession) {
        self.set_annotation_modes(&old.annotation_modes);
        let mode = old.annotation_wanted.clone();
        self.set_annotation(mode.as_deref());
    }

    /// A word segmenter over this session's language model (Feature #63).
    ///
    /// The 詞頻表 and 詞彙表 are already loaded and reference-counted, so the
    /// segmenter shares them rather than holding a second copy of 1.25M entries.
    pub fn segmenter(&self) -> YumeSegmenter {
        YumeSegmenter::new(self.engine.unigram.clone(), self.engine.lexicon.clone())
    }

    /// A reader over this session's 字料層 and 讀音表 (Feature #234).
    ///
    /// The sibling of [`segmenter`](Self::segmenter), and it takes the same
    /// stance: the tables are already loaded and reference-counted, so `:ruby
    /// auto` shares them rather than opening `chaifen.ydiv` a second time.
    pub fn reader(&self) -> YumeReader {
        YumeReader::new(
            self.engine.annotations().clone(),
            self.engine.reading_table.clone(),
        )
    }

    // ---- 上屏方式 (commit method) ------------------------------------------

    /// The 上屏方式 in force: **when** a finished code goes to the page.
    ///
    /// 延遲（頂字）waits and pushes the *previous* code on the keystroke that
    /// cannot continue it; 唯一 goes as soon as a code has one candidate; 整句
    /// never goes on its own, and the whole sentence is confirmed with Space.
    ///
    /// This is the answer for the status line, so it is what is *in force* —
    /// which for 拼音 is 整句 whether or not anybody chose it, because a scheme
    /// with no 碼表 to look a segment up in has nothing else it could be.
    pub fn commit_strategy(&self) -> CommitStrategy {
        match self.commit_override() {
            // 拼音 has no 碼表 to look a segment up in, so the core pins its
            // decoder to 整句 whatever is asked of it — and a status line that
            // answered 「延遲」 there would be describing something the engine
            // is not doing.
            Some(cs) if !self.engine.fluency_only() => cs,
            _ => self.engine.effective_commit_strategy(),
        }
    }

    /// What the writer *asked for*, which is not the same question: `None` is
    /// 「whatever this scheme's own default is」, and it has to stay tellable
    /// apart from a choice, or carrying the setting across a scheme switch
    /// would pin 拼音's 整句 onto 靈明.
    pub fn commit_override(&self) -> Option<CommitStrategy> {
        self.engine.commit_overrides().preset
    }

    /// Choose the 上屏方式, or hand the question back to the scheme (`None`).
    ///
    /// It goes in as yume's *user layer* (`CommitOverrides`), which is the one
    /// that wins over both the engine default and a scheme file — the three
    /// layers are merged in the core so that every front end gets the same
    /// answer.
    pub fn set_commit_strategy(&mut self, cs: Option<CommitStrategy>) {
        self.engine.set_commit_overrides(CommitOverrides {
            preset: cs,
            ..CommitOverrides::default()
        });
    }

    /// The candidate page size (每頁候選數).
    pub fn page_size(&self) -> usize {
        self.engine.page_size
    }

    /// Set the candidate page size.
    pub fn set_page_size(&mut self, size: usize) {
        self.engine.page_size = size.max(1);
    }

    /// Which way the candidates are offered — the setting, not this frame's
    /// answer. [`Self::panel_is_full`] is the question a renderer asks.
    pub fn panel_display(&self) -> PanelDisplay {
        self.display
    }

    /// **這扇窗畫得下一個候選嗎。** 前端每一幀說一次；沒有前端的時候是「畫得下」。
    pub fn set_panel_has_room(&mut self, room: bool) {
        self.panel_room = room;
    }

    /// 同上，問。數字鍵那一道閘問的就是它。
    pub fn panel_has_room(&self) -> bool {
        self.panel_room
    }

    /// Set it.
    pub fn set_panel_display(&mut self, display: PanelDisplay) {
        self.display = display;
    }

    /// Where the composition in progress is shown — the setting.
    pub fn inline_preedit(&self) -> InlinePreedit {
        self.preedit
    }

    /// Set it.
    pub fn set_inline_preedit(&mut self, preedit: InlinePreedit) {
        self.preedit = preedit;
    }

    /// Whether the bordered box is drawn on **this** frame.
    ///
    /// `false` does not mean the candidates are nowhere: with the box off they
    /// are drawn across the command row instead. This question is
    /// the session's rather than the renderer's because it settles two things
    /// at once — which of the two shapes the candidates take, and where the
    /// code has left to stand.
    pub fn panel_is_full(&self) -> bool {
        // 快捷符號 has no inline form — 「一個分號」 is not a preview of
        // anything, and the letters to press are only on the panel. So that
        // mode draws its panel whatever the setting says.
        self.is_shortcut() || self.display == PanelDisplay::Box
    }

    /// The candidate that would land on the page if you pressed Space now.
    ///
    /// The **highlighted** one, not literally the first, so that moving the
    /// highlight moves what the sentence reads. Empty when nothing is being
    /// composed, or when the engine has found nothing to offer.
    pub fn top_candidate(&self) -> String {
        if !self.is_composing() {
            return String::new();
        }
        self.engine
            .page_candidates()
            .get(self.highlight())
            .cloned()
            .unwrap_or_default()
    }

    /// **內嵌的那一段**——要寫進正文的字，或者空的（不內嵌）。
    ///
    /// 三檔——候選面板的編碼欄不顯示，直接寫在編輯區，寫的是編碼或首選，或者不寫：
    /// [`InlinePreedit::Off`] 不內嵌，[`InlinePreedit::Composition`] 寫編碼，
    /// [`InlinePreedit::Preview`] 寫首選。
    ///
    /// Warning: **與面板畫不畫無關。** 面板照畫而正文裏站着首選，是一個合法的組合。
    pub fn inline_text(&self) -> String {
        if !self.is_composing() {
            return String::new();
        }
        match self.preedit {
            InlinePreedit::Off => String::new(),
            InlinePreedit::Composition => self.display_buffer(),
            InlinePreedit::Preview => self.top_candidate(),
        }
    }

    /// Whether the panel draws the code as its own column.
    ///
    /// 內嵌的時候不畫：那一段已經在正文裏了，面板再寫一遍就是同一串碼並排兩份。
    #[doc(hidden)]
    pub fn panel_shows_the_code(&self) -> bool {
        self.preedit.in_the_panel()
    }
}

/// Resolve one manifest entry's relative path (`charsets/common.ycs`) against
/// the search path, first directory wins.
/// **Where one manifest file could be, inside one data directory** — in the
/// order they are tried.
///
/// The manifest names its files with a `data/` in front (`data/symbols.ytab`,
/// `data/charsets/tonggui.ycs`), which is the layout of 宇浩's own source tree
/// and of the macOS bundle. Warning: **The Linux installer lays them flat**: `yuman`
/// puts `symbols.ytab`, `lang.ywtb`, `pinyin.yflb` and a `charsets/` directory
/// straight into `~/.local/share/yume/`. Same files, one level up.
///
/// 只找帶 `data/` 的那一份，那個目錄裏**明明有文件**，而 `:yume-where` 一路寫着
/// 「（沒有）」——找的是 `~/.local/share/yume/data/symbols.ytab`，那一份不在。
///
/// So the `data/` in front is tried first (every layout that has it is found
/// as before) and then stripped. Warning: **Only the leading `data/`**: `data/charsets/x.ycs`
/// becomes `charsets/x.ycs`, which is exactly where the flat layout keeps it.
pub fn data_paths_in(dir: &Path, relative: &str) -> Vec<PathBuf> {
    let joined = |rel: &str| {
        let mut path = dir.to_path_buf();
        // Manifest paths always use forward slashes, whatever the host.
        for part in rel.split('/') {
            path.push(part);
        }
        path
    };
    match relative.strip_prefix("data/") {
        Some(flat) => vec![joined(relative), joined(flat)],
        None => vec![joined(relative)],
    }
}

fn find_file(dirs: &[PathBuf], relative: &str) -> Option<PathBuf> {
    // **An absolute name is already the answer.** A 自定義方案's tables are not
    // in the manifest and not under any data directory — they sit in the slot
    // yume allocated for them, wherever that is — so [`slot_data_set`] names
    // them in full, and there is nothing here to resolve.
    let named = Path::new(relative);
    if named.is_absolute() {
        return named.is_file().then(|| named.to_path_buf());
    }
    for dir in dirs {
        if let Some(path) = data_paths_in(dir, relative)
            .into_iter()
            .find(|p| p.is_file())
        {
            return Some(path);
        }
    }
    // Then flat. The manifest lays its files out in `data/` and `schemes/`
    // because that is how yume's own bundle is arranged — but a writer who
    // unzipped a release into one folder, or a build script older than the
    // split, has every one of them side by side, and the names are distinctive
    // enough (`chaifen.ydiv`, `lang.ywl`, `lingming.ytab`) that the basename is a
    // safe second question. Nested wins, so a directory holding both is read
    // the way it was arranged.
    let name = relative.rsplit('/').next()?;
    if name != relative {
        for dir in dirs {
            let path = dir.join(name);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    None
}

/// **The tables the binary carries**: the full 宇浩拼音, 靈明 and
/// 星陳, with the language layer, packed by `yumete-tables`. Only the `yumete`
/// binary links that crate, so they are handed over at startup rather than
/// named here.
pub struct Carried {
    /// The bytes of one file by manifest name, unpacked.
    pub file: fn(&str) -> Option<Vec<u8>>,
    /// Whether the binary carries that file, without unpacking it.
    pub has: fn(&str) -> bool,
    /// Every name carried.
    pub names: fn() -> Vec<&'static str>,
    /// Which Yume release the files came from.
    pub version: Option<&'static str>,
}

static CARRIED: std::sync::OnceLock<Carried> = std::sync::OnceLock::new();

/// Hand over the tables the binary carries. Called once by `main`, before
/// [`discover`]; a test binary or another front end never calls it, and then
/// nothing is carried, as on a machine with no data.
pub fn carry(tables: Carried) {
    let _ = CARRIED.set(tables);
}

fn carried(name: &str) -> Option<Vec<u8>> {
    CARRIED.get().and_then(|c| (c.file)(name))
}

fn carries(name: &str) -> bool {
    carried_name(name).is_some()
}

/// The name `name` is carried under. A 碼表 has two forms, the compiled
/// `schemes/<stem>.ytab` and the source `schemes/<stem>.codes.txt`, and the
/// installed Yume may name one while the binary carries the other.
fn carried_name(name: &str) -> Option<String> {
    let carried = CARRIED.get()?;
    if (carried.has)(name) {
        return Some(name.to_string());
    }
    let other = match name.strip_suffix(code_source::SUFFIX) {
        Some(stem) => format!("{stem}.ytab"),
        None => format!("{}{}", name.strip_suffix(".ytab")?, code_source::SUFFIX),
    };
    (carried.has)(&other).then_some(other)
}

/// **Where a 碼表 built from its sources is kept**, so that it is built once.
/// Without this it is built on every start. Called by `main`; a test never
/// writes into the reader's cache.
pub fn keep_built_tables_in(dir: &Path) {
    yume_core::engine::set_recode_cache_dir(&dir.to_string_lossy());
}

/// **Where the 碼表 in use came from** (`:yume-which`): a file, the
/// binary's own (with Yume's version when known), or Yume's installed data
/// (pinyin has no table file of its own to name). This crate has no message
/// table, so the front end says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableSource {
    File(String),
    Builtin(Option<&'static str>),
    Installed,
}

/// One data file, found on disk or carried in the binary.
enum Found {
    Disk(PathBuf),
    /// Unpacked, and taken by the one loader that reads it. With the name it
    /// is carried under ([`carried_name`]).
    Carried(String, std::cell::RefCell<Vec<u8>>),
}

impl Found {
    fn path(&self) -> Option<&Path> {
        match self {
            Found::Disk(path) => Some(path),
            Found::Carried(..) => None,
        }
    }

    fn carried(&self) -> bool {
        matches!(self, Found::Carried(..))
    }

    /// The bytes. A carried file's are taken, not copied: a file is asked
    /// for once per load, and `lang.ygram` alone is 24 MB.
    fn bytes(&self) -> std::io::Result<Vec<u8>> {
        match self {
            Found::Disk(path) => std::fs::read(path),
            Found::Carried(_, bytes) => Ok(std::mem::take(&mut *bytes.borrow_mut())),
        }
    }
}

/// `relative` on disk, in the order of `dirs`, else in the binary.
///
/// **The disk wins, file by file**: an installed Yume is newer
/// than the snapshot this binary was built with, and a data set that lacks
/// one file (the sentence model, say) still gets that one from here.
fn locate(dirs: &[PathBuf], relative: &str) -> Option<Found> {
    if let Some(path) = find_file(dirs, relative) {
        return Some(Found::Disk(path));
    }
    if Path::new(relative).is_absolute() {
        return None;
    }
    let name = carried_name(relative)?;
    carried(&name).map(|bytes| Found::Carried(name, std::cell::RefCell::new(bytes)))
}

/// What [`ImeSession::glosses`] found about one character.
///
/// Two answers, not one: the rows to draw, and whether the 拆分表 had this
/// character at all. A symbol has a code point and no 拆法, and so does a 漢字
/// while no 碼表 is loaded — the rows look the same, and the sentence the
/// reader needs underneath them does not.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lookup {
    /// The fields, in the order they are drawn. Never empty: every character
    /// has a code point.
    ///
    /// **The name is a message tag** (`ime.lookup.code`), not words: this
    /// crate has no message table, and the panel says the name in the
    /// reader's language when it draws it (`messages/ime.toml`).
    pub rows: Vec<(&'static str, String)>,
    /// Whether the 拆分表 had this character.
    pub divided: bool,
}

/// Why [`ImeSession::from_table_file`] took no table. The front end words
/// it: this crate has no message table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableRefused {
    /// The file could not be read: its path and the system's reason.
    Unread(String),
    /// The file was read, and not one line of it is a code table's row.
    NoRows(PathBuf),
}

/// The message tag of the heading over one source's run of rows: the place
/// whose 字形 the 拆法 follows, or 兼 for a second 拆法 of the same shape.
fn source_tag(source: yume_core::annotation::ChaifenSource) -> &'static str {
    use yume_core::annotation::ChaifenSource;
    match source {
        ChaifenSource::G => "ime.lookup.source.mainland",
        ChaifenSource::T => "ime.lookup.source.taiwan",
        ChaifenSource::H => "ime.lookup.source.hong-kong",
        ChaifenSource::Jian(_) => "ime.lookup.source.compatible",
    }
}

/// **沒有方案也查得出一個字**。
///
/// 全息拆分表不分方案——每一個方案讀的都是這一張，而「這個字怎麼拆、怎麼讀、
/// 在哪幾個字集裏」是一個**還沒載碼表**的人也會問的問題。所以它和引擎分開住。
///
/// 兩條路，和碼表同一個次序：**磁碟上有就讀磁碟上那一份**（它是這臺機器的
/// `scripts/build.sh` 自己編的，比二進制裏那張新），沒有纔讀嵌進來的。
///
/// 沒有字根表，所以它答得出的只有字料層那幾行（宇浩全息拆分・讀音・注釋・
/// 字集・統一碼）；編碼要方案，見 [`ImeSession::glosses`]。
///
/// 只在真要用到的時候建一次：引擎手上有字料層的時候（＝載了方案、而且這臺機器
/// 裝了 `chaifen.ydiv`）這一支一輩子不跑，那 3.2 MB 也就不會在內存裏躺第二份。
fn shared_divisions() -> &'static AnnotationTable {
    static ONCE: std::sync::OnceLock<AnnotationTable> = std::sync::OnceLock::new();
    ONCE.get_or_init(|| {
        let mut table = AnnotationTable::new();
        let bytes = chaifen_on_disk()
            .and_then(|p| std::fs::read(p).ok())
            .or_else(|| carried(CHAIFEN));
        if let Some(bytes) = bytes {
            let _ = table.load_division_bytes(&bytes);
        }
        table
    })
}

/// **磁碟上那一份全息拆分表在哪**，沒有就是 `None`。
///
/// 名字只寫一遍：它在清單裏，而清單是載方案那條路也在讀的那一份。問「在不在」
/// 走這一支而不是 [`shared_divisions`]，因為後者要解析 3.2 MB，而換一次方案就
/// 會問一次。
fn chaifen_on_disk() -> Option<PathBuf> {
    let dirs = yumete_config::data_search_dirs();
    data_manifest::shared()
        .into_iter()
        .find(|f| matches!(f.kind, DataKind::Annotations))
        .and_then(|f| find_file(&dirs, &f.file))
}

/// **這一份二進制帶不帶全息拆分表**——`:yume-where` 那一行問的。
pub fn has_builtin_chaifen() -> bool {
    carries(CHAIFEN)
}

const CHAIFEN: &str = "data/chaifen.ydiv";

/// The file that makes `scheme` typable: its 碼表 for a 形碼 scheme, its
/// reading table for a 音碼 one.
fn essential_file(scheme: Scheme) -> Option<String> {
    let essential = match scheme.is_phonetic() {
        true => DataKind::Reading,
        false => DataKind::Table,
    };
    own_data_set(scheme)
        .into_iter()
        .find(|f| f.kind == essential)
        .map(|f| f.file)
}

/// Whether this binary carries `scheme`'s essential file.
fn carries_scheme(scheme: Scheme) -> bool {
    essential_file(scheme).is_some_and(|f| carries(&f))
}

/// **Where `scheme` would be typed from** (`ye --health`): the file it
/// cannot be typed without, found in `dirs` the way the loader finds it, or
/// the copy this binary carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableFound {
    Disk(PathBuf),
    Carried,
}

/// [`TableFound`] for `scheme`, or `None` when it is neither installed nor
/// carried. Looks at the disk and loads nothing.
pub fn table_found(scheme: Scheme, dirs: &[PathBuf]) -> Option<TableFound> {
    let file = essential_file(scheme)?;
    if let Some(path) = find_file(dirs, &file) {
        return Some(TableFound::Disk(path));
    }
    carries(&file).then_some(TableFound::Carried)
}

/// Whether this binary carries a scheme at all.
pub fn has_builtin_table() -> bool {
    !builtin_tables().is_empty()
}

/// **Which schemes this binary can type with on its own** (宇浩拼音, 靈明 and
/// 星陳, in full).
pub fn builtin_tables() -> Vec<Scheme> {
    [Scheme::PINYIN, Scheme::LINGMING, Scheme::XINGCHEN]
        .into_iter()
        .filter(|&s| carries_scheme(s))
        .collect()
}

/// Which Yume release the carried tables came from.
///
/// A table compiled into a binary is a *snapshot*, and a writer looking at a
/// candidate they do not recognise deserves to know how old the snapshot is
/// before they go looking for a bug in 宇浩.
pub fn builtin_version() -> Option<&'static str> {
    CARRIED.get().and_then(|c| c.version)
}

/// Why one entry of the factory data set is not in the engine (Feature #220).
///
/// Not a `bool`, which would make 「不在」 and 「在，而核心不收」 the same
/// answer. The second one is the one worth saying out loud: when a binary
/// format changes its magic, an older data directory keeps every file in place
/// and quietly stops answering. Nothing in the editor looks wrong; the 拆分
/// comments simply are not there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataFault {
    /// In none of the search directories. The ordinary case for optional data,
    /// and not worth interrupting anybody over.
    Missing,
    /// There, and the operating system would not hand it over.
    Unreadable(String),
    /// There and readable, and yume-core will not have it.
    Rejected {
        /// The core's own words — `bad division magic`, `truncated`, …
        reason: String,
        /// The 檔頭 this format expects against the one the file carries, when
        /// they differ and both are legible. This is the whole point of the
        /// feature: it names the *version* mismatch rather than the symptom.
        magic: Option<MagicMismatch>,
    },
    /// A `kind` this build of yumete was not compiled against — yume is newer
    /// than this binary. Skipped by design, and only a note.
    UnknownKind,
}

/// What a format's 檔頭 should say, and what this file's does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MagicMismatch {
    /// The magic this build of yume-core writes and reads.
    pub expected: String,
    /// The magic in the file, as far as it is printable.
    pub found: String,
}

/// One entry of the data set that did not make it into the engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataProblem {
    /// The manifest-relative name, which is what a writer will recognise —
    /// `chaifen.ydiv`, `schemes/lingming.ytab`.
    pub file: String,
    /// Which door of the engine it would have gone through.
    pub kind: DataKind,
    /// What went wrong.
    pub fault: DataFault,
}

impl DataProblem {
    /// Whether this is something the writer should be told without asking.
    ///
    /// A missing file is not: half the manifest is optional and a normal
    /// install is missing several. A file that is **there and refused** is —
    /// somebody put it there on purpose and it is doing nothing.
    pub fn is_loud(&self) -> bool {
        matches!(
            self.fault,
            DataFault::Unreadable(_) | DataFault::Rejected { .. }
        )
    }
}

/// The three-variant `BinaryError` that yume-core declares once per format, in
/// words. Four identical enums in four modules and no shared trait upstream, so
/// the `match` is written once and stamped out four times.
macro_rules! binary_reasons {
    ($($name:ident => $module:ident),* $(,)?) => {
        $(
            fn $name(e: yume_core::$module::BinaryError) -> String {
                match e {
                    yume_core::$module::BinaryError::BadMagic => "bad magic".to_string(),
                    yume_core::$module::BinaryError::Truncated => "truncated".to_string(),
                    yume_core::$module::BinaryError::Io(e) => e.to_string(),
                }
            }
        )*
    };
}

binary_reasons!(
    table_reason => code_table,
    reading_reason => fluency_table,
    weights_reason => unigram_table,
    lexicon_reason => lexicon,
);

/// The data set a scheme is made of, in load order: the shared files, then the
/// scheme's own.
///
/// `yume_core::data_manifest` is the one place that says so, and this hands it
/// on to a frontend that has no yume-core of its own to ask. It is also what
/// `build_engine` walks, so what a caller inspects is exactly what was
/// loaded.
///
/// **An entry that appears twice is loaded once.** The two halves of the
/// manifest overlap on purpose: `shared()` carries `data/pinyin.yflb` and
/// `for_scheme` appends a reading table to every scheme that did not name one
/// of its own — which, for the 形碼 schemes, is that same file. Parsing 13 MB
/// twice to end at the same table is a second or so of startup for nothing.
/// Only an *identical* entry is dropped: a scheme with a reading table of its
/// own names a different file, and it still loads last and still wins.
pub fn data_set(scheme: Scheme) -> Vec<DataFile> {
    let mut seen: Vec<(DataKind, String, String, i32)> = Vec::new();
    data_manifest::shared()
        .into_iter()
        .chain(own_data_set(scheme))
        .filter(|f| {
            let key = (f.kind, f.file.clone(), f.aux.clone(), f.slot);
            let fresh = !seen.contains(&key);
            if fresh {
                seen.push(key);
            }
            fresh
        })
        .collect()
}

/// The files that are **this scheme's own**, as against the shared ones.
///
/// Two answers behind one question, because a scheme is found two ways: the
/// manifest for one yume shipped, the slot directory for one the writer
/// imported. Everything downstream — [`data_set`], [`build_engine`]'s test for
/// which file makes this scheme typable, `:yume` reporting where it looked —
/// asks here and never has to know which kind it is holding.
fn own_data_set(scheme: Scheme) -> Vec<DataFile> {
    match slot_of(scheme) {
        Some(slot) => slot_data_set(slot),
        None => data_manifest::for_scheme(scheme.tag()),
    }
}

/// A 自定義方案's own files, named the way the manifest names a factory
/// scheme's — kind by kind, so one loader serves both.
///
/// The paths are **absolute** (see [`find_file`]): a slot is not under a data
/// directory and there is no relative name that would find it. The three that
/// matter are yume's own three, in yume's own order:
///
/// * `custom.ytab` — the 碼表 the writer's table compiled to. Without it the
///   scheme cannot be typed, which is what makes it the essential file here.
/// * `data/chaifen.ydiv` — the shared 字料層, exactly as every factory scheme
///   takes it: 讀音・字義・字集 are the language's, not the scheme's.
/// * `custom.yzg` — this scheme's 字根表, as the annotation entry's `aux`, so
///   the 拆分 drawn beside a candidate is written in **this** scheme's roots
///   rather than 靈明's. Its derived `custom.ycdv`, when the compile produced
///   one, travels with it by name — see the annotation arm of
///   [`load_data_file`].
///
/// No reading table is named, so `with_reading`'s factory rule — a scheme that
/// names none reads 拼音's — holds here too by way of the shared set.
fn slot_data_set(slot: &Slot) -> Vec<DataFile> {
    let file = |ext: &str| {
        slot.dir
            .join(format!("{}.{ext}", custom_scheme::STEM))
            .to_string_lossy()
            .into_owned()
    };
    vec![
        DataFile {
            kind: DataKind::Table,
            file: file("ytab"),
            aux: String::new(),
            slot: -1,
            required: true,
        },
        DataFile {
            kind: DataKind::Annotations,
            file: "data/chaifen.ydiv".to_string(),
            aux: file("yzg"),
            slot: -1,
            required: true,
        },
    ]
}

/// The magic this kind of file should begin with, when the format has one.
///
/// **The core's own answer** (`DataKind::magic`), not a table here:
/// a copy would rot on exactly the day the constant changes, which is the day
/// it matters, and a stale magic shows up only as the annotations silently
/// vanishing. A text format has no head to check
/// and answers `None`, and the reason from the loader stands on its own.
/// Naming each format's constant one by one would leave a kind that gains a
/// magic later unchecked.
pub fn expected_magic(kind: DataKind) -> Option<&'static [u8]> {
    Some(kind.magic().as_bytes()).filter(|m| !m.is_empty())
}

/// Compare the head of `path` against what its format expects.
///
/// `None` when they agree, when the format has no constant to compare against,
/// or when the file's head is not printable — a mismatch nobody can read is
/// worse than no mismatch at all, because it looks like the answer.
fn magic_mismatch(path: &Path, kind: DataKind) -> Option<MagicMismatch> {
    let want = expected_magic(kind)?;
    // The head, not the file: some of these are tens of megabytes, and this
    // runs on the failing path of a load that has already read them once.
    let mut head = vec![0u8; want.len()];
    let mut file = std::fs::File::open(path).ok()?;
    std::io::Read::read_exact(&mut file, &mut head).ok()?;
    let head = &head[..];
    if head == want {
        return None;
    }
    if !head.iter().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    Some(MagicMismatch {
        expected: String::from_utf8_lossy(want).into_owned(),
        found: String::from_utf8_lossy(head).into_owned(),
    })
}

/// Load one entry of the factory data set into `engine`.
///
/// This is yumete's copy of the one dispatch every Yume frontend has — the
/// `kind` of a [`DataFile`] says which door of the engine it goes through. An
/// unrecognised `kind` is skipped rather than treated as an error, so a yumete
/// built against an older `yume-core` still starts against newer data.
///
/// The error carries the core's own reason (Feature #220), which yume-core
/// returns.
fn load_data_file(
    engine: &mut Engine,
    dirs: &[PathBuf],
    file: &DataFile,
) -> Result<bool, DataProblem> {
    match load_data_file_in(engine, dirs, file) {
        // **An installed file this build cannot read is passed over for the
        // binary's copy**: an older Yume's format, or a
        // newer one's, would otherwise take a carried scheme down with it.
        Err(problem)
            if matches!(problem.fault, DataFault::Rejected { .. })
                && problem.file == file.file
                && carries(&file.file) =>
        {
            load_data_file_in(engine, &[], file).map_err(|_| problem)
        }
        other => other,
    }
}

fn load_data_file_in(
    engine: &mut Engine,
    dirs: &[PathBuf],
    file: &DataFile,
) -> Result<bool, DataProblem> {
    let at = |name: &str, fault: DataFault| DataProblem {
        file: name.to_string(),
        kind: file.kind,
        fault,
    };
    let Some(found) = locate(dirs, &file.file) else {
        return Err(at(&file.file, DataFault::Missing));
    };
    // The bytes, read from disk or unpacked from the binary. Only a file on
    // disk can be stale against this build, so only it has a 檔頭 worth
    // comparing on the failing path.
    let path = found.path().map(Path::to_path_buf);
    let rejected = |reason: String| DataFault::Rejected {
        reason,
        // A 碼表's source is text and has no 檔頭.
        magic: path
            .as_deref()
            .filter(|p| !code_source::is_source(&p.to_string_lossy()))
            .and_then(|p| magic_mismatch(p, file.kind)),
    };
    // A file on disk goes through the core's own path door, which maps it;
    // only a carried file is handed over as bytes.
    let p = match &path {
        Some(path) => match path.to_str() {
            Some(p) => Some(p.to_string()),
            // A path this host cannot spell in UTF-8. The core's doors take
            // `&str`, so there is nothing to try.
            None => {
                let why = DataFault::Unreadable("path is not UTF-8".into());
                return Err(at(&file.file, why));
            }
        },
        None => None,
    };
    let bytes = || {
        found
            .bytes()
            .map_err(|e| at(&file.file, DataFault::Unreadable(e.to_string())))
    };
    match file.kind {
        DataKind::Table => {
            let loaded = match (&p, &found) {
                // The source's other files are read from the same directory.
                (Some(p), _) if code_source::is_source(p) => code_source::open(p),
                // The source's other files come from the binary too: a 字根表
                // only fits the 拆分表 it was compiled against.
                (None, Found::Carried(name, _)) if code_source::is_source(name) => {
                    let part =
                        |n: &str| carried(n).ok_or_else(|| format!("{n} is not in the binary"));
                    SourceFiles::read(name, part).and_then(|files| files.load())
                }
                _ => {
                    let mut table = CodeTable::new();
                    match &p {
                        Some(p) => table.load_binary(p),
                        None => table.load_binary_bytes(&bytes()?),
                    }
                    .map(|()| table)
                    .map_err(table_reason)
                }
            };
            let table = loaded.map_err(|e| at(&file.file, rejected(e)))?;
            engine.set_table(Arc::new(table));
        }
        DataKind::Symbols => {
            let mut table = CodeTable::new();
            let loaded = match &p {
                Some(p) => table.load_binary(p),
                None => table.load_binary_bytes(&bytes()?),
            };
            if let Err(e) = loaded {
                return Err(at(&file.file, rejected(table_reason(e))));
            }
            engine.set_symbol_table(table);
        }
        DataKind::Reading => {
            let mut fluency = FluencyTable::new();
            let loaded = match &p {
                Some(p) => fluency.load_binary(p),
                None => fluency.load_binary_owned(bytes()?),
            };
            if let Err(e) = loaded {
                return Err(at(&file.file, rejected(reading_reason(e))));
            }
            engine.set_reading_table(Arc::new(fluency));
        }
        DataKind::Weights => {
            let mut unigram = UnigramTable::new();
            let loaded = match &p {
                Some(p) => unigram.load_binary(p),
                None => unigram.load_binary_owned(bytes()?),
            };
            if let Err(e) = loaded {
                return Err(at(&file.file, rejected(weights_reason(e))));
            }
            engine.unigram = Arc::new(unigram);
        }
        DataKind::Lexicon => {
            let mut lexicon = Lexicon::new();
            let loaded = match &p {
                Some(p) => lexicon.load_binary(p),
                None => lexicon.load_binary_owned(bytes()?),
            };
            if let Err(e) = loaded {
                return Err(at(&file.file, rejected(lexicon_reason(e))));
            }
            engine.lexicon = Arc::new(lexicon);
        }
        DataKind::Annotations => {
            // 全息拆分表 plus this scheme's 字根表; the divisions are shared by
            // every scheme, and pinyin takes them with no 字根表 at all.
            let divisions = DivisionTable::from_binary(&bytes()?)
                .map_err(|e| at(&file.file, rejected(e.to_string())))?;
            // The 字根表 is the *second* half of this entry, and losing it must
            // not cost the first: 拆分・讀音・字集 all come off the divisions,
            // and only 編碼 comes off the 字根表. So the annotations go in
            // either way, and a refused 字根表 is said afterwards.
            let divisions = Arc::new(divisions);
            let zigen_found = locate(dirs, &file.aux);
            let zigen = match zigen_found.as_ref() {
                Some(aux) => match aux.bytes() {
                    // The 字根表 has no exported magic of its own, so the
                    // core's sentence is the whole answer here.
                    Ok(bytes) => ZigenTable::from_binary(&bytes).map_err(|e| {
                        at(
                            &file.aux,
                            DataFault::Rejected {
                                reason: e.to_string(),
                                magic: None,
                            },
                        )
                    }),
                    Err(e) => Err(at(&file.aux, DataFault::Unreadable(e.to_string()))),
                },
                None => Ok(ZigenTable::default()),
            };
            let (zigen, problem) = match zigen {
                Ok(zigen) => (zigen, None),
                Err(problem) => (ZigenTable::default(), Some(problem)),
            };
            let mut table = AnnotationTable::with_tables(divisions, zigen);
            // **A 拆分 of its own travels with the 字根表, by name.** A scheme
            // that is not written in 宇浩's roots — every 自定義方案 compiled
            // with 部分注解, and any factory scheme that ships one — has its
            // derived divisions in a `.ycdv` beside its `.yzg`, under the same
            // stem, because the root ids in it index the inventory that `.yzg`
            // was built from and it is meaningless anywhere else. So it has no
            // manifest entry of its own and is picked up here, exactly as
            // yume's own loader picks it up.
            let derived = zigen_found
                .as_ref()
                .and_then(Found::path)
                .map(|p| p.with_extension("ycdv"));
            if let Some(derived) = derived {
                if derived.is_file() {
                    if let Ok(d) = CustomDivisions::load_binary(&derived.to_string_lossy()) {
                        table.attach_custom_divisions(d);
                    }
                }
            }
            engine.set_annotations(table);
            if let Some(problem) = problem {
                return Err(problem);
            }
        }
        DataKind::Charset => {
            let Some(&id) = usize::try_from(file.slot)
                .ok()
                .and_then(|i| NAMED_CHARSETS.get(i))
            else {
                let why = format!("no charset slot {}", file.slot);
                return Err(at(&file.file, rejected(why)));
            };
            let mut charset = Charset::new(id);
            let loaded = match &p {
                Some(p) => charset.load_binary(p).map_err(|e| e.to_string()),
                None => charset.load_binary_bytes(&bytes()?).map_err(str::to_string),
            };
            if let Err(e) = loaded {
                return Err(at(&file.file, rejected(e)));
            }
            if !engine.set_named_charset(id, charset) {
                let why = "the engine refused the charset".to_string();
                return Err(at(&file.file, rejected(why)));
            }
        }
        DataKind::Words => {
            let loaded = match &p {
                Some(p) => yume_core::word_whitelist::load_binary(p).map_err(|e| e.to_string()),
                None => {
                    yume_core::word_whitelist::load_binary_bytes(&bytes()?).map_err(str::to_string)
                }
            };
            match loaded {
                Ok(words) => engine.set_word_whitelist(words),
                Err(e) => return Err(at(&file.file, rejected(e))),
            }
        }
        DataKind::Grammar => {
            if let Err(e) = engine.load_packed_grammar_owned(bytes()?) {
                return Err(at(&file.file, rejected(e.to_string())));
            }
        }
        DataKind::SimpTrad => match String::from_utf8(bytes()?) {
            Ok(text) => engine.load_simp_trad_text(&text),
            Err(e) => return Err(at(&file.file, DataFault::Unreadable(e.to_string()))),
        },
        // A kind this yumete was not built against. The doc comment above has
        // promised since the beginning that these are skipped rather than
        // treated as errors — but the match was exhaustive, so yume adding a
        // kind broke the *build* instead. Now it does what it said.
        _ => return Err(at(&file.file, DataFault::UnknownKind)),
    }
    Ok(found.carried())
}

/// Assemble an engine for `scheme` from the compiled tables in `dirs`, and
/// from the binary's for what they lack. Returns the engine, whether the
/// scheme can actually be typed with, what would not load, and whether the
/// essential file came from the binary.
///
/// The list of files *is* `yume_core::data_manifest` — deliberately, because
/// that module exists to stop every frontend keeping its own copy that silently
/// rots, which is exactly what happened to the hand-written list this replaced.
///
/// Availability is yumete's own, lower bar, not the manifest's `required` flag:
/// composing needs the scheme's own dictionary and nothing else. Missing word
/// weights or charsets cost ranking and filtering, but an editor that can still
/// type 漢字 should not fall back to ASCII over them.
fn build_engine(scheme: Scheme, dirs: &[PathBuf]) -> (Engine, bool, Vec<DataProblem>, bool) {
    let mut engine = Engine::new(CodeTable::new());
    let mut dictionary = false;
    let mut carried = false;
    let mut problems = Vec::new();
    // Which file *is* this scheme: a 形碼 scheme is dead without its 碼表, a
    // 音碼 one decodes through its reading table and has no 碼表 at all. Asked
    // once — the answer walks the manifest, and the loop below is per file.
    let essential = match scheme.is_phonetic() {
        true => DataKind::Reading,
        false => DataKind::Table,
    };

    // **Its own table, not the shared one.** `data_set` is the shared files
    // plus this scheme's, and the shared set carries `data/pinyin.yflb` — so a
    // found 音碼 scheme that **names** a reading table of its own, and whose
    // file is not on disk, would be marked typable off 拼音's, and every
    // keystroke would decode as 拼音 under its name. That is the one this
    // closes; the schemes it matters for are the 冰雪 pair, which name
    // `schemes/snow/reading.yflb`.
    //
    // A scheme that names **no** reading is a different case and is left
    // alone: `data_manifest::for_scheme` ends in `with_reading`, which hands
    // that scheme `data/pinyin.yflb` on purpose — 拼音's readings *are* its
    // readings, which is how a 雙拼 scheme with only a syllable table of its
    // own is meant to work. So the file is in `own`, `is_own` is true, and the
    // scheme is typable, which is the right answer. 拼音 itself loses nothing
    // either: its manifest names that very file.
    let own = own_data_set(scheme);
    let is_own = |f: &DataFile| own.iter().any(|o| o.kind == f.kind && o.file == f.file);

    for file in data_set(scheme) {
        let loaded = match load_data_file(&mut engine, dirs, &file) {
            Ok(from_binary) => Some(from_binary),
            Err(problem) => {
                problems.push(problem);
                None
            }
        };
        if let Some(from_binary) = loaded.filter(|_| file.kind == essential && is_own(&file)) {
            dictionary = true;
            carried = from_binary;
        }
    }

    // Selecting the scheme sets fluency-only input and the commit strategy for
    // pinyin, so it comes after its tables are in place.
    match slot_of(scheme) {
        // **A slot is not on any factory list**, deliberately, so asking by tag
        // would answer `false` and leave the engine on the default 靈明 shape —
        // an imported scheme would type with 靈明's 最大碼長 and 終止鍵, which
        // is not a scheme anybody has. Its parameters come off its own manifest
        // instead, which is exactly what yume's own frontends do on 方案切換.
        Some(slot) => {
            let table = Arc::clone(&engine.table);
            // The compiled 碼表 is handed over so a manifest written before the
            // 反查引導鍵 was recorded can fill it in; it is already loaded, so
            // this costs a clone of an `Arc` and no read.
            let manifest = custom_scheme::load_manifest(&slot.dir, &table)
                .unwrap_or_else(|_| slot.manifest.clone());
            engine.set_scheme(manifest.schema());
            // 段界的裁判: `set_scheme` has just derived one from the 最大碼長
            // and the self-segmenting letters, and the 碼表's own answer — the
            // only one a 頂功 scheme can be read off — replaces it when the
            // compile learned one.
            if let Some(space) = manifest.code_space_for(&table) {
                engine.set_code_space(space);
            }
        }
        None => {
            engine.set_scheme_by_tag(scheme.tag());
        }
    }

    // Yume's 字集 and 單字派 defaults, until the session is told otherwise.
    Charsets::default().apply(&mut engine);
    SingleChars::default().apply(&mut engine);
    (engine, dictionary, problems, carried)
}

#[cfg(test)]
mod tests {
    use super::*;
    use yume_core::CodeTable;

    /// A tiny in-memory Lingming engine for driving the adapter without data
    /// files. Codes use format 2 (`code text`); `a` maps to 啊, `b` to 吧/八.
    fn synthetic_session() -> ImeSession {
        let mut table = CodeTable::new();
        table.load_text("a 啊\nb 吧 八\n");
        ImeSession::from_engine(Engine::new(table), Scheme::LINGMING)
    }

    /// **沒有方案也查得出一個字**：`空格 n` 不等方案。
    ///
    /// 全息拆分表不分方案，所以字料層那幾行不等方案。驗的是一個**空會話**——
    /// 和剛啓動、`[yume] start = false` 的那一刻逐字節相同。
    ///
    /// Warning: **取不到就跳過**：拆分表是編譯時從 `yume-release` 取的（或者從這臺
    /// 機器裝好的那一份拿的），離綫又沒裝的機器上這一條什麼也證明不了，同隔壁
    /// 那條出廠碼表的辦法。
    #[test]
    fn a_character_answers_with_no_scheme_loaded_at_all() {
        let ime = ImeSession::empty(Scheme::LINGMING);
        if !ime.chaifen_available() {
            return;
        }
        let got = ime.glosses("行");
        let named = |n: &str| {
            got.rows
                .iter()
                .find(|(name, _)| *name == n)
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(named("ime.lookup.full-division"), Some("彳亍"), "{got:?}");
        assert_eq!(named("ime.lookup.codepoint"), Some("U+884C"), "{got:?}");
        // **分隔符是空格，不是 `_` 和 `-`**：核心那兩個記號是
        // 存的寫法，讀的人看見的該是幾個並列的東西。
        assert_eq!(
            named("ime.lookup.reading"),
            Some("háng xíng héng xìng hàng"),
            "{got:?}"
        );
        assert!(
            named("ime.lookup.charset").is_some_and(|s| !s.contains('-')),
            "{got:?}"
        );
        // 字根層要方案，沒方案就一行都不該有。
        for gone in [
            "ime.lookup.code",
            "ime.lookup.segmented",
            "ime.lookup.division",
        ] {
            assert_eq!(named(gone), None, "{gone} 要方案纔算數：{got:?}");
        }
    }

    /// **一個字簇可以有好幾個碼位**——`㐂󠄁` 是 U+3402 ＋ 一個
    /// Plane-14 的異體字選擇符，而拆分表裏它自成一條（和光禿禿的 `㐂` 拆得不
    /// 一樣）。按碼位問只問得到頭一個。
    #[test]
    fn an_ivs_cluster_is_its_own_row_and_names_every_code_point() {
        let ime = ImeSession::empty(Scheme::LINGMING);
        if !ime.chaifen_available() {
            return;
        }
        let got = ime.glosses("\u{3402}\u{E0101}");
        let named = |n: &str| {
            got.rows
                .iter()
                .find(|(name, _)| *name == n)
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(
            named("ime.lookup.codepoint"),
            Some("U+3402 U+E0101"),
            "{got:?}"
        );
        assert!(named("ime.lookup.full-division").is_some(), "{got:?}");
    }

    /// **碼位和區塊答得了每一個字，不只是表裏那些**。
    ///
    /// 碼位和 Unicode 區塊不靠拆分表也算得出來，所以 `空格 n` 對每一個字都有用，
    /// 拆分表裏沒有的符號也一樣。
    #[test]
    fn every_character_has_a_code_point_and_a_block_even_a_symbol() {
        let ime = ImeSession::empty(Scheme::LINGMING);
        let named = |got: &Lookup, n: &str| {
            got.rows
                .iter()
                .find(|(name, _)| *name == n)
                .map(|(_, v)| v.clone())
        };
        // 一個符號：表裏沒有它，而這兩行照樣答得出。
        let got = ime.glosses("※");
        assert!(!got.divided, "符號不在拆分表裏");
        assert_eq!(
            named(&got, "ime.lookup.codepoint").as_deref(),
            Some("U+203B"),
            "{got:?}"
        );
        assert_eq!(
            named(&got, "ime.lookup.block").as_deref(),
            Some("General Punctuation"),
            "{got:?}"
        );
        // 一個拉丁字母也一樣。
        let got = ime.glosses("a");
        assert_eq!(
            named(&got, "ime.lookup.codepoint").as_deref(),
            Some("U+0061"),
            "{got:?}"
        );
        assert_eq!(
            named(&got, "ime.lookup.block").as_deref(),
            Some("Basic Latin"),
            "{got:?}"
        );
        // **區塊問的是底字**：異體字選擇符自己在別的區裏，而讀者問的是那個漢字。
        let got = ime.glosses("\u{3402}\u{E0101}");
        assert_eq!(
            named(&got, "ime.lookup.codepoint").as_deref(),
            Some("U+3402 U+E0101"),
            "{got:?}"
        );
        assert_eq!(
            named(&got, "ime.lookup.block").as_deref(),
            Some("CJK Unified Ideographs Extension A"),
            "{got:?}"
        );
        // 表裏有的字照舊報 `divided`，而那兩行擺在最後。
        if ime.chaifen_available() {
            let got = ime.glosses("行");
            assert!(got.divided, "{got:?}");
            let last: Vec<&str> = got.rows.iter().rev().take(4).map(|(n, _)| *n).collect();
            assert_eq!(
                last,
                [
                    "ime.lookup.block",
                    "ime.lookup.utf8",
                    "ime.lookup.name",
                    "ime.lookup.codepoint"
                ],
                "字的事實在最後：碼位、名稱、字節、區塊"
            );
        }
    }

    /// **Every character has its Unicode name and its UTF-8 bytes**, a
    /// letter, a 漢字 and an emoji alike — what helix's `:char` says too.
    #[test]
    fn a_character_says_its_name_and_its_bytes() {
        let ime = ImeSession::empty(Scheme::LINGMING);
        let all = |got: &Lookup, n: &str| -> Vec<String> {
            got.rows
                .iter()
                .filter(|(name, _)| *name == n)
                .map(|(_, v)| v.clone())
                .collect()
        };
        let got = ime.glosses("a");
        assert_eq!(
            all(&got, "ime.lookup.name"),
            ["LATIN SMALL LETTER A"],
            "{got:?}"
        );
        assert_eq!(all(&got, "ime.lookup.utf8"), ["61"], "{got:?}");
        let got = ime.glosses("\u{963B}");
        assert_eq!(
            all(&got, "ime.lookup.name"),
            ["CJK UNIFIED IDEOGRAPH-963B"],
            "{got:?}"
        );
        assert_eq!(all(&got, "ime.lookup.utf8"), ["e9 98 bb"], "{got:?}");
        // A cluster of two code points: a name to each, the bytes grouped.
        let got = ime.glosses("\u{1F21A}\u{FE0F}");
        assert_eq!(
            all(&got, "ime.lookup.codepoint"),
            ["U+1F21A U+FE0F"],
            "{got:?}"
        );
        assert_eq!(
            all(&got, "ime.lookup.name"),
            [
                "SQUARED CJK UNIFIED IDEOGRAPH-7121",
                "VARIATION SELECTOR-16"
            ],
            "{got:?}"
        );
        assert_eq!(
            all(&got, "ime.lookup.utf8"),
            ["f0 9f 88 9a · ef b8 8f"],
            "{got:?}"
        );
    }

    #[test]
    fn scheme_tags_round_trip() {
        for s in Scheme::all() {
            assert_eq!(Scheme::from_tag(s.tag()), Some(s));
        }
        assert_eq!(Scheme::from_tag("ling"), Some(Scheme::LINGMING));
        assert_eq!(Scheme::from_tag("拼音"), Some(Scheme::PINYIN));
        assert_eq!(Scheme::from_tag("nope"), None);
    }

    /// #211: 內嵌寫的是空格會取走的那一個，所以移動高亮就是在改句子。
    #[test]
    fn the_inline_candidate_follows_the_highlight() {
        let mut ime = synthetic_session();
        ime.set_inline_preedit(InlinePreedit::Preview);
        assert_eq!(ime.inline_text(), "", "nothing composed, nothing shown");
        ime.input('b');
        assert_eq!(ime.inline_text(), "吧");
        ime.move_highlight(1);
        assert_eq!(ime.inline_text(), "八");
        ime.escape();
        assert_eq!(ime.inline_text(), "");
    }

    /// **三檔各寫各的，而且和面板畫不畫無關**。
    #[test]
    fn the_preedit_is_its_own_dial() {
        let mut ime = synthetic_session();
        ime.input('b');
        // 出廠：不內嵌，編碼在面板第一列。
        assert_eq!(ime.inline_text(), "");
        assert!(ime.panel_shows_the_code());
        assert!(ime.panel_is_full(), "面板照畫");

        ime.set_inline_preedit(InlinePreedit::Composition);
        assert_eq!(ime.inline_text(), ime.display_buffer());
        assert!(!ime.panel_shows_the_code(), "正文裏有了，面板不再寫一遍");
        assert!(
            ime.panel_is_full(),
            "內嵌不把面板關掉——這正是 2026-09-27 報的缺口"
        );

        ime.set_inline_preedit(InlinePreedit::Preview);
        assert_eq!(ime.inline_text(), "吧");
        assert!(ime.panel_is_full());
    }

    /// With the box off the candidates are on the command row, so there is
    /// nothing left for a key to summon — `Tab` is the 字典.
    #[test]
    fn the_box_is_the_setting_and_nothing_else() {
        let mut ime = synthetic_session();
        ime.set_panel_display(PanelDisplay::Bottom);
        ime.input('b');
        assert!(
            !ime.panel_is_full(),
            "the candidates are on the command row"
        );
        ime.set_panel_display(PanelDisplay::Box);
        assert!(ime.panel_is_full());
    }

    #[test]
    fn scheme_cycles_in_order() {
        assert_eq!(Scheme::LINGMING.next(), Scheme::XINGCHEN);
        assert_eq!(Scheme::PINYIN.next(), Scheme::LINGMING);
    }

    #[test]
    fn the_commit_method_is_the_writers_and_it_changes_what_a_key_does() {
        // 唯一上屏: `a` is 啊 and nothing else, so the code is finished the
        // moment it is typed and the character goes without a Space. Under
        // 延遲 the same key waits (Feature #209).
        let mut s = synthetic_session();
        assert_eq!(s.commit_strategy(), CommitStrategy::Delayed);
        assert_eq!(s.commit_override(), None, "nobody has chosen yet");
        s.input('a');
        assert_eq!(s.take_committed(), "", "延遲 waits");
        s.escape();

        s.set_commit_strategy(Some(CommitStrategy::Unique));
        assert_eq!(s.commit_strategy(), CommitStrategy::Unique);
        s.input('a');
        assert_eq!(s.take_committed(), "啊", "唯一 goes on its own");
        // 吧/八 share `b`, so even 唯一 has to ask.
        s.input('b');
        assert_eq!(s.take_committed(), "");
        s.escape();

        // 整句 never goes on its own, whatever the code.
        s.set_commit_strategy(Some(CommitStrategy::Fluency));
        s.input('a');
        assert_eq!(s.take_committed(), "");
    }

    #[test]
    fn feeds_input_shows_candidates_and_commits() {
        let mut s = synthetic_session();
        assert!(s.is_chinese());
        s.input('b');
        assert!(s.is_composing());
        let cands = s.page_candidates();
        assert!(
            cands.iter().any(|c| c.text == "吧"),
            "expected 吧 among {cands:?}"
        );
        // Space commits the highlighted (first) candidate.
        s.space();
        assert_eq!(s.take_committed(), "吧");
        assert!(!s.is_composing());
    }

    #[test]
    fn select_in_page_picks_a_specific_candidate() {
        let mut s = synthetic_session();
        s.input('b');
        // Index 1 on the page is 八.
        s.select_in_page(1);
        assert_eq!(s.take_committed(), "八");
    }

    #[test]
    fn backspace_reports_whether_it_consumed() {
        let mut s = synthetic_session();
        s.input('b');
        assert!(s.backspace()); // consumed a buffer char
        assert!(!s.is_composing());
        assert!(!s.backspace()); // nothing left to delete
    }

    #[test]
    fn toggle_language_switches_between_chinese_and_ascii() {
        let mut s = synthetic_session();
        assert!(s.is_chinese());
        s.toggle_language();
        assert!(!s.is_chinese());
        s.toggle_language();
        assert!(s.is_chinese());
    }
}

#[cfg(test)]
mod data_faults {
    use super::*;

    /// A data directory with one file in it, written by hand.
    fn dir_with(name: &str, bytes: &[u8], tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("yumete-fault-{tag}-{}", std::process::id()));
        let path = dir.join(name.replace('/', std::path::MAIN_SEPARATOR_STR));
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("fixture dir");
        }
        std::fs::write(&path, bytes).expect("fixture file");
        dir
    }

    /// The manifest entry for one kind, whatever it is called this month.
    ///
    /// 拆分 is per-scheme (the 字根表 is), so the search covers both halves of
    /// what a session loads rather than only the shared list.
    fn entry(kind: DataKind) -> DataFile {
        data_manifest::shared()
            .into_iter()
            .chain(data_manifest::for_scheme(Scheme::LINGMING.tag()))
            .find(|f| f.kind == kind)
            .expect("the manifest has one of these")
    }

    /// The whole point of #220: a file **left over from an older Yume** is
    /// present, is refused, and must be distinguishable from one that was never
    /// installed. When a format changes its magic, every old data directory
    /// loses its 拆分 comments without a word.
    #[test]
    fn an_old_file_says_which_version_it_is() {
        let entry = entry(DataKind::Annotations);
        let mut old = b"YDV20260828".to_vec();
        old.extend_from_slice(&[0u8; 64]);
        let dir = dir_with(&entry.file, &old, "old");

        let mut engine = Engine::new(CodeTable::new());
        let problem = load_data_file(&mut engine, &[dir], &entry).expect_err("refused");
        assert_eq!(problem.file, entry.file);
        assert!(
            problem.is_loud(),
            "an installed file that does nothing is loud"
        );
        let DataFault::Rejected { reason, magic } = &problem.fault else {
            panic!("expected a rejection, got {:?}", problem.fault);
        };
        assert!(!reason.is_empty(), "the core's own words are the reason");
        let magic = magic.as_ref().expect("both magics are printable ASCII");
        assert_eq!(magic.found, "YDV20260828");
        assert_eq!(
            magic.expected,
            String::from_utf8_lossy(yume_core::division::MAGIC)
        );
    }

    /// A file that is not there is **not** loud. Half the manifest is optional
    /// and an ordinary install is missing several; if those spoke up, the one
    /// line that matters would be buried.
    #[test]
    fn a_file_that_was_never_installed_is_quiet() {
        let entry = entry(DataKind::Annotations);
        let mut engine = Engine::new(CodeTable::new());
        let problem = load_data_file(&mut engine, &[PathBuf::from("/no/such/dir")], &entry)
            .expect_err("missing");
        assert_eq!(problem.fault, DataFault::Missing);
        assert!(!problem.is_loud());
    }

    /// Bytes that are not a header at all: there is a reason, and no mismatch
    /// to show. A 檔頭 nobody can read is worse than none, because it looks
    /// like the answer.
    #[test]
    fn unreadable_bytes_give_a_reason_and_no_magic() {
        let entry = entry(DataKind::Annotations);
        let dir = dir_with(&entry.file, &[0xff; 40], "junk");
        let mut engine = Engine::new(CodeTable::new());
        let problem = load_data_file(&mut engine, &[dir], &entry).expect_err("refused");
        let DataFault::Rejected { reason, magic } = &problem.fault else {
            panic!("expected a rejection, got {:?}", problem.fault);
        };
        assert!(!reason.is_empty());
        assert!(magic.is_none(), "not printable, so not shown");
    }

    /// The session keeps them, which is what `:yume` reads.
    #[test]
    fn a_session_remembers_what_did_not_load() {
        let entry = entry(DataKind::Annotations);
        let mut old = b"YDV20260828".to_vec();
        old.extend_from_slice(&[0u8; 64]);
        let dir = dir_with(&entry.file, &old, "session");
        let ime = ImeSession::new(Scheme::LINGMING, vec![dir]);
        let loud: Vec<&DataProblem> = ime.problems().iter().filter(|p| p.is_loud()).collect();
        assert_eq!(loud.len(), 1, "only the one that is there and refused");
        assert_eq!(loud[0].file, entry.file);
        // Everything else in that directory is simply absent, and the session
        // still carries those — quietly.
        assert!(ime.problems().len() > 1);
    }
    /// #220: the manifest's two halves overlap, and the overlap is loaded once,
    /// not twice — 13 MB of 讀音表 parsed a second time would arrive at the
    /// same table.
    #[test]
    fn the_data_set_names_每一份_once() {
        for scheme in Scheme::all() {
            let set = data_set(scheme);
            let mut seen: Vec<(DataKind, &str, &str, i32)> = Vec::new();
            for f in &set {
                let key = (f.kind, f.file.as_str(), f.aux.as_str(), f.slot);
                assert!(!seen.contains(&key), "{scheme:?} names {} twice", f.file);
                seen.push(key);
            }
            // And the reason it can happen: `shared()` carries the 讀音表 and
            // `for_scheme` appends one to a scheme that has none of its own.
            assert!(
                set.iter().filter(|f| f.kind == DataKind::Reading).count() <= 1,
                "{scheme:?} loads more than one 讀音表"
            );
        }
    }

    /// A `.ydiv` yume-core accepts and a `.yzg` it refuses arrive as one
    /// manifest entry. Losing the second must not cost the first: 拆分・讀音・
    /// 字集 are all off the divisions, and only 編碼 is off the 字根表.
    #[test]
    fn a_refused_字根表_keeps_the_拆分表_that_was_good() {
        let dir = std::env::temp_dir().join(format!(
            "yumete-zigen-fault-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let entry = data_set(Scheme::LINGMING)
            .into_iter()
            .find(|f| f.kind == DataKind::Annotations)
            .expect("拆分 is in the manifest");
        let lay = |relative: &str, bytes: &[u8]| {
            let mut path = dir.clone();
            for part in relative.split('/') {
                path.push(part);
            }
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("fixture dir");
            std::fs::write(&path, bytes).expect("fixture file");
        };
        // The smallest 拆分表 the core will have: one 字根 and no entries.
        let mut ydiv = yume_core::division::MAGIC.to_vec();
        ydiv.extend_from_slice(&1u32.to_le_bytes()); // one root
        ydiv.extend_from_slice(&(u32::from('木')).to_le_bytes());
        for _ in 0..3 {
            ydiv.extend_from_slice(&0u32.to_le_bytes()); // labels, 讀音, 注釋
        }
        lay(&entry.file, &ydiv);
        lay(&entry.aux, "not a 字根表 at all".as_bytes());

        let mut engine = Engine::new(CodeTable::new());
        let problem = load_data_file(&mut engine, std::slice::from_ref(&dir), &entry)
            .expect_err("the 字根表 is refused");
        let _ = std::fs::remove_dir_all(&dir);

        // The problem names the 字根表, not the 拆分表 …
        assert_eq!(problem.file, entry.aux);
        assert!(matches!(problem.fault, DataFault::Rejected { .. }));
        // … and the 拆分表 is in the engine anyway.
        assert_eq!(engine.annotations().divisions().roots(), &['木']);
    }
}

#[cfg(test)]
mod holding {
    use super::*;

    /// **「挂上了」不等於「在用」**。
    ///
    /// 打開編輯器按兩下空格，要開起 yume，而不是說「輸入法交還給系統了」。會話一建
    /// 出來 `engaged` 就是 `true`，而碼表要第一次切到中文纔載——於是開機那一刻
    /// `engaged()` 答「開着」而屏幕上一個字都沒有，`空格 空格` 照它會去關一次。
    ///
    /// 要問「開着沒有」只許問 [`ImeSession::holding_the_keys`]。
    #[test]
    fn a_fresh_session_is_engaged_but_is_not_holding_the_keys() {
        let fresh = ImeSession::empty(Scheme::LINGMING);
        assert!(fresh.engaged(), "挂是挂上了");
        assert!(!fresh.available(), "可是手上沒有碼表");
        assert!(!fresh.holding_the_keys(), "所以鍵盤還不在它手裏");
    }
}

#[cfg(test)]
mod weeding {
    use super::*;

    /// A code table's own rows survive untouched — including the pathological
    /// ones a real table does have (an empty text field, a `#` line, CRLF).
    #[test]
    fn a_real_table_loses_nothing() {
        let table = "# 靈明\r\nai\t愛\r\nai\t哀\r\nzzz\t\r\n";
        let (kept, skipped) = weed_overlong(table);
        assert_eq!(skipped, 0);
        assert_eq!(kept, table);
    }

    /// The row from the crash report: 256 bytes of `a` where a code goes.
    /// One byte over is over — this is the format's limit, not a guess at
    /// what a sane code looks like.
    #[test]
    fn a_row_one_byte_too_long_goes_and_the_rest_stays() {
        let long = "a".repeat(FITS + 1);
        let text = format!("ai\t愛\n{long}\t天\n an\t安\n");
        let (kept, skipped) = weed_overlong(&text);
        assert_eq!(skipped, 1);
        assert_eq!(kept, "ai\t愛\n an\t安\n");

        let edge = format!("{}\t天\n", "a".repeat(FITS));
        let (kept, skipped) = weed_overlong(&edge);
        assert_eq!(skipped, 0);
        assert_eq!(kept, edge);
    }

    /// Which side is long does not matter: the format reads both orders, so
    /// this counts fields rather than deciding which one is the code.
    #[test]
    fn either_column_can_be_the_long_one() {
        let long = "字".repeat(FITS); // three bytes each — well over
        for text in [format!("ai\t{long}\n"), format!("{long}\tai\n")] {
            let (kept, skipped) = weed_overlong(&text);
            assert_eq!((kept.as_ref(), skipped), ("", 1));
        }
    }

    /// A file with no line ending at all is one row, and one row is all it
    /// takes: `:yume-table` pointed at a minified blob leaves nothing.
    #[test]
    fn a_file_of_one_enormous_line_leaves_nothing() {
        let one_line = "x".repeat(100_000);
        let (kept, skipped) = weed_overlong(&one_line);
        assert!(kept.is_empty());
        assert_eq!(skipped, 1);
    }

    /// End to end, from the report: the junk file loads, and the session says
    /// how much of it was not a 碼表. Prose has no codes at all, so it is
    /// refused outright — that half already worked.
    #[test]
    fn the_file_from_the_crash_report_says_what_it_lost() {
        let dir = std::env::temp_dir().join("yumete_weeding_344");
        std::fs::create_dir_all(&dir).expect("fixture dir");

        let junk = dir.join("junk.txt");
        let mut text = format!("{}\n", "a".repeat(FITS + 1));
        for i in 0..16 {
            text.push_str(&format!("line{i}\t行{i}\n"));
        }
        std::fs::write(&junk, &text).expect("fixture file");
        let session = ImeSession::from_table_file(&junk).expect("sixteen rows are a table");
        assert_eq!(session.table_skipped(), 1);

        let prose = dir.join("prose.txt");
        std::fs::write(&prose, "第一章\n\n那年冬天很冷。\n").expect("fixture file");
        assert!(matches!(
            ImeSession::from_table_file(&prose),
            Err(TableRefused::NoRows(_))
        ));

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod timing {
    use super::*;
    use std::time::Instant;

    /// Where a launch's time actually goes. A measurement, not an assertion:
    /// `cargo test -p yumete-ime --release what_startup_costs -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn what_startup_costs() {
        let t = Instant::now();
        let ime = ImeSession::language_only(Scheme::LINGMING);
        println!("language_only:      {:.1?}", t.elapsed());
        let t = Instant::now();
        let seg = ime.segmenter();
        println!(
            "segmenter():        {:.1?}  (available: {})",
            t.elapsed(),
            seg.is_available()
        );
        let t = Instant::now();
        let words =
            yumete_cjk::Segmenter::segment(&seg, "那年冬天下雪以後，她聽到了如竹笛般清脆的聲音。");
        println!(
            "first segment:      {:.1?}  ({} words)",
            t.elapsed(),
            words.len()
        );
        let t = Instant::now();
        for _ in 0..100 {
            let _ = yumete_cjk::Segmenter::segment(
                &seg,
                "那年冬天下雪以後，她聽到了如竹笛般清脆的聲音。",
            );
        }
        println!("100 more segments:  {:.1?}", t.elapsed());
        let t = Instant::now();
        let mut full = ImeSession::from_default_dirs(Scheme::LINGMING);
        println!(
            "碼表 (from_default_dirs): {:.1?} (available: {})",
            t.elapsed(),
            full.available()
        );
        let _ = &mut full;
    }
}

#[cfg(test)]
mod annotation_modes {
    use super::*;

    fn width(s: &str) -> usize {
        yumete_cjk::str_width(s)
    }

    /// Whole fields go, from the end, and `…` says some did.
    #[test]
    fn a_narrow_panel_leaves_out_whole_fields() {
        let fields = ["氵气", "vnk", "qì", "U+6C7D"];
        assert_eq!(fit_fields(&fields, 80, width), "氵气 · vnk · qì · U+6C7D");
        assert_eq!(fit_fields(&fields, 20, width), "氵气 · vnk · qì · …");
        assert_eq!(fit_fields(&fields, 12, width), "氵气 · …");
        // Not even the first: it is cut, never left out, and `…` follows.
        assert_eq!(fit_fields(&fields, 3, width), "氵…");
        // Never between a letter and its mark.
        assert_eq!(fit_fields(&["ae\u{301}b"], 2, width), "a…");
    }

    /// The hint's code: the fewest keys, a pick off the first counting one.
    #[test]
    fn a_session_with_a_table_holds_the_keys_in_chinese_from_the_start() {
        // `[ime] start = true` loads a table at launch and needs nothing more
        // to come up in Chinese: a session holds the keys once it has one.
        let ime = ImeSession::from_table_text(Scheme::LINGMING, "ab 天\n");
        assert!(ime.holding_the_keys(), "a table: the keys are yume's");
        assert!(ime.is_chinese(), "and in Chinese, not English");
        // Without a table, the keys stay the terminal's until `:yume`.
        assert!(!ImeSession::language_only(Scheme::LINGMING).holding_the_keys());
    }

    #[test]
    fn the_quickest_code_counts_a_pick_as_a_key() {
        let ime = ImeSession::from_table_text(
            Scheme::LINGMING,
            "xj 相\nxj 想\nxjk 想\nxjkl 相\nab 天\nabc 地\nab 地\n",
        );
        assert_eq!(ime.quickest_code("相"), Some(("xj".into(), 0)));
        // 想: second on `xj` costs three, first on `xjk` costs three; the first place wins.
        assert_eq!(ime.quickest_code("想"), Some(("xjk".into(), 0)));
        assert_eq!(ime.quickest_code("地"), Some(("abc".into(), 0)));
        assert_eq!(ime.quickest_code("人"), None);
        // Second on two keys beats first on four.
        let ime = ImeSession::from_table_text(Scheme::LINGMING, "xj 相\nxj 想\nxjkl 想\n");
        assert_eq!(ime.quickest_code("想"), Some(("xj".into(), 1)));
        assert_eq!(
            ImeSession::empty(Scheme::LINGMING).quickest_code("相"),
            None
        );
    }

    /// `/` while typing steps through the modes, then off, as yume's does;
    /// the modes are the config's, by name.
    #[test]
    fn slash_steps_through_the_modes() {
        let mut ime = ImeSession::from_table_text(
            Scheme::LINGMING,
            "xj 相 \u{2ff0}\u{6728}\u{76ee}\nxj 想 \u{2ff1}\u{76f8}\u{5fc3}\n",
        );
        ime.set_annotation_modes(&yumete_config::factory_annotation_modes());
        ime.input('x');
        ime.input('j');
        assert_eq!(ime.annotation(), None);
        let mut seen = Vec::new();
        for _ in 0..3 {
            assert!(ime.press_func('/'), "the engine takes `/` while typing");
            seen.push(ime.annotation().map(str::to_string));
        }
        assert_eq!(seen, [Some("multi".into()), Some("double".into()), None]);
        assert!(ime.is_composing(), "`/` typed nothing");
    }

    /// A mode with no field is left out of the round, and asking for it by
    /// name finds another.
    #[test]
    fn a_mode_with_nothing_ticked_is_skipped() {
        let mut ime =
            ImeSession::from_table_text(Scheme::LINGMING, "xj 相 \u{2ff0}\u{6728}\u{76ee}\n");
        let mut modes = yumete_config::factory_annotation_modes();
        modes[0].fields.clear();
        ime.set_annotation_modes(&modes);
        ime.input('x');
        assert_eq!(ime.cycle_annotation(), Some("double"));
        assert_eq!(ime.cycle_annotation(), None);
    }

    /// The mode asked for before a 碼表 is loaded is the one the next scheme
    /// starts in.
    #[test]
    fn the_mode_asked_for_outlives_the_session() {
        let mut cold = ImeSession::from_table_text(Scheme::LINGMING, "");
        cold.set_annotation(Some("double"));
        let mut full =
            ImeSession::from_table_text(Scheme::LINGMING, "xj 相 \u{2ff0}\u{6728}\u{76ee}\n");
        full.carry_annotation_from(&cold);
        assert_eq!(full.annotation(), Some("double"));
    }
}
