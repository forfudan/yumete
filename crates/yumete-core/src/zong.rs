//! 縱 (zong) — the text model behind [`Layout::Vertical`], Feature #61.
//!
//! Set vertically, "line" and "column" each mean two things, so yumete borrows
//! one unambiguous term: a **縱** (*zong*) is one run of text read top to
//! bottom, and successive 縱 stack from the right edge leftward. It is what a
//! line is in horizontal layout, and nothing else in yumete is named for it.
//!
//! A 縱 is a *visual* unit, not a buffer line: a paragraph (one logical line) is
//! soft-wrapped into as many 縱 as it needs, [`DEFAULT_ZONG_LENGTH`] graphemes
//! at a time. Novels are typeset at 24–32 characters per 縱 — beyond that the
//! eye loses the return sweep — so the wrap length is a deliberate typographic
//! setting, not "however tall the terminal happens to be".
//!
//! Every grapheme cluster occupies exactly one **slot**: one terminal row, two
//! cells wide. That keeps the grid square (a terminal cell is about 1:2), and it
//! is why the model counts graphemes rather than characters or display widths —
//! a 漢字 and a Latin letter each take one slot.
//!
//! The functions here are pure and local: they never build the whole document's
//! layout to answer a question about the cursor, so 縱-crossing motion costs one
//! walk of the current logical line. [`layout`] materialises the full list only
//! for the renderer, which needs to know how many 縱 precede the viewport.

use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use ropey::Rope;

use crate::ruby::Dialects;
use yumete_cjk::{grapheme_width, graphemes};

// The layout choice and the typographic defaults are CJK typesetting facts, not
// editor state, so they live in `yumete-cjk` and are re-exported here where the
// rest of the core reaches for them.
pub use yumete_cjk::vertical::{
    Layout, DEFAULT_ZONG_GAP, DEFAULT_ZONG_LENGTH, TATECHUYOKO_CLASSIC, TATECHUYOKO_MAX,
};

/// How a buffer is gridded into 縱.
///
/// Two settings travel together everywhere, so they travel as one value: the
/// wrap length, and whether `<ruby>` markup is *laid out* or left as the text it
/// is. Both change where a slot boundary falls, so any function that answers a
/// question about slots needs both — a cursor positioned under one and drawn
/// under the other would sit in the wrong row.
/// Not `Debug`/`PartialEq`: a page is partly two closures, and the useful
/// question about two grids is never whether they are equal but whether they
/// answer the same — which is what the differential tests ask.
#[derive(Clone, Copy)]
pub struct Grid<'a> {
    /// **Which characters of a line are not on the page** — the markup
    /// 所見即所得 takes off, as columns within the line.
    ///
    /// A hidden run joins the slot beside it rather than taking one of its
    /// own, so the cursor steps over `**` in one press and the 縱 length counts
    /// writing rather than asterisks — the same thing a ruby group's tags have
    /// always done.
    ///
    /// **Handed in, never re-derived.** Worked out here from the bare line
    /// (`markdown::spans(text)`, with no syntax and no block), a 縱書 page
    /// would eat the `**` inside a code fence, hide two asterisks where Typst
    /// has one, and hide four characters under `:syntax text`, while the
    /// horizontal page — which is *given* the answer, by
    /// [`crate::wrap::Measure`] — hides none. One document, two pages, and no
    /// test could see it, because each side would ask its own implementation.
    hidden: &'a dyn Fn(usize) -> Vec<(usize, usize)>,
    /// **Which document, and which version of it** — for the memo, and for
    /// nothing else.
    ///
    /// A laid-out paragraph is remembered so that a page of forty 縱 lays it
    /// out once rather than forty times, and the memo has to be able to say
    /// whether a remembered answer is about the text in front of it. Hashing
    /// the paragraph would answer that, and does in [`crate::wrap`] — but a
    /// 縱書 page asks per 縱, and hashing 500,000 characters forty times a
    /// frame costs more than the layout it was saving. The editor already
    /// knows: a buffer's id and its revision.
    ///
    /// `0` means「no stamp」— a grid built by hand, in a test — and nothing is
    /// remembered for it, because without a stamp two different documents look
    /// the same to the key.
    pub stamp: u64,
    /// Graphemes per 縱.
    pub zong_len: usize,
    /// Which ruby dialects are laid out as readings. Empty shows the markup as
    /// the text it is.
    pub ruby: Dialects,
    /// Whether a recognised ruby group's **reading** is dealt down the margin
    /// and its base centred against it — or the group is only the base, with
    /// its tags off the page (`:view-margin never`).
    ///
    /// Warning: **Not the same question as `ruby`**, and the reason this is a second
    /// field: turning the dialects off to hide the readings — which is what
    /// `:view-dense` did — left `<ruby>永<rt>ㄩㄥˇ</rt></ruby>` on the page as
    /// the source it is, tags and all. A page with no margin still reads the
    /// markup; it just has nowhere to put the reading.
    pub readings: bool,
    /// Which characters are drawn in their vertical form; see [`Forms`].
    pub forms: Forms,
    /// Whether 句讀 hang in the margin rather than taking a square each
    /// (標點旁置).
    pub hanging: bool,
    /// Whether every 句 opens a 縱 of its own (`:view-sentence`, Feature #237).
    ///
    /// A **view**: the file is not touched, which is the whole point — the
    /// manual has taught `:%s/。/。\n/g` for proofreading since the beginning,
    /// and that edits the manuscript to read it.
    pub sentences: bool,
    /// Which whole lines are not on the page (Feature #159) — by the same
    /// argument: one rule for folding a blank line, and both layouts ask it.
    folded: &'a dyn Fn(usize) -> bool,
    /// **Whether `line` is drawn as a row of a turned table**.
    ///
    /// Handed in rather than worked out here, for the same reason `hidden` is:
    /// the answer needs the page's layout, the table level and whether the line
    /// is inside a fence, and a second copy of that reasoning would be a second
    /// answer. A row that is drawn turned is not wrapped as prose is — it is
    /// laid out in its bands ([`turned_row`]) — and at 源碼, or inside a
    /// fence, no row is.
    table: &'a dyn Fn(usize) -> bool,
    /// **How deep each band of a turned row is**, decided for the whole table
    /// at once — see [`Bands`].
    ///
    /// A row cannot answer this about itself: a band is as deep as the
    /// fullest cell in that column, in every row of the table, and a band
    /// that ran deeper in one row than in the next would break the grid that
    /// turning the table was meant to keep.
    bands: &'a dyn Bands,
    /// The paragraph shown as the file has it: no indent, and its blank line
    /// back. `usize::MAX` for none.
    pub open_line: usize,

    /// **How many half-width characters share one slot** (緃中横) — `0` for
    /// none, and never more than [`TATECHUYOKO_MAX`].
    ///
    /// Zero by default. Turned sideways a pair reads as a syllable — `yume` set
    /// as `yu` over `me` invites the eye to read two of them — and one character
    /// to a row, hung right, is what a reader of vertical text expects. It stays
    /// available because a two-digit year genuinely does read better packed.
    ///
    /// **A count, not a switch**: a short word or number is set inline, and
    /// widening the 縱 for it is acceptable. Two is what fits the grid;
    /// a longer group is set in one row all the same and hangs out into the
    /// 行間, which is what print does with a three- or four-digit one. See
    /// [`TATECHUYOKO_MAX`] for where it stops and why.
    pub tatechuyoko: usize,
    /// How many empty squares open a paragraph (首行縮進).
    ///
    /// A Chinese paragraph is marked by an indent of two 字, not by a blank
    /// line — the blank line is Markdown's way of saying "new paragraph", and
    /// it costs a whole 縱 on the page.
    ///
    /// This is a **view**, never a rewrite: the file keeps its blank lines, so
    /// it still exports as the paragraphs it is. The indent is made of *padding
    /// slots* — the same thing a long reading already opens to make room for
    /// itself — which is why nothing downstream had to learn about it: the
    /// layout, the cursor, the mouse and the caret all read the slot list, and
    /// a padding slot holds no character for the cursor to sit on.
    pub indent: usize,
    /// **Text on the page the file has no bytes for** ([`crate::drawn`]).
    ///
    /// The exact inverse of `hidden`, and handed in for the same reason: the
    /// horizontal page is given the same answer by [`crate::wrap::Measure`],
    /// and a candidate the renderer alone knew about would put the caret, the
    /// wrap and the mouse on three different pages.
    ///
    /// A run stands in slots of its own — no characters, so `start == end` and
    /// the cursor steps past them exactly as it steps past the indent's. Each
    /// carries the ink it is drawn in, so that a note (#248) is not read as a
    /// word of the manuscript.
    drawn: &'a dyn Fn(usize) -> Vec<crate::drawn::Run>,
}

/// A page with every character on it — for callers that show the source as it
/// is, and for tests, which say what they mean by passing their own.
const NOTHING_HIDDEN: &dyn Fn(usize) -> Vec<(usize, usize)> = &|_| Vec::new();

/// A page with every line on it.
const NOTHING_FOLDED: &dyn Fn(usize) -> bool = &|_| false;
const NOTHING_TURNED: &dyn Fn(usize) -> bool = &|_| false;

/// No table measured: a turned row is then laid out as one 縱, unbroken.
struct Unmeasured;

impl Bands for Unmeasured {
    fn bands(&self, _line: usize, _room: usize) -> Option<std::rc::Rc<TableBands>> {
        None
    }
}

const NOTHING_MEASURED: &dyn Bands = &Unmeasured;

/// A page holding nothing but the file's own characters.
const NOTHING_DRAWN: &dyn Fn(usize) -> Vec<crate::drawn::Run> = &|_| Vec::new();

impl<'a> Grid<'a> {
    /// The same grid, told what is off the page: the markup, by line.
    pub fn with_hidden(self, hidden: &'a dyn Fn(usize) -> Vec<(usize, usize)>) -> Grid<'a> {
        Grid { hidden, ..self }
    }

    /// The same grid, told what stands on the page that the file has not got.
    pub fn with_drawn(self, drawn: &'a dyn Fn(usize) -> Vec<crate::drawn::Run>) -> Grid<'a> {
        Grid { drawn, ..self }
    }

    /// What is drawn into `line` that the file has no bytes for, in the order
    /// it is drawn.
    pub fn drawn_on(self, line: usize) -> Vec<crate::drawn::Run> {
        crate::drawn::compose((self.drawn)(line))
    }

    /// Which lines are drawn as rows of a turned table — see the field.
    pub fn with_turned_tables(self, table: &'a dyn Fn(usize) -> bool) -> Grid<'a> {
        Grid { table, ..self }
    }

    /// The same grid, told how deep the bands of a turned table are.
    pub fn with_bands(self, bands: &'a dyn Bands) -> Grid<'a> {
        Grid { bands, ..self }
    }

    /// The same grid with **no table measured** — what a table is measured
    /// through, so that measuring one can never ask for its own answer.
    pub fn without_bands(self) -> Grid<'a> {
        Grid {
            bands: NOTHING_MEASURED,
            ..self
        }
    }

    /// **Everything about the grid that changes how a line is laid out**, save
    /// the wrap length and what the closures answer — hashed by the layout's
    /// memo and by a turned table's, so the two cannot keep different lists.
    pub fn layout_key(&self, hasher: &mut impl Hasher) {
        (
            self.indent,
            self.hanging,
            self.sentences,
            self.tatechuyoko,
            self.ruby.bits(),
            self.readings,
            self.forms,
        )
            .hash(hasher);
    }

    pub fn with_folds(self, folded: &'a dyn Fn(usize) -> bool) -> Grid<'a> {
        Grid { folded, ..self }
    }

    /// The same grid, told which document and which version of it this is.
    pub fn with_stamp(self, stamp: u64) -> Grid<'a> {
        Grid { stamp, ..self }
    }

    /// Whether `line` is off the page altogether.
    pub fn folded(self, line: usize) -> bool {
        (self.folded)(line)
    }

    /// A grid with **nothing off the page** — the source as the file has it.
    ///
    /// Named the way [`crate::wrap::Measure::plain`] is named, and for the same
    /// reason: a page that was never told what is hidden or folded shows a
    /// different document from the one the reader is looking at, and a
    /// constructor called `new` does not say so at the call site. The page the
    /// editor draws is built by `Editor::grid_with`, which cannot leave them
    /// out.
    pub fn plain(zong_len: usize, ruby: Dialects) -> Grid<'static> {
        Grid {
            stamp: 0,
            zong_len: zong_len.max(1),
            ruby,
            readings: true,
            forms: Forms::Marks,
            hanging: false,
            sentences: false,
            tatechuyoko: 0,
            hidden: NOTHING_HIDDEN,
            folded: NOTHING_FOLDED,
            table: NOTHING_TURNED,
            bands: NOTHING_MEASURED,
            indent: 0,
            open_line: usize::MAX,
            drawn: NOTHING_DRAWN,
        }
    }

    /// The same grid, with `line` shown as the file has it.
    pub fn with_open_line(self, line: Option<usize>) -> Grid<'a> {
        Grid {
            open_line: line.unwrap_or(usize::MAX),
            ..self
        }
    }

    /// The same grid, opening each paragraph with `n` empty squares.
    pub fn with_indent(self, n: usize) -> Grid<'a> {
        Grid {
            indent: n.min(8),
            ..self
        }
    }

    /// The same grid, dealing readings down the margin or leaving a ruby group
    /// as its bare base.
    pub fn with_readings(self, on: bool) -> Grid<'a> {
        Grid {
            readings: on,
            ..self
        }
    }

    /// Which characters take their vertical form (the `:render` level's say).
    pub fn with_forms(self, forms: Forms) -> Grid<'a> {
        Grid { forms, ..self }
    }

    /// The same grid, hanging 句讀 in the margin.
    pub fn with_hanging(self, on: bool) -> Grid<'a> {
        Grid {
            hanging: on,
            ..self
        }
    }

    /// The same grid, opening a 縱 at every 句.
    pub fn with_sentences(self, on: bool) -> Grid<'a> {
        Grid {
            sentences: on,
            ..self
        }
    }

    /// The same grid, packing runs of up to `at_most` half-width characters
    /// into one slot. `0` packs nothing; more than [`TATECHUYOKO_MAX`] is that.
    pub fn with_tatechuyoko(self, at_most: usize) -> Grid<'a> {
        Grid {
            tatechuyoko: at_most.min(TATECHUYOKO_MAX),
            ..self
        }
    }

    /// The same grid at a different wrap length — what the renderer does once
    /// the terminal's height is known.
    pub fn with_zong_len(self, zong_len: usize) -> Grid<'a> {
        Grid {
            zong_len: zong_len.max(1),
            ..self
        }
    }
}

impl Default for Grid<'static> {
    fn default() -> Grid<'static> {
        Grid::plain(
            DEFAULT_ZONG_LENGTH,
            Dialects::only(crate::ruby::Dialect::Html),
        )
    }
}

/// **A turned table, as one of its rows is laid out against it**: how deep
/// each band is, and which way each band's cells are set.
///
/// Indexed by **stretch** — the runs of a row between its walls, counted from
/// before the first wall to after the last, so a row with `n` walls has
/// `n + 1` of them and the first and last are usually empty. Counted on the
/// row as it is laid out, not on its source, so a cell's depth is the slots
/// the page really gives it: hung 句讀, a reading, a drawn footnote mark and a
/// 緃中横 group all count the way they are drawn.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct TableBands {
    /// How many slots each stretch takes down the 縱.
    pub depths: Vec<usize>,
    /// Which way each stretch's cell is set within its band.
    pub aligns: Vec<crate::mdtable::Align>,
}

/// A band this deep or shallower keeps its depth when a turned table is too
/// long for its 縱 — see [`band_depths`].
pub const SHORT_BAND: usize = 6;

/// The least a long band is given when it has to share, while there is room.
pub const LONG_BAND_FLOOR: usize = 3;

/// **How deep each band of a turned table is drawn**, in 縱 slots, for 縱
/// that hold `room` slots. One entry per stretch ([`TableBands`]); the walls
/// between them take a slot each, and are counted in the room.
///
/// `natural` is how deep each band would have to be to hold its fullest cell
/// whole, and `least` the longest run in it that cannot be parted (a
/// character and the drawn slots that stand with it, `units`). The answer
/// is the one the preview gives its 年表 (`vtable` in `yumete-mdview`),
/// counted in whole slots:
///
/// - **When the table fits, every band is as deep as it wants.**
/// - Otherwise **a short band keeps its depth** (no more than
///   [`SHORT_BAND`]) — a column of years or names wrapped would read worse
///   than anything it saves — and **the long ones share what is left** in
///   proportion to what each wanted, none below [`LONG_BAND_FLOOR`]. A long
///   cell then wraps inside its band.
/// - **Still too long** — many columns, or a short room — every band deeper
///   than it must be gives way toward its least, in proportion, so no cell
///   runs past the foot of the page.
/// - If even that does not fit, the row runs long: there is no smaller table
///   to draw.
///
/// Spare slots left over by the rounding go to the bands that gave most, so
/// the table fills its 縱 as nearly as it can.
pub fn band_depths(natural: &[usize], least: &[usize], room: usize) -> Vec<usize> {
    let room = room.saturating_sub(natural.len().saturating_sub(1));
    let total: usize = natural.iter().sum();
    if total <= room {
        return natural.to_vec();
    }
    let floor = |i: usize| match natural[i] {
        0 => 0,
        n => least.get(i).copied().unwrap_or(1).clamp(1, n),
    };
    let short = |n: usize| n <= SHORT_BAND;
    let kept: usize = natural.iter().copied().filter(|&n| short(n)).sum();
    let long: usize = natural.iter().copied().filter(|&n| !short(n)).sum();
    let left = room.saturating_sub(kept);
    let mut bands: Vec<usize> = natural
        .iter()
        .enumerate()
        .map(|(i, &n)| match short(n) {
            true => n,
            false => (n * left / long.max(1)).clamp(LONG_BAND_FLOOR.max(floor(i)), n),
        })
        .collect();
    fill_up(&mut bands, natural, room, |i| !short(natural[i]));
    let given: usize = bands.iter().sum();
    let floors: usize = (0..bands.len()).map(floor).sum();
    if given > room && given > floors {
        let spare = room.saturating_sub(floors);
        let over = given - floors;
        let wanted = bands.clone();
        for (i, b) in bands.iter_mut().enumerate() {
            let lo = floor(i);
            *b = lo + (*b - lo) * spare / over;
        }
        fill_up(&mut bands, &wanted, room, |i| wanted[i] > floor(i));
    }
    bands
}

/// Hand the slots rounding left over, one at a time, to the bands that `may`
/// take one and are furthest short of what they `wanted` — the earlier band
/// first between two equally short, so the answer never depends on anything
/// but its arguments.
fn fill_up(bands: &mut [usize], wanted: &[usize], room: usize, may: impl Fn(usize) -> bool) {
    while bands.iter().sum::<usize>() < room {
        let next = (0..bands.len())
            .filter(|&i| may(i) && bands[i] < wanted[i])
            .max_by_key(|&i| (wanted[i] - bands[i], std::cmp::Reverse(i)));
        match next {
            Some(i) => bands[i] += 1,
            None => break,
        }
    }
}

/// **The one place the bands of a turned table are decided** — handed to the
/// grid, as `hidden` and `table` are, because the answer needs every row of
/// the table and this module only ever sees one.
///
/// Warning: **A pure function of the table and the room.** The answer must not
/// move with the caret, the viewport, or the order rows are asked in: a band
/// that deepened as the cursor crossed the table would redraw the whole table
/// under the reader on a key that changed nothing in it.
pub trait Bands {
    /// The bands of the turned row on `line`, for 縱 that hold `room` slots,
    /// or `None` when there is no table measured for it.
    fn bands(&self, line: usize, room: usize) -> Option<std::rc::Rc<TableBands>>;
}

/// One 縱: a single vertical run of text on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Zong {
    /// The logical (buffer) line this 縱 is a wrapped piece of.
    pub line: usize,
    /// Which piece of that line it is (`0` for the first).
    pub index_in_line: usize,
    /// Char index of the first character in the 縱.
    ///
    /// A turned table row wrapped into several 縱 holds its characters out of
    /// file order — each of its 縱 has a piece of every band — so there this
    /// is the *earliest* character the 縱 holds and [`end`](Self::end) one
    /// past the latest: the ranges of such a row's 縱 overlap, and the first
    /// of them spans the whole row. Every character in the range need not be
    /// in this 縱; every character in this 縱 is in the range.
    pub start: usize,
    /// Char index one past the last character in the 縱.
    pub end: usize,
    /// How many grapheme slots the 縱 fills.
    pub slots: usize,
}

impl Zong {
    /// Whether this 縱 starts a new paragraph (rather than continuing one).
    pub fn starts_line(&self) -> bool {
        self.index_in_line == 0
    }
}

/// Where the cursor sits in the 縱 grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    /// The logical line.
    pub line: usize,
    /// Which 縱 of that line.
    pub index_in_line: usize,
    /// The slot within the 縱, top to bottom.
    ///
    /// Equals the 縱's slot count when the cursor rests *past* the last
    /// character of a paragraph — the caret then sits on the spare row below
    /// the text, which is why the renderer reserves one row more than the wrap
    /// length.
    pub slot: usize,
    /// How many slots into the **logical line** the cursor is — the same
    /// measure a horizontal page calls its 列, counted down instead of across
    /// (#500).
    ///
    /// [`slot`](Self::slot) restarts at every 縱 because it is what the goal
    /// column is kept in; this one runs on through a wrapped paragraph, which
    /// is what the status line wants: 「竖排的纵＝横排的行，竖排的横＝横排的列」.
    pub slot_in_line: usize,
}

/// How many lines the 縱 grid covers.
///
/// This is ropey's own count, which treats a file's trailing newline as opening
/// one more (empty) line — deliberately, because that empty line is where the
/// caret sits after `o` or a closing Enter, and the horizontal view draws it
/// too. It is *not* [`crate::motion::last_line`], which hides that line so `j`
/// cannot walk onto it.
fn line_count(rope: &Rope) -> usize {
    rope.len_lines()
}

/// The characters of `line`, line break stripped — what the ruby parser and the
/// slot layout both work over.
pub fn line_chars(rope: &Rope, line: usize) -> Vec<char> {
    line_text(rope, line).chars().collect()
}

/// The text of `line` with its line break stripped.
fn line_text(rope: &Rope, line: usize) -> String {
    let mut text = rope.line(line).to_string();
    if text.ends_with('\n') {
        text.pop();
        if text.ends_with('\r') {
            text.pop();
        }
    }
    text
}

/// One row of a 縱: what it draws, and which characters it stands for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Slot {
    /// Char offset within the line where this row's text begins.
    pub start: usize,
    /// One past its last character. Equal to `start` for a padding row opened to
    /// make space for a long reading.
    pub end: usize,
    /// The two-cell body, punctuation already rotated. Empty for a padding row.
    pub text: String,
    /// The reading character drawn in the column to the right, if any.
    pub ruby: Option<char>,
    /// A 句讀 mark hung in the margin beside this character, if any.
    ///
    /// It shares the column with a reading, and wins it: the mark belongs
    /// against the character it follows, so the reading is the one that gives
    /// way (see [`line_slots_in`]).
    pub mark: Option<char>,
    /// The ink this row is drawn in, when it is not the file's own text
    /// ([`crate::drawn`]) — `None` for every character the file holds, and for
    /// the padding that opens a line.
    pub ink: Option<crate::drawn::Ink>,
}

impl Slot {
    /// Whether this row is [drawn](crate::drawn) rather than the file's own
    /// text — a candidate, a table's padding, a note.
    ///
    /// The ink answers it: everything the file holds has none, and so does the
    /// padding that opens a line, which stands for no characters and draws
    /// nothing.
    pub fn is_drawn(&self) -> bool {
        self.ink.is_some()
    }
}

/// Split a line into the rows a 縱 draws it as.
///
/// With `ruby` off this is just the slot run: one grapheme per row, half-width
/// alphanumerics paired 緃中横. With it on, a `<ruby>` group is *laid out*: the
/// markup disappears, the reading is dealt out down the ruby column, and the
/// base is centred over however many rows the reading needs. That spacing is
/// what real typesetting does and is why two adjacent readings never collide.
///
/// `hidden` says which characters of this line are off the page. The ranges are columns within the line and come from the editor — the same
/// answer the horizontal page is given. This function does not work them out
/// itself; see `Grid::hidden` for the three ways that goes wrong.
pub fn line_slots_in(text: &str, grid: Grid, hidden: &[(usize, usize)]) -> Vec<Slot> {
    let chars: Vec<char> = text.chars().collect();
    let groups = crate::ruby::groups(&chars, grid.ruby);
    let mut slots = Vec::new();
    // 首行縮進: empty squares before the paragraph's first character. They are
    // padding slots — no text, no reading, and `start == end == 0`, so a cursor
    // at the line's start resolves past them onto the first real character.
    if opens_a_paragraph(text) {
        for _ in 0..grid.indent {
            slots.push(Slot {
                start: 0,
                end: 0,
                text: String::new(),
                ruby: None,
                mark: None,
                ink: None,
            });
        }
    }
    let mut at = 0usize;
    // An opening bracket waits for the character it introduces, and that
    // character may be inside the next ruby group — 「<ruby>漢…. The wait has to
    // outlive the plain run, or the bracket is left behind as a row of its own
    // and the reader loses the very square hanging it was meant to save.
    let mut opening = None;
    // Which characters are markup rather than writing. A hidden run takes no
    // slot of its own; it joins the slot beside it, so the cursor steps over
    // `**` in one press and the wrap length counts writing.
    for group in &groups {
        push_plain(
            &mut slots,
            &chars,
            at,
            group.start,
            grid,
            &mut opening,
            hidden,
        );
        push_ruby(&mut slots, &chars, group, grid, &mut opening, hidden);
        at = group.end;
    }
    push_plain(
        &mut slots,
        &chars,
        at,
        chars.len(),
        grid,
        &mut opening,
        hidden,
    );
    // Markup at the very end of the line has no slot after it to join, so it
    // joins the one before — the line's last slot then covers it, and the
    // end-of-line caret still sits past the whole thing rather than inside it.
    let from = slots.last().map_or(0, |s| s.end);
    if from < chars.len()
        && (from..chars.len()).all(|i| hidden.iter().any(|&(a, b)| i >= a && i < b))
    {
        if let Some(last) = slots.last_mut() {
            last.end = chars.len();
        }
    }
    // Whatever is still waiting had nothing to hang on; it is drawn on its own.
    if let Some((at, mark)) = opening {
        slots.push(Slot {
            start: at,
            end: chars.len(),
            text: String::new(),
            ruby: None,
            mark: Some(mark),
            ink: None,
        });
    }
    slots
}

/// Put the line's drawn text into `slots`, before the character each run is
/// anchored at.
///
/// The runs take rows of their own, standing for no characters — so the 縱's
/// length counts them (a candidate takes room on the page like anything else)
/// while the cursor steps straight past them onto the file's own text, which
/// is what the indent's padding has always done.
fn insert_drawn(slots: &mut Vec<Slot>, chars_len: usize, grid: Grid, drawn: &[crate::drawn::Run]) {
    for run in drawn.iter().rev() {
        let text = &run.text;
        let anchor = run.column.min(chars_len);
        // Before the first row that holds the anchor's own character. Padding
        // is not that row — a candidate typed at the head of a paragraph
        // stands after the indent, not in front of it.
        let at = slots
            .iter()
            .position(|s| s.end > s.start && s.end > anchor)
            .unwrap_or(slots.len());
        let offsets = slot_offsets(text, grid.tatechuyoko);
        let body: Vec<char> = text.chars().collect();
        for (i, w) in offsets.windows(2).enumerate() {
            let piece: String = body[w[0]..w[1]].iter().collect();
            slots.insert(
                at + i,
                Slot {
                    start: anchor,
                    end: anchor,
                    text: rotate(&piece, grid.forms),
                    ruby: None,
                    mark: None,
                    ink: Some(run.ink),
                },
            );
        }
    }
}

/// Whether this line is a paragraph of prose, and so takes the indent.
///
/// Prose is what is left when the markup lead-ins are taken out: a heading, a
/// list item, a quote, a rule, a fence and a table row all carry their own
/// leading structure, and pushing them two squares right would say something
/// about them that is not true. The test is the first character or two, the
/// same few the block scan looks at.
pub(crate) fn opens_a_paragraph(text: &str) -> bool {
    let trimmed = text.trim_start();
    if trimmed.trim_end().is_empty() {
        return false;
    }
    // An indented line is already saying something about itself — **and a
    // Chinese manuscript indents with 　 (U+3000)**, not with spaces. 226 of
    // 紅樓夢's first 400 paragraphs open with two of them, and 395 of 三体's;
    // every one of those was getting two more squares on top.
    if text.starts_with([' ', '\t', '\u{3000}']) {
        return false;
    }
    // A `[` is only structure when it opens a footnote definition; a
    // paragraph may perfectly well begin with a link.
    if trimmed.starts_with("[^") {
        return false;
    }
    !trimmed.starts_with(['#', '=', '-', '*', '+', '>', '|', '`', '~'])
}

/// Lay out `chars[from..to]` as ordinary rows.
fn push_plain(
    slots: &mut Vec<Slot>,
    chars: &[char],
    from: usize,
    to: usize,
    grid: Grid,
    opening: &mut Option<(usize, char)>,
    hidden: &[(usize, usize)],
) {
    if from >= to {
        return;
    }
    // Markup that comes off the page joins the slot after it — or, at the end
    // of a run, the slot before it. Either way it is *inside* a slot, so a
    // motion crosses it in one step and the cursor never lands in text that is
    // not on the screen.
    let is_hidden = |at: usize| hidden.iter().any(|&(a, b)| at >= a && at < b);
    let mut swallowed: Option<usize> = None;
    let text: String = chars[from..to].iter().collect();
    let offsets = slot_offsets(&text, grid.tatechuyoko);
    for w in offsets.windows(2) {
        let body: String = chars[from + w[0]..from + w[1]].iter().collect();
        let at = from + w[0];

        if is_hidden(at) {
            swallowed = Some(swallowed.unwrap_or(at));
            continue;
        }

        // 標點旁置: a 句讀 mark stops being a row of its own and hangs beside the
        // character it follows. It joins that character's slot, so the wrap
        // length, the cursor and every motion agree that 「文。」 is one row.
        // …**whatever came off the page just before it**. A swallowed hidden
        // run must not stop the hanging, or 那年**冬天**。 takes a whole square
        // for its 。 while 那年冬天。 hangs it — 所見即所得 would quietly turn
        // 標點旁置 off. The run has somewhere to go in every branch below: it
        // joins whichever slot the mark joins.
        if grid.hanging && body.chars().count() == 1 {
            let mark = body.chars().next().expect("one character");
            // The half-width form is what hangs, and a mark that has none does
            // not hang at all — it keeps its square. So this is one question,
            // not two, and the two cannot disagree.
            if let Some(hung) = yumete_cjk::margin_form(mark) {
                // **An opener still waiting goes into the margin first.** It is
                // waiting for the character it introduces, and a mark is not
                // that character — left waiting, `（；，。` would attach the （
                // to whatever came *after* the three marks, giving its row a
                // start behind rows already pushed. `position` looks a caret up
                // in these rows with a binary search, which needs them in
                // document order and answers quietly with the wrong row when
                // they are not.
                if let Some((opened_at, _earlier)) = opening.take() {
                    // Warning: **Its own square, not an empty one with the glyph in
                    // the margin** (#231): an opener that never reached a base
                    // — `（（` or `（。` — is still a mark, and a blank square
                    // in the middle of the column is the one thing 標點旁置
                    // exists to avoid.
                    slots.push(Slot {
                        start: opened_at,
                        end: at,
                        text: rotate(
                            &chars[opened_at..at.min(chars.len())]
                                .iter()
                                .collect::<String>(),
                            grid.forms,
                        ),
                        ruby: None,
                        mark: None,
                        ink: None,
                    });
                    swallowed = None;
                    // That row covers everything from the bracket to here, the
                    // markup between them included. Leaving the run pending
                    // would hand the same characters to the row after it as
                    // well, and two rows holding one character is the same
                    // defect as none holding it.
                }
                if yumete_cjk::opens_a_pair(mark) {
                    // A second opener while one is already waiting — `（「` —
                    // reads down the margin in the order the two were written:
                    // the first has just taken a row of its own above, and this
                    // one waits in its place.
                    *opening = Some((swallowed.take().unwrap_or(at), hung));
                    continue;
                }
                match slots.last_mut() {
                    // The usual case: it joins the character it follows.
                    Some(previous) if previous.mark.is_none() && !previous.text.is_empty() => {
                        // The extension covers the hidden run between them too.
                        previous.end = from + w[1];
                        previous.mark = Some(hung);
                        swallowed = None;
                        continue;
                    }
                    // **Two marks running do not hang at all.** `。」` ends
                    // most sentences of Chinese dialogue, and only one of them
                    // can sit beside the character it follows — the second
                    // would take a margin row of its own with the text square
                    // beside it left empty, which is the hole a reader sees in
                    // the middle of the column.
                    //
                    // Print does not do that. JLREQ §3.1.4① and clreq §6.3.2.2
                    // set a 句點 followed by a closing bracket **solid**: each
                    // is a half-em glyph, and the pair fills exactly one em. A
                    // terminal square is two cells and each half-width mark is
                    // one, so the pair fills a square here too — and the
                    // margin, which can only ever hold one, is left out of it.
                    // (clreq §6.1.3 says the same from the other side: 連續標點
                    // 不作懸掛.)
                    //
                    // The first mark therefore comes back *out* of the margin
                    // and joins the second in a square of its own. Left to
                    // right within it, which is the order the file has them in.
                    // …and only when the two really are **consecutive marks**.
                    // In 「秋「冬」」 the 冬 slot also carries a mark, but that
                    // one is the *opener* waiting for the base it introduces,
                    // with 冬 written between them: pulling it out would put
                    // 「 after the character it opens.
                    //
                    // Warning: **…and only where both marks have a *true* narrow
                    // form** (#230). 。 and 、 are the ones: half-em glyphs
                    // whose right half is blank, which is what a bracket nests
                    // into. ？ and ！ fill their em — clreq §6.3.2 separates
                    // them from the 句號 group for exactly that — and the only
                    // narrow twin Unicode has for them is the **ASCII** mark,
                    // so squeezing wrote `?」` and `,」` into a manuscript set
                    // in Chinese. Those pairs do not hang at all: both marks
                    // come back and take a square each, which is what
                    // 連續標點不作懸掛 says anyway.
                    Some(previous)
                        if previous.end == at
                            && !previous.text.is_empty()
                            && at > from
                            && yumete_cjk::margin_form(chars[at - 1]).is_some()
                            && !yumete_cjk::opens_a_pair(chars[at - 1]) =>
                    {
                        let earlier = previous.mark.take().expect("a mark to unhang");
                        // The base keeps its own square; the mark that was
                        // hanging on it moves into the new one.
                        let earlier_at = previous.end.saturating_sub(1);
                        previous.end = earlier_at;
                        let solid = yumete_cjk::narrow_form(chars[at - 1]).is_some()
                            && yumete_cjk::narrow_form(mark).is_some();
                        if solid {
                            slots.push(Slot {
                                start: earlier_at,
                                end: from + w[1],
                                text: format!("{earlier}{hung}"),
                                ruby: None,
                                mark: None,
                                ink: None,
                            });
                            continue;
                        }
                        // Neither hangs: the earlier one goes back to a square
                        // of its own, full width, and so does this one.
                        slots.push(Slot {
                            start: earlier_at,
                            end: at,
                            text: rotate(&chars[at - 1].to_string(), grid.forms),
                            ruby: None,
                            mark: None,
                            ink: None,
                        });
                        slots.push(Slot {
                            start: at,
                            end: from + w[1],
                            text: rotate(&body, grid.forms),
                            ruby: None,
                            mark: None,
                            ink: None,
                        });
                        swallowed = None;
                        continue;
                    }
                    // **Anything else that finds the margin taken keeps its
                    // own square** — Feature #231.
                    //
                    // Warning: A margin row with the text square beside it
                    // **empty** is a hole in the middle of the column — and not
                    // a rare one: 秋「冬」」 makes two of
                    // them and 春（。）」 makes four, because a base already
                    // carrying an opener has no margin left to give. A row is
                    // a row either way, so putting the glyph in the square
                    // costs nothing and leaves nothing blank.
                    Some(_) => {
                        slots.push(Slot {
                            start: swallowed.take().unwrap_or(at),
                            end: from + w[1],
                            text: rotate(&body, grid.forms),
                            ruby: None,
                            mark: None,
                            ink: None,
                        });
                        continue;
                    }
                    // Nothing before it — a mark at the head of a paragraph
                    // has nothing to hang on, so it keeps its square.
                    None => {}
                }
            }
        }

        // A waiting opener takes this character's margin, and its own start, so
        // the cursor steps over the pair as one row.
        let (start, mark) = match opening.take() {
            Some((opened_at, mark)) => (opened_at, Some(mark)),
            None => (at, None),
        };
        let start = swallowed.take().unwrap_or(start).min(start);
        slots.push(Slot {
            start,
            end: from + w[1],
            text: rotate(&body, grid.forms),
            ruby: None,
            mark,
            ink: None,
        });
    }

    // A hidden run still pending when the run ends — the markup before a ruby
    // group, say — has no slot after it to join, so it joins the one before.
    // Left dropped, its characters would belong to no slot at all, and the
    // cursor could be put on one of them.
    //
    // …unless a bracket is still waiting. Its own row starts before this run
    // and is drawn covering the rest of the line, so handing the run to the
    // slot *before* the bracket would put those characters in two rows at once.
    if let Some(at) = swallowed.filter(|_| opening.is_none()) {
        match slots.last_mut() {
            Some(last) => last.end = last.end.max(to),
            // Nothing before it either: the whole run is markup, and it still
            // needs somewhere for the cursor to stand.
            None => slots.push(Slot {
                start: at,
                end: to,
                text: String::new(),
                ruby: None,
                mark: None,
                ink: None,
            }),
        }
    }
}

/// Lay out one ruby group: the base centred against its reading.
fn push_ruby(
    slots: &mut Vec<Slot>,
    chars: &[char],
    group: &crate::ruby::Ruby,
    grid: Grid,
    opening: &mut Option<(usize, char)>,
    hidden: &[(usize, usize)],
) {
    let base = group.base_text(chars);
    // No margin, no reading: the group is its base, laid out like any text,
    // and the tags come off the page all the same.
    // As it reads: a reading per character (`qì|xiàng` in the brace form)
    // is drawn with a space where the bar is.
    let reading: Vec<char> = match grid.readings {
        true => group
            .reading_of(chars)
            .replace(crate::ruby::SPLIT, " ")
            .chars()
            .collect(),
        false => Vec::new(),
    };
    let is_hidden = |at: usize| hidden.iter().any(|&(a, b)| at >= a && at < b);
    // The base's own rows, then as many more as the reading needs.
    //
    // **The base is text like any other**, so the markup in it comes off the
    // page like any other: `<ruby>**永和**<rt>` is 永和 in bold, and this
    // function was the one place that was never handed the answer — so 縱書
    // drew the asterisks that 橫排 hid, in the class of bug the page-as-data
    // refactor was written to close.
    let base_rows: Vec<(usize, usize)> = {
        let text: String = base.iter().collect();
        let squares: Vec<(usize, usize)> = slot_offsets(&text, grid.tatechuyoko)
            .windows(2)
            .map(|w| (group.base.0 + w[0], group.base.0 + w[1]))
            .collect();
        // A square with nothing left in it takes no row: it joins its
        // neighbour, exactly as a hidden run does in a plain one, so the rows
        // still tile the base and no character belongs to nothing.
        let mut rows: Vec<(usize, usize)> = Vec::new();
        for (a, b) in squares {
            let all_gone = (a..b).all(is_hidden);
            match rows.last_mut() {
                // A run held at the head joins the first row with writing in it.
                Some(last) if (last.0..last.1).all(is_hidden) => last.1 = b,
                Some(last) if all_gone => last.1 = b,
                _ => rows.push((a, b)),
            }
        }
        rows
    };
    // Where the reading goes relative to its base.
    //
    // Normally it brackets the base, which is centred in the span — mono-ruby
    // with spacing, and the tightest arrangement in which two adjacent readings
    // do not collide.
    //
    // With 句讀 hanging in the margin, they cannot share: a mark belongs against
    // the character it follows, on that character's own row, and the margin is
    // one cell wide. So the reading **gives way upward** — it takes the rows
    // above the base outright, opening a gap between this character and the one
    // before it, and leaving every row of the base free for a mark.
    let (rows, top) = if grid.hanging {
        (base_rows.len() + reading.len(), reading.len())
    } else {
        let rows = base_rows.len().max(reading.len()).max(1);
        (rows, (rows - base_rows.len()) / 2)
    };
    let rows = rows.max(1);
    // **And the reading is centred against the base** (JLREQ §3.3.6), which is
    // the same rule the base follows against the span two lines up. A reading
    // shorter than what it reads — 「上海話」 read 「zon」 — must not start at
    // the group's first row and stop two rows above the base's last, pointing
    // at the top character rather than at the word.
    //
    // Except when marks hang: there the reading has *taken* the rows above the
    // base outright so every base row is free for a mark, and centring it
    // would push it back down into them.
    let reading_top = match grid.hanging {
        true => 0,
        false => (rows - reading.len().min(rows)) / 2,
    };

    let base_end = base_rows.last().map_or(group.base.0, |&(_, b)| b);
    for row in 0..rows {
        let (start, end, body) = match row.checked_sub(top).and_then(|i| base_rows.get(i)) {
            Some(&(a, b)) => (
                a,
                b,
                (a..b)
                    .filter(|&i| !is_hidden(i))
                    .map(|i| chars[i])
                    .collect::<String>(),
            ),
            // A padding row stands for no characters of its own. It still has to
            // sit in document order — or the rows stop being sorted and nothing
            // can look the cursor up in them.
            //
            // **The group's own markup lives on the first of them.** Written as
            // `start = group.start` onto a row whose range is empty, `<ruby>`
            // would belong to no slot at all, the caret for those six
            // characters would collapse onto a blank square, and with 標點旁置
            // on it would happen to *every* ruby group.
            None if row == 0 => (group.start, group.base.0, String::new()),
            None if row < top => (group.base.0, group.base.0, String::new()),
            None => (base_end, base_end, String::new()),
        };
        slots.push(Slot {
            start,
            end,
            text: rotate(&body, grid.forms),
            ruby: row
                .checked_sub(reading_top)
                .and_then(|i| reading.get(i))
                .copied(),
            mark: None,
            ink: None,
        });
    }
    // The very first row owns the whole group's markup, so a cursor stepping
    // over it steps over the tags too rather than into them.
    let first_row = slots.len().checked_sub(rows);
    if let Some(first) = first_row.and_then(|i| slots.get_mut(i)) {
        first.start = group.start;
    }
    // A bracket that was waiting for the character this group annotates hangs
    // against the base's *first* row — the row the reader sees the base on —
    // rather than being left behind as a row of its own before the group.
    if let Some((opened_at, mark)) = opening.take() {
        // The base's first row — or, when the base is empty (`<ruby><rt>…`),
        // the group's first row, which is the one the reader sees. Without the
        // fallback the index landed one past the end, the bracket was put back,
        // and it came out later with a `start` behind rows already pushed:
        // unsorted rows, which `position` binary-searches.
        let base_row = slots
            .len()
            .checked_sub(rows.saturating_sub(top))
            .filter(|&i| i < slots.len())
            .or(first_row);
        match base_row.and_then(|i| slots.get_mut(i)) {
            Some(slot) if slot.mark.is_none() => {
                slot.mark = Some(mark);
                // The bracket's own character belongs to the group's **first**
                // row, not to the base's. Giving it to the base pulled that row
                // behind the padding rows above it, and `position` looks a
                // caret up with a binary search — which needs the rows sorted,
                // and quietly answered with the wrong one when they were not.
                if let Some(first) = first_row.and_then(|i| slots.get_mut(i)) {
                    first.start = opened_at.min(first.start);
                }
            }
            // Its row is already spoken for; put the bracket back to be drawn
            // on its own rather than dropping it.
            _ => *opening = Some((opened_at, mark)),
        }
    }
    if let Some(last) = slots.last_mut() {
        last.end = group.end;
    }
}

/// **Which characters take their vertical presentation form** — decided by the
/// `:render` level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Forms {
    /// `:render off`: the file's own characters, 。 and 「 as typed.
    Source,
    /// `:render basic`: the CJK marks, 。→︒ and 「→﹁.
    #[default]
    Marks,
    /// `:render full`: the curly quotes too, “”→﹃﹄ and ‘’→﹁﹂.
    Quotes,
}

/// Substitute the vertical presentation form, if the body is a lone character
/// that has one at this level.
fn rotate(body: &str, forms: Forms) -> String {
    let mut chars = body.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return body.to_string();
    };
    let mapped = match forms {
        Forms::Source => None,
        Forms::Marks => yumete_cjk::vertical_form(c),
        Forms::Quotes => {
            yumete_cjk::vertical_form(c).or_else(|| yumete_cjk::vertical_quote_form(c))
        }
    };
    match mapped {
        Some(m) => m.to_string(),
        None => body.to_string(),
    }
}

/// The char offset of every **slot** boundary in `text`, including the end.
///
/// A slot is one row of a 縱. Usually it holds one grapheme, but a run of up to
/// `at_most` half-width characters is packed into one slot 緃中横-style — see
/// [`TATECHUYOKO_MAX`]. Everything else in this module is defined in terms of
/// these offsets, so packing here is what makes the cursor, the wrap length,
/// motion and the renderer all agree that `12` is one row.
///
/// Warning: **A packed slot is one row, not one square.** Two half-width characters
/// are exactly the 縱's own width; a longer group is still one row and is then
/// *wider* than the 縱, which the renderer pays for out of the 行間. So a slot's
/// width is [`slot_cells`], never two.
///
/// The result always has at least one element, so `offsets.len() - 1` is the
/// slot count and `offsets[i]` is where slot `i` begins.
/// How many slots `text` takes down a 縱, packed the way the page packs it.
pub fn slot_count(text: &str, at_most: usize) -> usize {
    slot_offsets(text, at_most).len().saturating_sub(1)
}

fn slot_offsets(text: &str, at_most: usize) -> Vec<usize> {
    let all: Vec<&str> = graphemes(text).collect();
    let mut offsets = Vec::with_capacity(all.len() + 1);
    let mut chars = 0usize;
    let mut i = 0;
    // A run of half-width *alphanumerics* may share a slot; anything else —
    // full-width, punctuation, a space — stands on its own. 緃中横 is for
    // numbers and short Latin, and packing a comma in beside a letter would
    // only look like a mistake.
    let narrow = |g: &str| grapheme_width(g) == 1 && g.chars().all(char::is_alphanumeric);
    // One character is no group: 「pack a run of one」 is what the page already
    // does, so anything under two is off.
    let at_most = match at_most >= TATECHUYOKO_CLASSIC {
        true => at_most.min(TATECHUYOKO_MAX),
        false => 0,
    };
    while i < all.len() {
        if at_most == 0 || !narrow(all[i]) {
            offsets.push(chars);
            chars += all[i].chars().count();
            i += 1;
            continue;
        }
        // **The whole run, or none of it.** Filling one slot and spilling the
        // rest turned 「1997」 into 「19」 and 「97」 stacked — two numbers, read
        // as two numbers. A run longer than the setting allows is set the way a
        // Japanese book sets a long number in a 縱: one digit to a slot,
        // straight up — which is what print falls back to when it cannot rotate
        // the run, and a terminal can never rotate one.
        let mut run = i;
        while run < all.len() && narrow(all[run]) {
            run += 1;
        }
        let pack = run - i <= at_most;
        offsets.push(chars);
        for g in &all[i..run] {
            if !pack && chars > offsets[offsets.len() - 1] {
                offsets.push(chars);
            }
            chars += g.chars().count();
        }
        i = run;
    }
    offsets.push(chars);
    offsets
}

/// Where each 縱 of a line begins, counted in slots.
///
/// **The one place a 縱 boundary is decided.** Decided in several places,
/// 禁則處理 could not be added: any adjustment made in one of them would
/// disagree with the others about which character the cursor stands on.
///
/// The rule is [`wrap::adjusted_break`]'s, turned ninety degrees: a 縱 may not
/// open with a mark that closes something (。、」）) and may not close with one
/// that opens something (「（), so the offending character is pulled down with
/// its neighbour. The horizontal page has always done this; the vertical page —
/// the reason to choose this editor — did not.
fn zong_breaks(
    chars: &[char],
    slots: &[Slot],
    zong_len: usize,
    groups: &[crate::ruby::Ruby],
    hidden: &[(usize, usize)],
    sentences: bool,
) -> Vec<usize> {
    let total = slots.len();
    // **The character the reader sees**, not the one the range begins with.
    // 禁則 is about what stands at the head and the foot of a 縱, and a slot
    // that swallowed a hidden run begins at the `*` — so with 所見即所得 on,
    // 。 would be read as an asterisk and allowed to open a column, which is the one
    // thing 禁則處理 exists to prevent. A row with nothing but markup in it
    // reports a space, which no rule forbids anywhere.
    let is_hidden = |at: usize| hidden.iter().any(|&(a, b)| at >= a && at < b);
    let char_of = |i: usize| {
        slots
            .get(i)
            .and_then(|s: &Slot| (s.start..s.end).find(|&at| !is_hidden(at)))
            .and_then(|at| chars.get(at))
            .copied()
            .unwrap_or(' ')
    };
    // Which slot each ruby group opens on. A group is laid out across several
    // slots — the reading dealt down the ruby column, the base centred against
    // it — so a break inside one leaves the base in this 縱 and the rest of its
    // reading in the next, where it is centred against nothing.
    let group_start = |i: usize| -> Option<usize> {
        let at = slots.get(i)?.start;
        groups
            .iter()
            .find(|g| at > g.start && at < g.end)
            .map(|g| slots.partition_point(|s| s.start < g.start))
    };
    // Where each 句 opens, in slots (`:view-sentence`, Feature #237). The
    // boundaries are `motion`'s, so the page breaks where `(` and `)` jump; the
    // *character* index they come back as is turned into a slot index here,
    // because a slot may have swallowed hidden markup or a ruby group and the
    // two stopped counting alike several features ago.
    let sentence_cuts: Vec<usize> = match sentences {
        false => Vec::new(),
        true => crate::motion::sentence_starts(chars)
            .into_iter()
            .map(|at| slots.partition_point(|s: &Slot| s.start < at))
            .filter(|&i| i > 0 && i < total)
            .collect(),
    };
    let mut breaks = vec![0usize];
    let mut at = 0;
    while at < total {
        // The 縱 ends at whichever comes first: the end of the 句, or the
        // measure. A 句 longer than the column still wraps — one 句 to a 縱 is
        // the *most* a 縱 holds, never a licence to run off the foot of the
        // page.
        //
        // A sentence cut needs no 禁則 adjustment and must not be given one: it
        // already falls after the 。 and after whatever closed the quotation,
        // which is exactly where the rule would have moved it to, and retreating
        // from it would put the 。 at the head of the next 縱 instead.
        if let Some(cut) = sentence_cuts.iter().copied().find(|&c| c > at) {
            if cut <= at + zong_len {
                breaks.push(cut);
                at = cut;
                continue;
            }
        }
        if at + zong_len >= total {
            break;
        }
        let mut cut = at + zong_len;
        // A reading group is not two characters and cannot be pulled down two
        // at a time; it moves whole or not at all. Moving it whole is right
        // while the 縱 keeps most of its length — beyond that the group is
        // simply longer than a column has room to postpone, and it breaks.
        if let Some(opens) = group_start(cut) {
            if opens > at && (opens - at) * 2 >= zong_len {
                cut = opens;
            }
        }
        // 分離禁止 (clreq §6.1.2.1): `——` and `……` take two squares and are
        // one mark. Vertically the halves are stroke glyphs, so a split leaves
        // a rule that stops at the foot of one 縱 and starts again at the head
        // of the next.
        let forbidden_at = |cut: usize| {
            let split_a_pair =
                crate::wrap::half_of_a_pair(char_of(cut)) && char_of(cut) == char_of(cut - 1);
            split_a_pair
                || crate::wrap::forbidden_at_row_start(char_of(cut))
                || crate::wrap::forbidden_at_row_end(char_of(cut - 1))
        };
        // Warning: **A retreat that does not help is not taken**, the
        // same rule the horizontal page keeps (`wrap::row_end`) — a run of 連接號
        // offends 行首禁則 at every boundary, so retreating shortened the 縱 and
        // satisfied nothing. The two pages have to agree about where a
        // paragraph breaks, so they give up at the same point.
        let unadjusted = cut;
        for _ in 0..crate::wrap::MAX_KINSOKU_RETREAT {
            if !forbidden_at(cut) {
                break;
            }
            if cut <= at + 1 {
                break;
            }
            cut -= 1;
        }
        if forbidden_at(cut) {
            cut = unadjusted;
        }
        breaks.push(cut);
        at = cut;
    }
    breaks
}

/// One laid-out paragraph: the hash it is keyed by, its rows, and where its 縱
/// begin.
///
/// Behind `Rc`, because a page asks for the same paragraph once per 縱 and the
/// answer is one `Slot` per character: handing back a copy meant a 500,000-
/// character paragraph was *copied* forty times a frame even when every one of
/// those asks was a cache hit — and merely asking **how many** 縱 it has copied
/// all of them.
type RememberedZongs = (u64, Laid);

/// A paragraph's rows and 縱 boundaries, shared rather than copied.
#[derive(Clone)]
struct Laid {
    slots: std::rc::Rc<Vec<Slot>>,
    breaks: std::rc::Rc<Vec<usize>>,
    /// Set for a turned table row laid out in its bands — see [`turned_row`].
    turned: Option<std::rc::Rc<Turned>>,
}

/// What a turned row needs remembered beside its rows: laid in several 縱
/// they are in display order, not file order, so nothing can be found in
/// them by position alone; and its markup never opens under the caret, so a
/// caret is put on what each slot shows, not on what it swallowed.
struct Turned {
    /// Which stretch of the row each slot stands in ([`TableBands`]), or
    /// [`WALL`] for a wall.
    stretch: Vec<usize>,
    /// Where a caret given each slot stands: its first character that is on
    /// the page. A slot swallows the markup and the cushion hidden before it,
    /// and a caret put on those would stand on a character it cannot see —
    /// the next step would move it in the file and not on the page.
    landing: Vec<usize>,
    /// The 縱 holding the row's last character — where the end-of-line caret
    /// stands, on the spare row past it.
    tail: usize,
    /// One past the row's last character, as a column of the line.
    end: usize,
}

/// The stretch a wall belongs to, which is none.
const WALL: usize = usize::MAX;

/// Whether `slot` holds a character of the file — the only kind of slot a
/// caret can be given as a place to stand.
fn holds_text(slot: &Slot) -> bool {
    !slot.is_drawn() && slot.end > slot.start
}

impl Laid {
    /// Where the `index`-th 縱 begins and ends, as slots of the line.
    fn span(&self, index: usize) -> (usize, usize) {
        zong_span(&self.breaks, self.slots.len(), index)
    }

    /// Where the `index`-th 縱 begins and ends, as columns of the line.
    fn range(&self, index: usize) -> (usize, usize) {
        let (first, last) = self.span(index);
        if self.turned.is_some() {
            let held = self.slots[first..last].iter().filter(|s| holds_text(s));
            let start = held.clone().map(|s| s.start).min().unwrap_or(0);
            let end = held.map(|s| s.end).max().unwrap_or(start);
            return (start, end);
        }
        (
            self.slots.get(first).map_or(0, |s| s.start),
            last.checked_sub(1)
                .and_then(|i| self.slots.get(i))
                .map_or(0, |s| s.end),
        )
    }

    /// The `index`-th 縱 of the line as a [`Zong`], the line opening at
    /// `start`.
    fn zong(&self, line: usize, start: usize, index: usize) -> Zong {
        let (first, last) = self.span(index);
        let (from, to) = self.range(index);
        Zong {
            line,
            index_in_line: index,
            start: start + from,
            end: start + to,
            slots: last - first,
        }
    }

    /// Where the character at column `col` stands — or, past the last one,
    /// the end-of-line caret.
    fn position(&self, line: usize, col: usize) -> Position {
        let (slots, breaks) = (&self.slots, &self.breaks);
        let total = slots.len();
        let (g, index_in_line) = match &self.turned {
            // Out of file order, so the slot is looked for rather than
            // searched for by halves; past the row's last character is the
            // spare row of the 縱 holding it, not after the last slot laid.
            Some(turned) => match col >= turned.end {
                true => (self.span(turned.tail).1, turned.tail),
                false => {
                    let g = slots
                        .iter()
                        .position(|s| holds_text(s) && s.start <= col && col < s.end)
                        .or_else(|| {
                            slots
                                .iter()
                                .enumerate()
                                .filter(|(_, s)| holds_text(s) && s.start <= col)
                                .max_by_key(|(_, s)| s.start)
                                .map(|(i, _)| i)
                        })
                        .unwrap_or(0);
                    (g, breaks.partition_point(|&b| b <= g).saturating_sub(1))
                }
            },
            None => {
                // Which slot the cursor sits in (or `total`, past the last
                // one). A slot may span several characters — a 緃中横 pair, or
                // a whole ruby group's markup — so this is the last one that
                // *starts* at or before the cursor, not the first one that
                // reaches it.
                let mut g = match slots.last().is_some_and(|s| col >= s.end) {
                    true => total,
                    false => slots.partition_point(|s| s.start <= col).saturating_sub(1),
                };
                // **A guess stands after the caret** (`Ink::Ghost`): the caret
                // takes the guess's first row, which is where the next
                // character typed goes, and not the row past it.
                while g > 0
                    && slots[g - 1].ink == Some(crate::drawn::Ink::Ghost)
                    && slots[g - 1].start == col
                {
                    g -= 1;
                }
                // Which 縱 holds it: the last one that starts at or before
                // this slot. A paragraph whose length is an exact multiple of
                // the wrap length has no further 縱 to hold the
                // end-of-paragraph caret, and this puts it on the spare row
                // under the last full one rather than opening a phantom column.
                (g, breaks.partition_point(|&b| b <= g).saturating_sub(1))
            }
        };
        let first = breaks.get(index_in_line).copied().unwrap_or(0);
        Position {
            line,
            index_in_line,
            slot: g - first,
            slot_in_line: g,
        }
    }

    /// The largest slot the caret may occupy in the `index`-th 縱: the spare
    /// row for the end-of-line caret in the 縱 that holds the line's last
    /// character, the last row in every other.
    fn max_slot(&self, index: usize) -> usize {
        let (first, last) = self.span(index);
        let ends_the_line = match &self.turned {
            Some(turned) => index == turned.tail,
            None => index + 1 >= self.breaks.len(),
        };
        match (ends_the_line, &self.turned) {
            (true, Some(_)) => last - first,
            (true, None) => self.slots.len().saturating_sub(first),
            (false, _) => (last - first).saturating_sub(1),
        }
    }

    /// The column a caret wanting row `slot` of the `index`-th 縱 lands on.
    ///
    /// Warning: **On a turned row, never a character of another 縱.** A
    /// padding slot or a wall copy stands for no character, and the column it
    /// is anchored at belongs to a slot that may be in another 縱 of the row —
    /// a motion that went there would land in a 縱 it did not ask for, and the
    /// next step from there would ask again from the wrong place and stall.
    /// So it lands on the nearest character in this same 縱: in the same band
    /// first, above and then below, and anywhere in the 縱 after that. Every
    /// 縱 of the row holds one ([`turned_row`] keeps it so).
    fn char_at(&self, index: usize, slot: usize) -> usize {
        let slots = &self.slots;
        let (first, last) = self.span(index);
        let Some(turned) = &self.turned else {
            return match slots.get(first + slot) {
                Some(row) => row.start,
                // Past the last slot: the end-of-paragraph caret.
                None => slots.last().map_or(0, |s| s.end),
            };
        };
        if first + slot >= last && index == turned.tail {
            return turned.end;
        }
        let g = (first + slot).min(last.saturating_sub(1)).max(first);
        let Some(here) = slots.get(g) else { return 0 };
        let land = |i: usize| turned.landing.get(i).copied().unwrap_or(slots[i].start);
        if holds_text(here) {
            return land(g);
        }
        let band = turned.stretch.get(g).copied().unwrap_or(WALL);
        let same = |i: &usize| band != WALL && turned.stretch.get(*i) == Some(&band);
        let text = |i: &usize| holds_text(&slots[*i]);
        (first..g)
            .rev()
            .take_while(same)
            .find(text)
            .or_else(|| (g + 1..last).take_while(same).find(text))
            .or_else(|| (first..g).rev().find(text))
            .or_else(|| (g + 1..last).find(text))
            .map_or(here.start, land)
    }

    /// The column a click on row `slot` of the `index`-th 縱 lands on: what
    /// was drawn there, or after the 縱's last character below it — and on a
    /// turned row laid out of order, where a motion to that row would go.
    fn click(&self, index: usize, slot: usize) -> usize {
        if self.turned.is_some() {
            return self.char_at(index, slot.min(self.max_slot(index)));
        }
        let (first, last) = self.span(index);
        let own = &self.slots[first..last];
        match own.get(slot) {
            Some(row) => row.start,
            None => own.last().map_or(0, |row| row.end),
        }
    }
}

/// How many paragraphs' worth of 縱 are kept.
///
/// A page of 縱書 walks its paragraphs **twice** — `zongs_from` to find the
/// columns, then `zong_slots` for each of them — so a page whose 縱 come from
/// more than this many paragraphs lays every one of them out again on the
/// second pass. Prose with short paragraphs (dialogue, a 論語 chapter) is
/// exactly that page, and eight was fewer than one screen holds. The entries
/// are `Rc`, so the cost of a larger number is one pointer per paragraph plus
/// whatever is still referenced.
const REMEMBERED_PARAGRAPHS: usize = 96;

thread_local! {
    /// Laid-out paragraphs, most recently used first.
    ///
    /// Keyed by a hash of the paragraph's own text and of everything about the
    /// grid that changes the answer — never by a line number or a revision, so
    /// a matching hash is a correct answer whatever else in the document, or in
    /// another document, has moved since. Exactly how [`crate::wrap`] does it,
    /// and for the same reason: the vertical page asks `zongs_from` and
    /// `zong_slots` once per 縱, so a paragraph holding 500,000 characters was
    /// laid out afresh forty times a frame — 565 ms per keystroke.
    static ZONGS: RefCell<Vec<RememberedZongs>> = const { RefCell::new(Vec::new()) };

    /// How many paragraphs have actually been laid out, for the test that
    /// keeps a frame from quietly becoming forty passes over a chapter again.
    static LAID_OUT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many paragraphs have been laid out since [`reset_layout_count`].
#[cfg(test)]
fn layout_count() -> usize {
    LAID_OUT.with(|n| n.get())
}

/// Start counting laid-out paragraphs again.
#[cfg(test)]
fn reset_layout_count() {
    LAID_OUT.with(|n| n.set(0));
}

/// One line's slots and where its 縱 begin — always asked for together.
fn line_zongs(rope: &Rope, line: usize, grid: Grid) -> Laid {
    let mut hasher = DefaultHasher::new();
    // **Which document, which version, which line** — and everything about the
    // grid that changes the answer. Neither the text nor what is hidden on it
    // is read here: both are answers *about* that version, and the stamp
    // already names it (see [`Grid::stamp`]). Asking the page what is hidden
    // costs a Markdown scan of the paragraph, and asking it before the cache
    // was consulted put that scan back on every one of a page's forty 縱 —
    // which was the whole cost the memo had just removed.
    (grid.stamp, line, grid.zong_len, grid.open_line == line).hash(&mut hasher);
    grid.layout_key(&mut hasher);
    // **What is drawn is not part of that version.** The stamp names the
    // buffer and its revision, which is why what is hidden need not be hashed;
    // a candidate changes on every keystroke while the buffer does not move at
    // all, so the memo would keep answering with the candidate before last. Asking
    // for it is a filter over a handful of runs, not a Markdown scan, so it can
    // be asked before the cache is consulted.
    grid.drawn_on(line).hash(&mut hasher);
    // **Nor is how deep a turned row's bands are**: that is the whole table's
    // answer, and the stamp names this line's version only. Asked here, then,
    // and hashed — a row of a table whose depths moved is a different row.
    let turned = (grid.table)(line);
    let bands = match turned {
        true => grid.bands.bands(line, grid.zong_len),
        false => None,
    };
    (turned, bands.as_deref()).hash(&mut hasher);
    let hash = hasher.finish();
    if grid.stamp == 0 {
        let hidden = (grid.hidden)(line);
        return lay_out(rope, line, grid, &hidden, turned, bands.as_deref());
    }
    if let Some(answer) = ZONGS.with(|cache| {
        let mut cache = cache.borrow_mut();
        let i = cache.iter().position(|(h, _)| *h == hash)?;
        let entry = cache.remove(i);
        let answer = entry.1.clone();
        cache.insert(0, entry);
        Some(answer)
    }) {
        return answer;
    }
    let hidden = (grid.hidden)(line);
    let laid = lay_out(rope, line, grid, &hidden, turned, bands.as_deref());
    ZONGS.with(|cache| {
        let mut cache = cache.borrow_mut();
        cache.insert(0, (hash, laid.clone()));
        cache.truncate(REMEMBERED_PARAGRAPHS);
    });
    laid
}

/// Where the walls of a turned row stand: each as the slot that draws it, and
/// the column of its `|` in the line.
///
/// The walls `mdtable` reads — so `\|` is a character of its cell — and only
/// where the page really draws that pipe: a slot swallows the markup hidden
/// before it, so the pipe is looked for anywhere in the slot, and the slot
/// must show it.
fn walls_of(text: &str, slots: &[Slot], forms: Forms) -> Vec<(usize, usize)> {
    let bar = rotate("|", forms);
    let mut walls: Vec<(usize, usize)> = crate::mdtable::pipes_from(text, false)
        .into_iter()
        .filter_map(|col| {
            let at = slots
                .iter()
                .position(|s| !s.is_drawn() && s.start <= col && col < s.end)?;
            (slots[at].text == bar).then_some((at, col))
        })
        .collect();
    walls.dedup_by_key(|&mut (at, _)| at);
    walls
}

/// The stretches of a row between its walls, as slot ranges: before the first
/// wall, between each two, and after the last.
///
/// A row is only turned when it opens with a wall
/// (`Editor::line_is_table_row`), so the first stretch never holds a cell
/// and the `n`-th column is always stretch `n + 1`.
fn stretches(walls: &[(usize, usize)], total: usize) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::with_capacity(walls.len() + 1);
    let mut from = 0;
    for &(at, _) in walls {
        out.push(from..at);
        from = at + 1;
    }
    out.push(from..total);
    out
}

/// **The runs of a stretch that are never parted**: each character of the
/// file with whatever stands for no character beside it — a drawn footnote
/// mark, the space a tab opens, a reading's padding rows — gathered onto the
/// character after it, or onto the last one when nothing follows.
///
/// A band breaks only between these, so every piece of it holds a character:
/// a 縱 of nothing but drawn slots would be one the caret could never stand
/// in, and the keys would stall on the 縱 beside it. A stretch with no
/// character at all is one run.
///
/// What the writer is typing and what a diff marks stand alone, one slot to
/// a run: they come and go without the table changing, so no band is made
/// deep enough to keep them with a character, and while one stands in a row
/// it may have a 縱 of its own.
fn units(run: &[Slot]) -> Vec<std::ops::Range<usize>> {
    let mut out: Vec<std::ops::Range<usize>> = Vec::new();
    let mut from = 0;
    for (i, slot) in run.iter().enumerate() {
        // What does not count toward a band's depth is not the table's to
        // keep with a character: grouped, it could make a run longer than
        // the band, and a piece deeper than its band drops its 縱's walls.
        if !counts_toward_depth(slot) {
            if from < i {
                match out.last_mut() {
                    Some(last) if last.end == from => last.end = i,
                    _ => out.push(from..i),
                }
            }
            out.push(i..i + 1);
            from = i + 1;
            continue;
        }
        if holds_text(slot) {
            out.push(from..i + 1);
            from = i + 1;
        }
    }
    if from < run.len() {
        match out.last_mut() {
            Some(last) => last.end = run.len(),
            None => out.push(from..run.len()),
        }
    }
    out
}

/// Whether a slot counts toward how deep its band is: everything the page
/// draws as the table's own, and not what the writer is typing or what a
/// diff marks — those come and go without the table changing, and a band
/// that deepened under them would redraw every row of it.
fn counts_toward_depth(slot: &Slot) -> bool {
    !matches!(
        slot.ink,
        Some(crate::drawn::Ink::Typed | crate::drawn::Ink::Ghost | crate::drawn::Ink::DiffBreak)
    )
}

/// One row's stretches as the page lays them out: how many slots each takes,
/// and the longest run in each that cannot be parted ([`units`]).
fn row_bands(rope: &Rope, line: usize, grid: Grid) -> (Vec<usize>, Vec<usize>) {
    let hidden = (grid.hidden)(line);
    let slots = line_grid_in(rope, line, grid, &hidden);
    let text = line_text(rope, line);
    let walls = walls_of(&text, &slots, grid.forms);
    stretches(&walls, slots.len())
        .into_iter()
        .map(|r| {
            let run = &slots[r];
            let count = |s: &[Slot]| s.iter().filter(|s| counts_toward_depth(s)).count();
            let least = units(run)
                .into_iter()
                .map(|u| count(&run[u]))
                .max()
                .unwrap_or(0);
            (count(run), least)
        })
        .unzip()
}

/// **The bands of a turned table**, measured from its `rows` for 縱 of `room`
/// slots — the one place they are worked out.
///
/// Each band's natural depth is the most slots any row's cell in that column
/// takes as the page lays it out: a hung 句讀 shares its character's slot, a
/// reading may open more, a drawn footnote mark takes the slots it is drawn
/// in. Counted any other way the bands come out deeper or shallower than the
/// rows they were measured for. [`band_depths`] then shares the room out.
/// `aligns` are the table's columns, from its rule row.
pub fn table_bands(
    rope: &Rope,
    rows: impl Iterator<Item = usize>,
    grid: Grid,
    room: usize,
    aligns: &[crate::mdtable::Align],
) -> TableBands {
    let mut natural: Vec<usize> = Vec::new();
    let mut least: Vec<usize> = Vec::new();
    for row in rows {
        let (lengths, parts) = row_bands(rope, row, grid);
        if natural.len() < lengths.len() {
            natural.resize(lengths.len(), 0);
            least.resize(lengths.len(), 0);
        }
        for (i, (n, l)) in lengths.into_iter().zip(parts).enumerate() {
            natural[i] = natural[i].max(n);
            least[i] = least[i].max(l);
        }
    }
    let depths = band_depths(&natural, &least, room);
    // The stretch before a row's first wall has no column ([`stretches`]).
    let aligns = std::iter::once(crate::mdtable::Align::Plain)
        .chain(aligns.iter().copied())
        .chain(std::iter::repeat(crate::mdtable::Align::Plain))
        .take(depths.len())
        .collect();
    TableBands { depths, aligns }
}

/// Break one stretch of a turned row into the pieces its band holds, `depth`
/// slots at most: the page's own breaker (禁則 and all) says where, and the
/// break is then moved back to the nearest place between two [`units`].
///
/// A run longer than the band is kept whole, the one way a piece is deeper
/// than its band — [`band_depths`] gives no band less than its longest run
/// while the room allows.
fn pieces(
    chars: &[char],
    run: &[Slot],
    depth: usize,
    groups: &[crate::ruby::Ruby],
    hidden: &[(usize, usize)],
) -> Vec<std::ops::Range<usize>> {
    let between: Vec<usize> = units(run).iter().map(|u| u.end).collect();
    let mut out = Vec::new();
    let mut at = 0;
    while at < run.len() {
        if at + depth >= run.len() {
            out.push(at..run.len());
            break;
        }
        // One step of the breaker, from here: it looks no further than the
        // band and the slot after it.
        let window = &run[at..at + depth + 1];
        let cut = at
            + zong_breaks(chars, window, depth, groups, hidden, false)
                .get(1)
                .copied()
                .unwrap_or(depth);
        let to = between
            .iter()
            .rev()
            .copied()
            .find(|&b| b <= cut && b > at)
            .or_else(|| between.iter().copied().find(|&b| b > at))
            .unwrap_or(run.len());
        out.push(at..to);
        at = to;
    }
    out
}

/// Lay one paragraph out: its rows, and where its 縱 begin.
fn lay_out(
    rope: &Rope,
    line: usize,
    grid: Grid,
    hidden: &[(usize, usize)],
    turned: bool,
    bands: Option<&TableBands>,
) -> Laid {
    LAID_OUT.with(|n| n.set(n.get() + 1));
    let slots = line_grid_in(rope, line, grid, hidden);
    let text = line_text(rope, line);
    let chars: Vec<char> = text.chars().collect();
    let groups = crate::ruby::groups(&chars, grid.ruby);
    // **A table row is never wrapped as prose is**: the tail of a row would
    // land in a 縱 of its own, beside the next row, and the grid would be
    // gone. Its bands are laid out instead — see [`turned_row`].
    if let (true, Some(bands)) = (turned, bands) {
        return turned_row(&text, &chars, &slots, bands, grid, &groups, hidden);
    }
    // A turned row with no table measured for it is one 縱, however long.
    //
    // Warning: The length is the whole row, not `usize::MAX`: the breaker asks
    // `at + zong_len >= total`, and that overflows.
    let zong_len = match turned {
        true => slots.len().max(1),
        false => grid.zong_len.max(1),
    };
    let breaks = zong_breaks(&chars, &slots, zong_len, &groups, hidden, grid.sentences);
    Laid {
        slots: std::rc::Rc::new(slots),
        breaks: std::rc::Rc::new(breaks),
        turned: None,
    }
}

/// **A turned table row, laid out in its bands** — the one function that
/// decides where each slot of such a row stands.
///
/// Turning a table a quarter turn is the whole of what 竪排 does to it: a row
/// becomes a 縱, a column becomes a band down it, and the walls turn with
/// them. Each band is as deep as [`TableBands`] says, the same in every row,
/// so the walls line up across the table.
///
/// **A cell longer than its band wraps inside it** ([`pieces`]), and piece `j`
/// of every band goes in the row's `j`-th 縱. Every one of those 縱 carries
/// every wall, at the same depth, so a row two 縱 wide is still one row of
/// the grid: its bands are as deep as the next row's, and its walls run on
/// into the 縱 beside it. Each such 縱 is an ordinary 縱 of the page —
/// placed, scrolled and counted as any other — and each holds at least one
/// character: the first holds the walls, and a later one exists only because
/// some band has a piece in it, and every piece has a character.
///
/// A band is filled out to its depth with padding the row lays out itself —
/// blank, or the wall's own dash on the rule row — set where the column's
/// alignment says. In the 縱 after the first, a wall is a copy of the row's
/// own `|` ([`crate::drawn::Ink::Wall`]).
///
/// Laid in several 縱 the row's slots are in display order, and [`Turned`]
/// is kept beside them so a character can still be found.
fn turned_row(
    text: &str,
    chars: &[char],
    slots: &[Slot],
    bands: &TableBands,
    grid: Grid,
    groups: &[crate::ruby::Ruby],
    hidden: &[(usize, usize)],
) -> Laid {
    let walls = walls_of(text, slots, grid.forms);
    let stretches = stretches(&walls, slots.len());
    let depth = |s: usize| bands.depths.get(s).copied().unwrap_or(0);
    let cuts: Vec<Vec<std::ops::Range<usize>>> = stretches
        .iter()
        .enumerate()
        .map(|(s, r)| {
            let run = &slots[r.clone()];
            if run.is_empty() {
                return Vec::new();
            }
            // A band measured at nothing that holds something anyway — what
            // the writer is typing — is not broken at all.
            let measure = match depth(s) {
                0 => run.len(),
                d => d,
            };
            pieces(chars, run, measure, groups, hidden)
                .into_iter()
                .map(|p| r.start + p.start..r.start + p.end)
                .collect()
        })
        .collect();
    let wide = cuts.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let fill = rotate(
        match crate::mdtable::rule_of(text).is_some() {
            true => "-",
            false => " ",
        },
        grid.forms,
    );
    let pad = |at: usize| Slot {
        start: at,
        end: at,
        text: fill.clone(),
        ruby: None,
        mark: None,
        ink: Some(crate::drawn::Ink::Padding),
    };
    let mut laid: Vec<Slot> =
        Vec::with_capacity(slots.len() + wide * (walls.len() + bands.depths.iter().sum::<usize>()));
    let mut stretch: Vec<usize> = Vec::with_capacity(laid.capacity());
    let mut breaks = Vec::with_capacity(wide);
    for j in 0..wide {
        breaks.push(laid.len());
        for (s, r) in stretches.iter().enumerate() {
            let piece = cuts[s].get(j).cloned().unwrap_or(r.end..r.end);
            let wall = walls.get(s);
            // A stretch with no wall after it is padded against nothing: the
            // last cell of a row written without its closing pipe.
            let short = match wall {
                Some(_) => depth(s).saturating_sub(piece.len()),
                None => 0,
            };
            let (before, after) = match bands.aligns.get(s).copied().unwrap_or_default() {
                crate::mdtable::Align::Right => (short, 0),
                crate::mdtable::Align::Center => (short / 2, short - short / 2),
                _ => (0, short),
            };
            // Anchored where the file has the characters each run of padding
            // stands between, so a row laid in one 縱 stays in file order.
            let opens = slots.get(piece.start).filter(|_| !piece.is_empty());
            let closes = wall.map(|&(at, _)| slots[at].start);
            let lead = opens.map(|s| s.start).or(closes).unwrap_or(0);
            let tail = closes.unwrap_or(lead);
            for _ in 0..before {
                laid.push(pad(lead));
                stretch.push(s);
            }
            laid.extend(slots[piece.clone()].iter().cloned());
            stretch.extend(std::iter::repeat_n(s, piece.len()));
            for _ in 0..after {
                laid.push(pad(tail));
                stretch.push(s);
            }
            // The wall itself; in the 縱 after the first, a copy standing
            // over the row's own `|`, so it is painted as that `|` is.
            if let Some(&(at, col)) = wall {
                laid.push(match j {
                    0 => slots[at].clone(),
                    _ => Slot {
                        start: col,
                        end: col + 1,
                        text: slots[at].text.clone(),
                        ruby: None,
                        mark: None,
                        ink: Some(crate::drawn::Ink::Wall),
                    },
                });
                stretch.push(WALL);
            }
        }
    }
    let end = slots
        .iter()
        .filter(|s| holds_text(s))
        .map(|s| s.end)
        .max()
        .unwrap_or(0);
    let last = laid
        .iter()
        .position(|s| holds_text(s) && s.end == end)
        .unwrap_or(0);
    let tail = breaks.partition_point(|&b| b <= last).saturating_sub(1);
    let off = |at: usize| hidden.iter().any(|&(a, b)| a <= at && at < b);
    let landing = laid
        .iter()
        .map(|s| (s.start..s.end).find(|&at| !off(at)).unwrap_or(s.start))
        .collect();
    Laid {
        slots: std::rc::Rc::new(laid),
        breaks: std::rc::Rc::new(breaks),
        turned: Some(std::rc::Rc::new(Turned {
            stretch,
            landing,
            tail,
            end,
        })),
    }
}

/// Where the `index`-th 縱 of a line begins and ends, in slots.
fn zong_span(breaks: &[usize], total: usize, index: usize) -> (usize, usize) {
    let first = breaks.get(index).copied().unwrap_or(total);
    let last = breaks.get(index + 1).copied().unwrap_or(total);
    (first, last.max(first))
}

/// **A short piece of prose, cut into 縱** — for the things that are set
/// vertically but are not the manuscript: the 百科 float, and whatever joins it.
///
/// One entry point rather than 「wrap it horizontally and then chop the rows up
/// by hand」, which is wrong twice over: the horizontal wrapper's budget is
/// **cells** while a 縱's length is **字**, so a row of halfwidth digits comes back deeper than the box
/// it was measured for; and a hand-chop afterwards knows nothing of 禁則, so a
/// 「，」 ends up at the head of the next 縱. Both are what this function's
/// caller — `zong_breaks` — already gets right for the page.
///
/// **空段落照樣是一縱**：框裏的那一縱空白正是兩段之間的界，和頁面上是同一回事。
/// 框翻得動，省那一縱不值錢，橫排那一邊也不省它。
pub fn zong_rows(text: &str, zong_len: usize) -> Vec<String> {
    let rope = Rope::from_str(text);
    let grid = Grid::plain(zong_len, Dialects::NONE);
    let from = Anchor {
        line: 0,
        index_in_line: 0,
    };
    // A cap, not a guess: past a few thousand 縱 nothing can be read anyway,
    // and the caller cuts to what its box holds long before this.
    zongs_from(&rope, from, grid, 4096)
        .into_iter()
        .map(|z| rope.slice(z.start..z.end).to_string())
        .map(|z| z.trim_end_matches('\n').to_string())
        .collect()
}

/// How many 縱 the logical `line` wraps into (always at least one, so an empty
/// paragraph still occupies a column).
pub fn zong_count_in_line(rope: &Rope, line: usize, grid: Grid) -> usize {
    line_zongs(rope, line, grid).breaks.len()
}

/// The rows `line` draws as, under `grid`.
fn line_grid_in(rope: &Rope, line: usize, grid: Grid, hidden: &[(usize, usize)]) -> Vec<Slot> {
    let text = line_text(rope, line);
    // The paragraph being typed into is laid out as the file has it: no
    // opening squares. Done here, where the line is known — everything
    // downstream asks this function for a line's slots, so nothing else has
    // to know about it.
    let grid = match line == grid.open_line {
        true => Grid { indent: 0, ..grid },
        false => grid,
    };
    let mut slots = line_slots_in(&text, grid, hidden);
    let drawn = grid.drawn_on(line);
    if !drawn.is_empty() {
        insert_drawn(&mut slots, text.chars().count(), grid, &drawn);
    }
    slots
}

/// Locate the char index `pos` in the 縱 grid.
pub fn position(rope: &Rope, pos: usize, grid: Grid) -> Position {
    let line = rope.char_to_line(pos.min(rope.len_chars()));
    let start = rope.line_to_char(line);
    line_zongs(rope, line, grid).position(line, pos.saturating_sub(start))
}

/// The slot the cursor occupies within its 縱 — the "goal slot" preserved when
/// moving between 縱, the way a goal column is preserved between lines.
pub fn slot_of(rope: &Rope, pos: usize, grid: Grid) -> usize {
    position(rope, pos, grid).slot
}

/// The largest slot the caret may occupy in a given 縱. The last 縱 of a
/// paragraph has one extra slot for the end-of-paragraph caret.
fn max_slot(rope: &Rope, line: usize, index_in_line: usize, grid: Grid) -> usize {
    line_zongs(rope, line, grid).max_slot(index_in_line)
}

/// The char index of `slot` in the `index_in_line`-th 縱 of `line`.
fn char_at(rope: &Rope, line: usize, index_in_line: usize, slot: usize, grid: Grid) -> usize {
    rope.line_to_char(line) + line_zongs(rope, line, grid).char_at(index_in_line, slot)
}

/// **The character a click on row `slot` of `zong` lands on.**
///
/// Past the 縱's last row the caret sits after its last character. On a
/// turned row laid out of file order, a click on padding or a wall copy goes
/// where a motion to that row would go, so the mouse and the keys cannot
/// disagree about which character a row stands for.
pub fn char_in(rope: &Rope, zong: &Zong, slot: usize, grid: Grid) -> usize {
    rope.line_to_char(zong.line) + line_zongs(rope, zong.line, grid).click(zong.index_in_line, slot)
}

/// The char index of `slot` in the 縱 at `at`, or of its last slot when
/// the 縱 is shorter: where a cursor wanting that slot lands in it.
pub fn at_slot(rope: &Rope, at: Anchor, slot: usize, grid: Grid) -> usize {
    let slot = slot.min(max_slot(rope, at.line, at.index_in_line, grid));
    char_at(rope, at.line, at.index_in_line, slot, grid)
}

/// Move to the **next** 縱 — the one drawn to the *left*, since 縱 run right to
/// left — keeping `goal_slot` where the new 縱 is long enough. Stays put at the
/// end of the buffer.
pub fn next_zong(rope: &Rope, pos: usize, grid: Grid, goal_slot: usize) -> usize {
    let p = position(rope, pos, grid);
    let (line, index) = if p.index_in_line + 1 < zong_count_in_line(rope, p.line, grid) {
        (p.line, p.index_in_line + 1)
    } else if next_shown(rope, p.line + 1, grid) < line_count(rope) {
        (next_shown(rope, p.line + 1, grid), 0)
    } else {
        return pos;
    };
    let slot = goal_slot.min(max_slot(rope, line, index, grid));
    char_at(rope, line, index, slot, grid)
}

/// Move to the **previous** 縱 — the one drawn to the *right* — keeping
/// `goal_slot`. Stays put at the start of the buffer.
pub fn prev_zong(rope: &Rope, pos: usize, grid: Grid, goal_slot: usize) -> usize {
    let p = position(rope, pos, grid);
    let (line, index) = if p.index_in_line > 0 {
        (p.line, p.index_in_line - 1)
    } else if p.line > 0 {
        match prev_shown(rope, p.line - 1, grid) {
            Some(line) => (line, zong_count_in_line(rope, line, grid) - 1),
            None => return pos,
        }
    } else {
        return pos;
    };
    let slot = goal_slot.min(max_slot(rope, line, index, grid));
    char_at(rope, line, index, slot, grid)
}

/// Which 縱 a page is anchored at: a paragraph, and which piece of it.
///
/// The renderer scrolls in these rather than in a global 縱 number, because a
/// global number cannot be found without walking the document from the top —
/// which, on a novel, is the whole novel on every keystroke.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Anchor {
    pub line: usize,
    pub index_in_line: usize,
}

impl From<Position> for Anchor {
    fn from(p: Position) -> Anchor {
        Anchor {
            line: p.line,
            index_in_line: p.index_in_line,
        }
    }
}

/// What, if anything, is drawn in a paragraph's opening squares.
///
/// **Nothing, by default.** In a printed book those two squares are white, and
/// a mark that appears at the head of *every* paragraph is a mark that says
/// nothing — the eye stops reading it by the third page. It is here because
/// while a draft is being *edited* the question 「這裏原本是不是有個空行」 is
/// a real one, and the answer is otherwise only in the line numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IndentHint {
    /// White, the way a book prints it.
    #[default]
    None,
    /// The opening squares carry a band, a shade off the page.
    Colour,
    /// A character in the first square — a `↵`, say, for the line break it
    /// stands in for.
    Symbol,
}

impl IndentHint {
    pub fn parse(value: &str) -> Option<IndentHint> {
        match value.trim().to_ascii_lowercase().as_str() {
            "none" | "off" | "無" | "无" => Some(IndentHint::None),
            "color" | "colour" | "底色" => Some(IndentHint::Colour),
            "symbol" | "mark" | "符號" | "符号" => Some(IndentHint::Symbol),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            IndentHint::None => "none",
            IndentHint::Colour => "color",
            IndentHint::Symbol => "symbol",
        }
    }
}

/// Whether `line` is off the page altogether (Feature #159).
///
/// The single blank line between two written ones, once an indent is marking
/// the paragraphs instead. Two blanks in a row are a scene break and both
/// stay; the cursor's own line always stays.
pub fn folded(_rope: &Rope, line: usize, grid: Grid) -> bool {
    // **One rule, asked — not a second copy of it.** A test of its own here
    // would differ from the horizontal page's, and flipping `:layout` would
    // change which lines of the file are on the page.
    grid.folded(line)
}

/// The first line at or after `line` that is on the page.
fn next_shown(rope: &Rope, line: usize, grid: Grid) -> usize {
    let lines = line_count(rope);
    let mut line = line;
    while line < lines && folded(rope, line, grid) {
        line += 1;
    }
    line
}

/// The last line at or before `line` that is on the page, if there is one.
fn prev_shown(rope: &Rope, line: usize, grid: Grid) -> Option<usize> {
    let mut line = line;
    while folded(rope, line, grid) {
        line = line.checked_sub(1)?;
    }
    Some(line)
}

/// The next `n` 縱 starting at `anchor`, stopping early at the end of the
/// buffer.
///
/// Costs one pass over each *paragraph the page touches*, not over the
/// document: a 縱 that continues the previous one reuses the segmentation
/// already done for its paragraph.
pub fn zongs_from(rope: &Rope, anchor: Anchor, grid: Grid, n: usize) -> Vec<Zong> {
    let lines = line_count(rope);
    let mut zongs = Vec::with_capacity(n);
    let mut line = anchor.line;
    let mut index = anchor.index_in_line;
    while zongs.len() < n && line < lines {
        if folded(rope, line, grid) {
            line += 1;
            index = 0;
            continue;
        }
        let start = rope.line_to_char(line);
        let laid = line_zongs(rope, line, grid);
        while index < laid.breaks.len() && zongs.len() < n {
            zongs.push(laid.zong(line, start, index));
            index += 1;
        }
        line += 1;
        index = 0;
    }
    zongs
}

/// The anchor `n` 縱 *before* `anchor` — that is, `n` to the right — clamped to
/// the first 縱 of the buffer.
pub fn retreat(rope: &Rope, anchor: Anchor, grid: Grid, mut n: usize) -> Anchor {
    let mut line = anchor.line;
    let mut index = anchor.index_in_line;
    loop {
        if index >= n {
            return Anchor {
                line,
                index_in_line: index - n,
            };
        }
        if line == 0 {
            return Anchor::default();
        }
        // Step past this paragraph's remaining pieces and land on the last 縱
        // of the one before it.
        n -= index + 1;
        line = match prev_shown(rope, line - 1, grid) {
            Some(line) => line,
            None => return Anchor::default(),
        };
        index = zong_count_in_line(rope, line, grid) - 1;
    }
}

/// How many 縱 forward it is from `from` to `to`, or `None` when `to` is behind
/// `from` or further ahead than `limit`.
///
/// Bounded on purpose: the renderer only ever needs to know where the cursor
/// sits *within the page*, and giving up past the page keeps this proportional
/// to the screen rather than to the document.
pub fn distance(rope: &Rope, from: Anchor, to: Anchor, grid: Grid, limit: usize) -> Option<usize> {
    let lines = line_count(rope);
    if from.line >= lines || to < from {
        return None;
    }
    let mut line = from.line;
    let mut index = from.index_in_line;
    let mut count = zong_count_in_line(rope, line, grid);
    for step in 0..=limit {
        if line == to.line && index == to.index_in_line {
            return Some(step);
        }
        index += 1;
        if index >= count {
            line = next_shown(rope, line + 1, grid);
            if line >= lines {
                return None;
            }
            index = 0;
            count = zong_count_in_line(rope, line, grid);
        }
    }
    None
}

/// Every 縱 in the buffer, in reading order: index `0` is the rightmost.
///
/// Only the renderer needs this; motion answers its questions from the cursor's
/// own line. It walks the whole document, which is why the renderer calls it
/// once per frame rather than per query.
pub fn layout(rope: &Rope, grid: Grid) -> Vec<Zong> {
    let mut zongs = Vec::new();
    for line in 0..line_count(rope) {
        let start = rope.line_to_char(line);
        let laid = line_zongs(rope, line, grid);
        for index_in_line in 0..laid.breaks.len() {
            zongs.push(laid.zong(line, start, index_in_line));
        }
    }
    zongs
}

/// The rows one 縱 draws, ready to paint.
///
/// Taken from the whole paragraph's layout rather than from the 縱's own text,
/// because a ruby group must not be re-parsed from a slice that might cut it in
/// half at a 縱 boundary.
pub fn zong_slots(rope: &Rope, zong: &Zong, grid: Grid) -> Vec<Slot> {
    let laid = line_zongs(rope, zong.line, grid);
    let (first, last) = laid.span(zong.index_in_line);
    if first >= last {
        return Vec::new();
    }
    // One 縱's worth, not the paragraph's: what the caller draws is a column,
    // and the paragraph behind it stays shared.
    laid.slots[first..last].to_vec()
}

/// **What a page of `zongs` spans**: from the first one's start to the last
/// one's end — the range a frame hands the editor as the page it drew.
///
/// The last 縱's own end, not the furthest any reaches: the 縱 of a wrapped
/// table row overlap, and a row cut by the page's edge reaches past it. Each
/// 縱 of a line ends at a different character, so this end names the page's
/// last 縱 — which is what [`page_of`] reads it back as.
pub fn span_of(zongs: &[Zong]) -> Option<(usize, usize)> {
    Some((zongs.first()?.start, zongs.last()?.end))
}

/// **The 縱 a page spanning `span` holds**, at most `limit` of them — the
/// inverse of [`span_of`].
///
/// From the 縱 holding the span's first character to the one ending where
/// the span ends: counted by which 縱 they are, not by how far each reaches,
/// so a wrapped table row — whose first 縱 spans the whole row — is not taken
/// for the end of the page.
pub fn page_of(rope: &Rope, (from, to): (usize, usize), grid: Grid, limit: usize) -> Vec<Zong> {
    let first = Anchor::from(position(rope, from, grid));
    let mut page = zongs_from(rope, first, grid, limit);
    let last = page
        .iter()
        .position(|z| z.end == to)
        .or_else(|| page.iter().position(|z| z.end >= to));
    if let Some(last) = last {
        page.truncate(last + 1);
    }
    page
}

/// **The characters `zongs` really draw**, as ranges in file order.
///
/// A 縱's range is all of it for prose; for a turned table row laid in
/// several 縱 it is not — such a 縱 holds a piece of every band, and the
/// characters between are in its neighbours — so there each character's own
/// slot is asked. What reads a page for its words (`gw`, the seek, the
/// selection's copies) reads it through this, or it would reach characters
/// that are not on the screen.
pub fn chars_drawn(rope: &Rope, zongs: &[Zong], grid: Grid) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for z in zongs {
        let laid = line_zongs(rope, z.line, grid);
        match laid.turned.is_some() {
            false => out.push((z.start, z.end)),
            true => {
                let start = rope.line_to_char(z.line);
                let (first, last) = laid.span(z.index_in_line);
                out.extend(
                    laid.slots[first..last]
                        .iter()
                        .filter(|s| holds_text(s))
                        .map(|s| (start + s.start, start + s.end)),
                );
            }
        }
    }
    out.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(out.len());
    for (a, b) in out {
        match merged.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => merged.push((a, b)),
        }
    }
    merged
}

/// Split `text` into what each slot draws, punctuation already rotated.
///
/// The renderer walks this rather than the graphemes, so a 緃中横 pair arrives
/// as one two-cell string and lands in one row.
///
/// Takes the one setting it uses rather than a whole [`Grid`]: taking the page
/// and reading only `tatechuyoko` from it is API that contradicts the value it
/// is handed.
#[cfg(test)]
pub fn slot_text(text: &str, at_most: usize) -> Vec<String> {
    let offsets = slot_offsets(text, at_most);
    let chars: Vec<char> = text.chars().collect();
    offsets
        .windows(2)
        .map(|w| {
            let slice: String = chars[w[0]..w[1]].iter().collect();
            match yumete_cjk::vertical_grapheme(&slice) {
                Some(c) => c.to_string(),
                None => slice,
            }
        })
        .collect()
}

/// How many cells a 縱 is wide: a full-width character, and the grid is built
/// on it.
pub const SLOT_CELLS: usize = 2;

/// How many cells one slot **draws in**, which is [`SLOT_CELLS`] for everything
/// but a long 緃中横 group.
///
/// A group of three or four half-width characters is one row and three or four
/// cells across, so it hangs out of its own 縱 — see [`zong_overhang`], which is
/// what the page pays for it. Asked of the drawn body rather than of the
/// characters behind it: the body is what is on the screen, and 句讀 have
/// already been rotated into it.
pub fn slot_cells(text: &str) -> usize {
    yumete_cjk::str_width(text).max(SLOT_CELLS)
}

/// How far the widest slot of `slots` hangs past its own 縱, in cells.
///
/// **The 縱 buys them for itself**, exactly as a 縱 carrying a reading buys the
/// lane beside it: the cells come out of the 行間, and only the 縱 that has a
/// long group in it pays. Both pages ask this — the terminal in `place`, the
/// plain-text one in [`render_page`] — so the two cannot disagree about where a
/// column stands.
pub fn zong_overhang(slots: &[Slot]) -> usize {
    slots
        .iter()
        .map(|s| slot_cells(&s.text) - SLOT_CELLS)
        .max()
        .unwrap_or(0)
}

/// Render the whole buffer as a plain-text vertical page: a grid of lines,
/// each holding one slot from every 縱, with the 縱 running right to left.
///
/// This is what the terminal draws, minus colour and the cursor — it exists so
/// `yumete --preview --vertical` can show the layout on stdout, and so the
/// vertical page can be diffed in a test without a terminal backend.
pub fn render_page(rope: &Rope, grid: Grid, gap: usize) -> Vec<String> {
    let mut zongs = layout(rope, grid);
    // A file's trailing newline opens an empty line that the editor needs (the
    // caret has to have somewhere to go) but a printed page does not, exactly as
    // the horizontal preview drops the same phantom line.
    if rope.len_chars() > 0 && rope.char(rope.len_chars() - 1) == '\n' {
        zongs.pop();
    }
    let rows = zongs.iter().map(|z| z.slots).max().unwrap_or(0);
    // Every 縱's slots, top to bottom; the page is then read across.
    // Each 縱 contributes its bodies and, beside them, its readings — the same
    // two columns the terminal draws.
    let columns: Vec<(Vec<String>, Vec<Option<char>>, usize)> = zongs
        .iter()
        .map(|z| {
            let rows = zong_slots(rope, z, grid);
            (
                rows.iter().map(|s| s.text.clone()).collect(),
                // A hung mark shares the margin with a reading and wins it.
                rows.iter().map(|s| s.mark.or(s.ruby)).collect(),
                zong_overhang(&rows),
            )
        })
        .collect();

    // Which 縱 carry anything in their margin, decided one 縱 at a time exactly
    // as the terminal decides it: a 縱 with no reading and no hung mark needs no
    // margin, and with the gap set to zero it sits flush against its neighbour.
    let margins: Vec<usize> = columns
        .iter()
        .map(|(_, margin, _)| usize::from(margin.iter().any(Option::is_some)))
        .collect();
    // What a long 緃中横 group hangs into the 行間, per 縱 — the same number the
    // terminal's `place` walks with. 縱 `i` hangs to its **left**, which is the
    // space between it and 縱 `i + 1`, so that space is what has to be widened.
    let overhang: Vec<usize> = columns.iter().map(|&(_, _, over)| over).collect();
    // The leftmost 縱 has no neighbour to take the cells from, so the page
    // itself opens that far in. Every row, or the rows would not line up.
    let lead = overhang.last().copied().unwrap_or(0);

    (0..rows)
        .map(|row| {
            let mut line = " ".repeat(lead);
            // 縱 0 is the rightmost, so the page is written in reverse order.
            for (i, (bodies, margin, _)) in columns.iter().enumerate().rev() {
                match bodies.get(row) {
                    // Pad a short grapheme out to the full slot so the columns
                    // stay aligned. An *empty* body — a mark-only row, or a row
                    // of a ruby group's padding — is two cells of nothing, not
                    // one; padding it to one walked the rest of the row left.
                    Some(g) => {
                        // A long 緃中横 group is wider than the 縱 and is hung
                        // by its **right** edge, so it takes back the cells
                        // reserved for it just before this 縱 was written.
                        // They are blank by construction: the region below is
                        // sized to hold the reading *and* the overhang, and the
                        // reading is written against its own 縱's edge.
                        for _ in SLOT_CELLS..yumete_cjk::str_width(g) {
                            line.pop();
                        }
                        line.push_str(g);
                        for _ in yumete_cjk::str_width(g)..SLOT_CELLS {
                            line.push(' ');
                        }
                    }
                    None => line.push_str("  "),
                }
                // The margin sits to the *right* of its base — after it in the
                // written line — and it *is* the gap rather than sitting beside
                // one: two 縱 are `max(gap, margin)` apart, which is how the
                // terminal places them. A neighbour hanging into the same space
                // is added to the reading rather than shared with it: the
                // reading's cell belongs to the character it is written over.
                let hang = i.checked_sub(1).map_or(0, |left| overhang[left]);
                let region = gap.max(margins[i] + hang);
                for cell in 0..region {
                    let glyph = margin.get(row).copied().flatten();
                    match (cell, glyph) {
                        (0, Some(c)) if margins[i] == 1 => line.push(c),
                        _ => line.push(' '),
                    }
                }
            }
            // Only the padding is trimmed, never the text: an ideographic
            // space is whitespace to `char::is_whitespace`, and trimming it
            // would eat the 全角 indent every paragraph opens with.
            line.trim_end_matches(' ').to_string()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The grid these tests read against: the default wrap length, ruby layout
    /// off, so they exercise the slot model alone. The ruby tests build their
    /// own grid.
    /// Readings written in HTML, the dialect the Yuhao documents use.
    const HTML_ONLY: Dialects = Dialects(1 << (crate::ruby::Dialect::Html as u8));

    pub(super) const G: Grid = Grid {
        // No stamp: a grid built by hand remembers nothing, because without one
        // two different documents look the same to the memo's key.
        stamp: 0,
        zong_len: 32,
        ruby: Dialects::NONE,
        readings: true,
        forms: Forms::Marks,
        hanging: false,
        sentences: false,
        tatechuyoko: 0,
        hidden: NOTHING_HIDDEN,
        folded: NOTHING_FOLDED,
        table: NOTHING_TURNED,
        bands: NOTHING_MEASURED,
        drawn: NOTHING_DRAWN,
        indent: 0,
        open_line: usize::MAX,
    };

    /// Readings laid out, so the ruby tests exercise the layout.
    pub(super) const RUBY: Grid = Grid {
        ruby: HTML_ONLY,
        ..G
    };

    /// Half-width pairs packed at the classic setting, for the 緃中横 tests.
    pub(super) const PACKED: Grid = Grid {
        tatechuyoko: TATECHUYOKO_CLASSIC,
        ..G
    };

    /// Packed as far as yumete will go, where a group hangs into the 行間.
    pub(super) const PACKED_LONG: Grid = Grid {
        tatechuyoko: TATECHUYOKO_MAX,
        ..G
    };

    fn rope(text: &str) -> Rope {
        Rope::from_str(text)
    }

    #[test]
    fn a_short_paragraph_is_one_zong() {
        let r = rope("春江潮水連海平");
        let zongs = layout(&r, G);
        assert_eq!(zongs.len(), 1);
        assert_eq!(zongs[0].slots, 7);
        assert!(zongs[0].starts_line());
    }

    #[test]
    fn a_zong_does_not_open_with_a_full_stop() {
        // 行首禁則, down the column. The horizontal page has always done this;
        // the vertical page — the reason to choose this editor — did not, and
        // a 縱 opening with 。 is the one typographic error a Chinese reader
        // cannot fail to see.
        //
        // Ten slots to a 縱, and the eleventh character is the stop, so the
        // unadjusted break puts it at the head of the second column.
        let rope = Rope::from_str("一二三四五六七八九十。十一十二\n");
        let grid = Grid {
            zong_len: 10,
            hanging: false,
            ..Grid::default()
        };
        let zongs = layout(&rope, grid);
        assert!(zongs.len() >= 2);
        let second: String = zong_slots(&rope, &zongs[1], grid)
            .iter()
            .map(|s| s.text.as_str())
            .collect();
        assert!(
            !second.starts_with('。') && !second.starts_with('︒'),
            "a 縱 opened with a full stop: {second:?}"
        );
        // The stop went down with the character it belongs to — 追い出し, the
        // same strategy the horizontal wrap uses, so the two pages never
        // disagree about where a paragraph breaks.
        assert!(second.starts_with('十'), "{second:?}");
        let first: String = zong_slots(&rope, &zongs[0], grid)
            .iter()
            .map(|s| s.text.as_str())
            .collect();
        assert_eq!(first.chars().count(), 9, "{first:?}");
    }

    /// **A retreat that cannot help is not taken**, down the column too.
    ///
    /// 連接號 `—` is 行首禁則, so a run of them offends the rule at every
    /// boundary and retreating only moves the offence. The 縱 came out short
    /// for nothing — and the horizontal page had the same bug, which is why
    /// they give up at the same point: the cursor's 縱 and the drawn 縱 have
    /// to agree about where a paragraph breaks.
    #[test]
    fn a_run_of_connectors_fills_the_zong() {
        let grid = Grid {
            zong_len: 10,
            hanging: false,
            ..Grid::default()
        };
        for mark in ['—', '…'] {
            let rope = Rope::from_str(&format!(
                "{}\n",
                std::iter::repeat_n(mark, 25).collect::<String>()
            ));
            let zongs = layout(&rope, grid);
            assert_eq!(zongs[0].slots, 10, "{mark} 填滿第一縱");
            assert_eq!(zongs[1].slots, 10, "{mark} 填滿第二縱");
        }
    }

    #[test]
    fn a_zong_does_not_close_with_an_opening_bracket() {
        // 行尾禁則: 「 introduces what follows it, so it goes down with it.
        let rope = Rope::from_str("一二三四五六七八九「十」十一\n");
        let grid = Grid {
            zong_len: 10,
            hanging: false,
            ..Grid::default()
        };
        let zongs = layout(&rope, grid);
        assert!(zongs.len() >= 2);
        let first: String = zong_slots(&rope, &zongs[0], grid)
            .iter()
            .map(|s| s.text.as_str())
            .collect();
        assert!(
            !first.ends_with('「') && !first.ends_with('﹁'),
            "a 縱 closed with an opening bracket: {first:?}"
        );
    }

    #[test]
    fn every_slot_of_a_line_is_in_exactly_one_zong() {
        // The invariant a break table has to keep, and the reason there is now
        // one of them rather than five: the cursor's 縱 and the drawn 縱 must
        // agree about which character it is standing on.
        let rope = Rope::from_str("一二三。四五六「七八」九十。十一十二十三、十四\n");
        for zong_len in 2..12 {
            let grid = Grid {
                zong_len,
                hanging: false,
                ..Grid::default()
            };
            let zongs = layout(&rope, grid);
            let mut seen = 0;
            for (i, zong) in zongs.iter().enumerate() {
                let drawn = zong_slots(&rope, zong, grid).len();
                assert_eq!(drawn, zong.slots, "縱 {i} at width {zong_len}");
                seen += drawn;
            }
            let total = line_slots_in(rope.line(0).to_string().trim_end(), grid, &[]).len();
            assert_eq!(seen, total, "width {zong_len}: {} 縱", zongs.len());
            // And every character's own position agrees with the layout.
            for pos in 0..rope.len_chars() {
                let p = position(&rope, pos, grid);
                if p.line != 0 {
                    continue;
                }
                assert!(
                    p.index_in_line < zongs.len(),
                    "char {pos} at width {zong_len} claims 縱 {}",
                    p.index_in_line
                );
                assert!(
                    p.slot <= zongs[p.index_in_line].slots,
                    "char {pos} at width {zong_len}: slot {} of a {}-slot 縱",
                    p.slot,
                    zongs[p.index_in_line].slots
                );
            }
        }
    }

    #[test]
    fn a_paragraph_opens_two_squares_in() {
        // A Chinese paragraph is marked by an indent of two 字, not by a blank
        // line — and the blank line costs a whole 縱 of the page.
        let grid = Grid { indent: 2, ..G };
        let slots = line_slots_in("那年冬天", grid, &[]);
        assert_eq!(slots.len(), 6, "two empty squares, then four characters");
        assert!(slots[0].text.is_empty() && slots[0].start == slots[0].end);
        assert!(slots[1].text.is_empty());
        assert_eq!(slots[2].text, "那");

        // The file is untouched: this is a view, so the document still exports
        // as the paragraphs it is.
        let rope = Rope::from_str("那年冬天\n");
        assert_eq!(rope.to_string(), "那年冬天\n");

        // And the cursor never sits in the indent: at the line's start it is on
        // the first real character.
        let p = position(&rope, 0, grid);
        assert_eq!(p.slot, 2, "past the padding");
        assert_eq!(char_at(&rope, 0, 0, p.slot, grid), 0, "…and on 那");
    }

    #[test]
    fn only_prose_is_indented() {
        let grid = Grid { indent: 2, ..G };
        for line in [
            "# 第一章",
            "- 一項",
            "+ 一項",
            "> 引文",
            "| a | b |",
            "```",
            "~~~",
            "[^1]: 一條腳註",
            "  已經縮進了",
        ] {
            let slots = line_slots_in(line, grid, &[]);
            assert!(
                slots.first().is_some_and(|s| !s.text.is_empty()),
                "{line:?} should not be indented"
            );
        }
        // A blank line stays blank.
        assert!(line_slots_in("", grid, &[]).is_empty());
        // …but a paragraph may perfectly well open with a link.
        let slots = line_slots_in("[書名](a.md) 是這樣寫的。", grid, &[]);
        assert!(
            slots[0].text.is_empty() && slots[1].text.is_empty(),
            "{slots:?}"
        );
    }

    #[test]
    fn the_indent_costs_the_first_zong_its_squares() {
        // It is made of slots, so it is paid for where a reader sees it paid:
        // the paragraph's first 縱 holds two characters fewer.
        let rope = Rope::from_str("一二三四五六七八九十\n");
        let grid = Grid {
            zong_len: 5,
            indent: 2,
            ..G
        };
        let zongs = layout(&rope, grid);
        assert_eq!(zongs[0].slots, 5, "two of them empty");
        let first: String = zong_slots(&rope, &zongs[0], grid)
            .iter()
            .map(|s| s.text.as_str())
            .collect();
        assert_eq!(first, "一二三");
    }

    #[test]
    fn a_long_paragraph_wraps_into_several_zong() {
        let r = rope(&"字".repeat(70));
        let zongs = layout(&r, G);
        assert_eq!(zongs.len(), 3);
        assert_eq!(zongs[0].slots, 32);
        assert_eq!(zongs[1].slots, 32);
        assert_eq!(zongs[2].slots, 6);
        // The pieces are consecutive and cover the paragraph.
        assert_eq!(zongs[0].end, zongs[1].start);
        assert_eq!(zongs[2].end, 70);
    }

    #[test]
    fn an_empty_paragraph_still_takes_a_zong() {
        let r = rope("上\n\n下");
        let zongs = layout(&r, G);
        assert_eq!(zongs.len(), 3);
        assert_eq!(zongs[1].slots, 0);
        assert_eq!(zongs[1].line, 1);
    }

    #[test]
    fn position_reports_the_piece_and_slot() {
        let r = rope(&"字".repeat(70));
        assert_eq!(position(&r, 0, G).slot, 0);
        assert_eq!(position(&r, 31, G).index_in_line, 0);
        assert_eq!(position(&r, 31, G).slot, 31);
        assert_eq!(position(&r, 32, G).index_in_line, 1);
        assert_eq!(position(&r, 32, G).slot, 0);
        assert_eq!(position(&r, 70, G).index_in_line, 2);
        assert_eq!(position(&r, 70, G).slot, 6);
    }

    /// A paragraph that fills its last 縱 exactly parks the caret on the spare
    /// row rather than opening an empty column.
    #[test]
    fn end_of_an_exactly_full_paragraph_uses_the_spare_slot() {
        let r = rope(&"字".repeat(32));
        assert_eq!(layout(&r, G).len(), 1);
        let p = position(&r, 32, G);
        assert_eq!(p.index_in_line, 0);
        assert_eq!(p.slot, 32);
    }

    #[test]
    fn next_zong_walks_left_within_and_across_paragraphs() {
        let r = rope(&format!("{}\n{}", "字".repeat(70), "文".repeat(5)));
        // Slot 3 of the first 縱 → slot 3 of the second.
        let pos = next_zong(&r, 3, G, 3);
        assert_eq!(position(&r, pos, G).index_in_line, 1);
        assert_eq!(position(&r, pos, G).slot, 3);
        // From the paragraph's last 縱 into the next paragraph, whose 縱 is
        // shorter — the slot is clamped to its end.
        let pos = next_zong(&r, 64 + 3, G, 3);
        assert_eq!(position(&r, pos, G).line, 1);
        assert_eq!(position(&r, pos, G).slot, 3);
        let pos = next_zong(&r, 64 + 30, G, 30);
        assert_eq!(position(&r, pos, G).line, 1);
        assert_eq!(position(&r, pos, G).slot, 5);
    }

    #[test]
    fn prev_zong_walks_right_and_stops_at_the_start() {
        let r = rope(&"字".repeat(70));
        let pos = prev_zong(&r, 40, G, 8);
        assert_eq!(position(&r, pos, G).index_in_line, 0);
        assert_eq!(position(&r, pos, G).slot, 8);
        // Already in the first 縱 of the first paragraph: stay put.
        assert_eq!(prev_zong(&r, 5, G, 5), 5);
    }

    #[test]
    fn next_zong_stops_at_the_end_of_the_buffer() {
        let r = rope("終");
        assert_eq!(next_zong(&r, 0, G, 0), 0);
    }

    /// A file's trailing newline opens one more 縱, and the caret must land on
    /// *that* one — not back on top of the last character of the paragraph
    /// before it. `layout` and `position` have to agree about it.
    #[test]
    fn a_trailing_newline_opens_a_zong_for_the_caret() {
        let r = rope("上下\n");
        let zongs = layout(&r, G);
        assert_eq!(zongs.len(), 2);
        assert_eq!(zongs[1].line, 1);
        assert_eq!(zongs[1].slots, 0);

        let end = r.len_chars();
        let p = position(&r, end, G);
        assert_eq!((p.line, p.index_in_line, p.slot), (1, 0, 0));

        // …and `h` can still walk onto it, rather than being dead there.
        let onto = next_zong(&r, 0, G, 0);
        assert_eq!(position(&r, onto, G).line, 1);
        assert_eq!(next_zong(&r, end, G, 0), end, "nothing past the last 縱");
    }

    #[test]
    fn a_page_lays_each_paragraph_out_once() {
        // A Chinese chapter is one paragraph, and the vertical page asks
        // `zongs_from` and then `zong_slots` for every 縱 on it — so an
        // unmemoised layout ran over the whole chapter once per column: 565 ms
        // a keystroke on 500,000 characters.
        let r = rope(&"那年冬天，山下起了大雪。".repeat(4_000));
        // Stamped, as the editor stamps it: which document and which version.
        // Without one nothing is remembered — see `Grid::stamp` — which is the
        // right answer for a grid built by hand and the wrong one for a page.
        let grid = Grid { zong_len: 24, ..G }.with_stamp(1);
        reset_layout_count();
        let page = zongs_from(
            &r,
            Anchor {
                line: 0,
                index_in_line: 0,
            },
            grid,
            40,
        );
        for zong in &page {
            let _ = zong_slots(&r, zong, grid);
        }
        assert_eq!(page.len(), 40, "a page of 縱");
        assert_eq!(
            layout_count(),
            1,
            "the paragraph is laid out once for the whole page"
        );
    }

    #[test]
    fn zongs_from_walks_a_page_without_reading_the_whole_document() {
        let r = rope(&format!(
            "{}\n{}\n{}",
            "字".repeat(70),
            "文",
            "句".repeat(40)
        ));
        let page = zongs_from(
            &r,
            Anchor {
                line: 0,
                index_in_line: 1,
            },
            G,
            4,
        );
        assert_eq!(page.len(), 4);
        assert_eq!(
            page.iter()
                .map(|z| (z.line, z.index_in_line, z.slots))
                .collect::<Vec<_>>(),
            [(0, 1, 32), (0, 2, 6), (1, 0, 1), (2, 0, 32)]
        );
        // Asking past the end simply returns fewer.
        assert_eq!(
            zongs_from(
                &r,
                Anchor {
                    line: 2,
                    index_in_line: 1
                },
                G,
                5
            )
            .len(),
            1
        );
    }

    #[test]
    fn retreat_and_distance_are_inverses_across_paragraphs() {
        let r = rope(&format!(
            "{}\n{}\n{}",
            "字".repeat(70),
            "文",
            "句".repeat(40)
        ));
        let last = Anchor {
            line: 2,
            index_in_line: 1,
        };
        // 0,0 · 0,1 · 0,2 · 1,0 · 2,0 · 2,1 — six 縱 in all.
        assert_eq!(retreat(&r, last, G, 5), Anchor::default());
        assert_eq!(
            retreat(&r, last, G, 2),
            Anchor {
                line: 1,
                index_in_line: 0
            }
        );
        // Clamps rather than wrapping.
        assert_eq!(retreat(&r, last, G, 99), Anchor::default());

        assert_eq!(distance(&r, Anchor::default(), last, G, 10), Some(5));
        assert_eq!(
            distance(&r, Anchor::default(), last, G, 4),
            None,
            "past the limit"
        );
        assert_eq!(distance(&r, last, Anchor::default(), G, 10), None, "behind");
        assert_eq!(distance(&r, last, last, G, 10), Some(0));
    }

    /// The windowed walk and the whole-document layout must agree, or the page
    /// would drift from what the motions think is on it.
    #[test]
    fn zongs_from_agrees_with_the_full_layout() {
        let r = rope(&format!(
            "{}\n\n{}\n{}",
            "字".repeat(70),
            "文",
            "句".repeat(33)
        ));
        let all = layout(&r, G);
        for skip in 0..all.len() {
            let anchor = Anchor {
                line: all[skip].line,
                index_in_line: all[skip].index_in_line,
            };
            assert_eq!(
                zongs_from(&r, anchor, G, all.len()),
                all[skip..],
                "from {skip}"
            );
            assert_eq!(
                distance(&r, Anchor::default(), anchor, G, all.len()),
                Some(skip)
            );
            assert_eq!(retreat(&r, anchor, G, skip), Anchor::default());
        }
    }

    #[test]
    fn render_page_lays_columns_out_right_to_left() {
        let r = rope("上下\n左右");
        let page = render_page(&r, G, 1);
        // Two 縱, the first paragraph on the right.
        assert_eq!(page, vec!["左 上".to_string(), "右 下".to_string()]);
    }

    #[test]
    fn render_page_drops_the_phantom_trailing_zong() {
        // The editor shows a column for the trailing newline; a printed page
        // must not open with a blank one.
        assert_eq!(render_page(&rope("上下\n"), G, 1), vec!["上", "下"]);
    }

    /// A 緃中横 group wider than the 字 is one row, and the page opens the
    /// 行間 for it rather than letting it land on the 縱 beside it.
    #[test]
    fn render_page_opens_the_gap_for_a_long_group() {
        let r = rope("第1997章\n甲乙");
        let page = render_page(&r, PACKED_LONG, 0);
        // 甲乙 is the second paragraph, so it stands to the **left**, and it
        // stands two cells further off than a bare 字 would: those two cells
        // are what `1997` hangs into.
        assert_eq!(
            page,
            vec![
                "甲  第".to_string(),
                "乙1997".to_string(),
                "    章".to_string(),
            ]
        );
        // The overhang is the whole of the difference: with the group packed
        // two at a time there is nothing to hang and the columns are flush.
        assert_eq!(
            render_page(&r, PACKED, 0),
            vec![
                "甲第".to_string(),
                "乙1".to_string(),
                "  9".to_string(),
                "  9".to_string(),
                "  7".to_string(),
                "  章".to_string(),
            ]
        );
    }

    #[test]
    fn render_page_rotates_punctuation() {
        let r = rope("「甲」。");
        let page = render_page(&r, G, 1);
        assert_eq!(page, vec!["﹁", "甲", "﹂", "︒"]);
    }

    /// The reading is longer than the base, so the base is spaced out to make
    /// room — mono-ruby with spacing, which is what keeps two adjacent readings
    /// from colliding.
    #[test]
    fn a_ruby_group_spaces_its_base_against_the_reading() {
        let ruby = RUBY;
        let slots = line_slots_in("他<ruby>口<rt>kǒu</rt></ruby>很", RUBY, &[]);
        let bodies: Vec<&str> = slots.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(
            bodies,
            ["他", "", "口", "", "很"],
            "口 centred in three rows"
        );
        let readings: Vec<Option<char>> = slots.iter().map(|s| s.ruby).collect();
        assert_eq!(
            readings,
            [None, Some('k'), Some('ǒ'), Some('u'), None],
            "the reading runs beside the space it opened"
        );

        // The markup itself never takes a row of its own.
        let r = rope("他<ruby>口<rt>kǒu</rt></ruby>很");
        assert_eq!(layout(&r, ruby)[0].slots, 5);
    }

    /// A reading shorter than the word it reads sits against the middle of it
    /// — JLREQ §3.3.6, the same rule the base follows when the reading is the
    /// longer of the two.
    #[test]
    fn a_group_reading_is_centred_against_its_word() {
        let slots = line_slots_in("<ruby>上海話<rt>zon</rt></ruby>好", RUBY, &[]);
        let bodies: Vec<&str> = slots.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(bodies, ["上", "海", "話", "好"]);
        let readings: Vec<Option<char>> = slots.iter().map(|s| s.ruby).collect();
        assert_eq!(readings, [Some('z'), Some('o'), Some('n'), None]);

        // Two rows of reading over four of base: one row of space above it and
        // one below, rather than the reading starting at the top and pointing
        // at 上.
        let slots = line_slots_in("<ruby>上海話劇<rt>zo</rt></ruby>好", RUBY, &[]);
        let readings: Vec<Option<char>> = slots.iter().map(|s| s.ruby).collect();
        assert_eq!(readings, [None, Some('z'), Some('o'), None, None]);

        // An odd row left over goes below, so a reading never sits lower than
        // the middle of its word.
        let slots = line_slots_in("<ruby>上海話<rt>zo</rt></ruby>好", RUBY, &[]);
        let readings: Vec<Option<char>> = slots.iter().map(|s| s.ruby).collect();
        assert_eq!(readings, [Some('z'), Some('o'), None, None]);
    }

    #[test]
    fn two_adjacent_readings_do_not_collide() {
        let slots = line_slots_in(
            "<ruby>口<rt>kǒu</rt></ruby><ruby>囗<rt>wéi</rt></ruby>",
            RUBY,
            &[],
        );
        assert_eq!(slots.len(), 6, "three rows each");
        let readings: String = slots.iter().filter_map(|s| s.ruby).collect();
        assert_eq!(readings, "kǒuwéi");
    }

    #[test]
    fn a_reading_group_is_not_cut_in_half_by_a_zong_boundary() {
        // A group is laid out across several slots — the reading dealt down
        // the ruby column, the base centred against it. Cut it, and the base
        // stays in this 縱 while the rest of its reading runs down the next
        // one, centred against nothing.
        let text = "一二三四五六<ruby>漢字<rt>kanji</rt></ruby>七八九十\n";
        let rope = Rope::from_str(text);
        let grid = Grid {
            zong_len: 8,
            ruby: HTML_ONLY,
            hanging: false,
            ..Grid::default()
        };
        let chars: Vec<char> = text.trim_end().chars().collect();
        let groups = crate::ruby::groups(&chars, HTML_ONLY);
        assert_eq!(groups.len(), 1);
        let zongs = layout(&rope, grid);
        // Every 縱 boundary falls outside the group, or on its very first slot.
        for zong in &zongs {
            let at = zong.start;
            assert!(
                !(at > groups[0].start && at < groups[0].end),
                "a 縱 begins inside the group at char {at}",
            );
        }
        // And the adjustment really fired: the group straddles slot 8, so the
        // first 縱 gave up its last slots rather than cut it.
        assert!(zongs[0].slots < 8, "{} slots", zongs[0].slots);
    }

    #[test]
    fn a_reading_shorter_than_its_base_does_not_shrink_it() {
        let slots = line_slots_in("<ruby>漢字<rt>hz</rt></ruby>", RUBY, &[]);
        let bodies: Vec<&str> = slots.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(bodies, ["漢", "字"]);
        assert_eq!(
            slots.iter().map(|s| s.ruby).collect::<Vec<_>>(),
            [Some('h'), Some('z')]
        );
    }

    /// With ruby layout off the markup is exactly the text it is, so it can be
    /// read and edited.
    #[test]
    fn ruby_off_shows_the_markup() {
        let slots = line_slots_in("<ruby>口<rt>kǒu</rt></ruby>", G, &[]);
        let bodies: String = slots.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(bodies, "<ruby>口<rt>kǒu</rt></ruby>");
        assert!(slots.iter().all(|s| s.ruby.is_none()));
    }

    /// The cursor has to land inside the group, and stepping over it must not
    /// walk through the tags one character at a time.
    #[test]
    fn the_cursor_steps_over_a_ruby_group_by_row() {
        let ruby = RUBY;
        let r = rope("他<ruby>口<rt>kǒu</rt></ruby>很");
        assert_eq!(position(&r, 0, ruby).slot, 0, "他");
        // Anywhere inside the group maps to one of its three rows.
        for pos in 1..r.len_chars() - 1 {
            let slot = position(&r, pos, ruby).slot;
            assert!(
                (1..=3).contains(&slot) || slot == 4,
                "pos {pos} → slot {slot}"
            );
        }
        assert_eq!(position(&r, r.len_chars() - 1, ruby).slot, 4, "很");
    }

    /// Slots are grapheme clusters, so an ideographic variation sequence takes
    /// one row, not two.
    /// 緃中横: a short run of half-width characters is turned sideways into one
    /// slot, so a year or a chapter number reads as a number.
    #[test]
    fn digits_pack_sideways_into_one_slot_when_asked() {
        let r = rope("第12章");
        let zongs = layout(&r, PACKED);
        assert_eq!(zongs[0].slots, 3, "第 / 12 / 章");
        assert_eq!(slot_text("第12章", TATECHUYOKO_CLASSIC), ["第", "12", "章"]);

        // The cursor agrees: the character after the pair is slot 2, not 3.
        assert_eq!(position(&r, 1, PACKED).slot, 1, "on the 1");
        assert_eq!(position(&r, 2, PACKED).slot, 1, "still inside the pair");
        assert_eq!(position(&r, 3, PACKED).slot, 2, "on 章");
    }

    #[test]
    fn packing_is_off_by_default() {
        // One letter to a row: turned sideways a pair reads as a syllable that
        // is not there.
        assert_eq!(slot_text("yume", 0), ["y", "u", "m", "e"]);
        assert_eq!(slot_text("第12章", 0), ["第", "1", "2", "章"]);
        // One is no group either: a lone letter already has its own row.
        assert_eq!(slot_text("第12章", 1), ["第", "1", "2", "章"]);
    }

    #[test]
    fn a_run_too_long_to_pack_is_not_packed_at_all() {
        // **The whole run, or none of it.** Two slots of two turned 「2026」
        // into 「20」 over 「26」 — two numbers, and read as two numbers. A run
        // that will not fit is set the way a Japanese book sets a long number
        // in a 縱: one character to a slot, straight up.
        let two = TATECHUYOKO_CLASSIC;
        assert_eq!(slot_text("2026年", two), ["2", "0", "2", "6", "年"]);
        assert_eq!(slot_text("abcde", two), ["a", "b", "c", "d", "e"]);
        // A run that *does* fit still packs, which is the whole point: 第12章
        // reads as a number rather than a stack of loose digits.
        assert_eq!(slot_text("第12章", two), ["第", "12", "章"]);
        assert_eq!(slot_text("第7章", two), ["第", "7", "章"]);
        // Warning: **The limit is a count of characters, not of 字.** Raise it and
        // the very same run is one row — 「2026」 four cells across, hanging
        // out of a 縱 two cells wide.
        assert_eq!(slot_text("2026年", 4), ["2026", "年"]);
        assert_eq!(slot_text("abcde", 4), ["a", "b", "c", "d", "e"]);
        assert_eq!(slot_text("abcde", 5), ["abcde"]);
    }

    /// A 句讀 mark stops being a row of its own and hangs beside the character
    /// it follows, so the text runs unbroken down the 縱.
    #[test]
    fn a_mark_hangs_beside_the_character_it_follows() {
        let hanging = G.with_hanging(true);
        let slots = line_slots_in("春江。潮水，", hanging, &[]);
        let bodies: Vec<&str> = slots.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(bodies, ["春", "江", "潮", "水"], "four rows, not six");
        assert_eq!(
            slots.iter().map(|s| s.mark).collect::<Vec<_>>(),
            [None, Some('｡'), None, Some(',')],
            "and the marks are rotated, in the margin"
        );

        // Off, they take a square each, as they did.
        assert_eq!(line_slots_in("春江。", G, &[]).len(), 3);
    }

    /// An opening bracket introduces what follows it, so it hangs beside *that*
    /// character — which is also what keeps the text column unbroken.
    #[test]
    fn an_opener_hangs_on_the_character_it_introduces() {
        let slots = line_slots_in("曰「春江", G.with_hanging(true), &[]);
        assert_eq!(
            slots.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(),
            ["曰", "春", "江"],
            "three rows: the bracket costs none"
        );
        assert_eq!(
            slots.iter().map(|s| s.mark).collect::<Vec<_>>(),
            [None, Some('｢'), None],
            "and it sits beside 春, not 曰"
        );
    }

    /// 「。」 ends a line of speech, and is common enough that the second mark
    /// must not fall back into the text column.
    #[test]
    fn markup_taken_off_the_page_joins_the_slot_beside_it() {
        // 所見即所得: the `**` is not a row of its own. It belongs to the slot
        // beside it, so `l` steps over it in one press and a 縱 holds writing
        // rather than asterisks.
        // The page says what is off it — this test *is* the editor, so it
        // says so itself: `**` at 1..3 and at 4..6.
        let slots = line_slots_in("那**年**冬", G, &[(1, 3), (4, 6)]);
        let texts: Vec<&str> = slots.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["那", "年", "冬"]);
        // …and the ranges cover every character of the line between them, so
        // there is nowhere to step that is not on the screen. Hidden markup
        // joins the slot *after* it, which is why 年 carries the opening `**`
        // and 冬 carries the closing one.
        assert_eq!((slots[0].start, slots[0].end), (0, 1), "那");
        assert_eq!((slots[1].start, slots[1].end), (1, 4), "**年");
        assert_eq!((slots[2].start, slots[2].end), (4, 7), "**冬");

        // The construct the cursor is in is shown whole — which is a decision
        // the *editor* makes, and it makes it by handing over nothing hidden.
        let texts: Vec<String> = line_slots_in("那**年**冬", G, &[])
            .into_iter()
            .map(|s| s.text)
            .collect();
        assert_eq!(texts, ["那", "*", "*", "年", "*", "*", "冬"]);
    }

    #[test]
    fn the_cursors_own_construct_is_shown_in_the_vertical_page_too() {
        // The whole invariant depends on where the selection is: without it the
        // construct under the cursor is hidden like any other, and `j` steps
        // onto an asterisk that is not on the screen.
        let rope = Rope::from_str("那**年**冬\n");
        // Nothing hidden on this line: the selection is holding the construct
        // open, and it is the editor that decides that.
        let grid = G;
        let texts: Vec<String> = zong_slots(
            &rope,
            &zongs_from(&rope, Anchor::default(), grid, 1)[0],
            grid,
        )
        .into_iter()
        .map(|s| s.text)
        .collect();
        assert_eq!(texts, ["那", "*", "*", "年", "*", "*", "冬"]);

        // With the cursor elsewhere on the line it comes off again — which
        // the page says by hiding it.
        let off = |_: usize| vec![(1usize, 3usize), (4, 6)];
        let grid = G.with_hidden(&off);
        let texts: Vec<String> = zong_slots(
            &rope,
            &zongs_from(&rope, Anchor::default(), grid, 1)[0],
            grid,
        )
        .into_iter()
        .map(|s| s.text)
        .collect();
        assert_eq!(texts, ["那", "年", "冬"]);
    }

    #[test]
    fn every_character_of_a_line_belongs_to_some_slot() {
        // Nothing may be steppable-onto that is not on the screen — so the
        // slots have to tile the line, whatever is hidden and wherever the
        // markup sits next to a ruby group.
        for line in [
            "那**年**<ruby>漢<rt>h</rt></ruby>冬",
            "**年**<ruby>漢<rt>h</rt></ruby>",
            "%%整行都是批注%%",
            "`碼`",
            "[](x)",
            "那**年",
            // A reading of **more than one character**, which is what every
            // real one is: the base then needs padding rows above it, and the
            // group's own tags must not land on a row whose range is empty,
            // or `<ruby>` belongs to no slot at all. `<rt>h</rt>` alone is the
            // one length at which that cannot happen.
            "他<ruby>漢<rt>hàn</rt></ruby>字。",
            "曰「<ruby>漢<rt>hàn</rt></ruby>字",
            "「<ruby>口<rt>kǒu</rt></ruby>」和「<ruby>囗<rt>wéi</rt></ruby>」。",
            // Markup inside the base: the base is text like any other.
            "<ruby>**永和**<rt>えいわ</rt></ruby>九年。",
            // A mark that arrives while an opening bracket is still waiting.
            "條目（；，。￥）不改",
        ] {
            // Whatever the editor says is off the page — here, the markup
            // Markdown itself would take off.
            let hidden = crate::markdown::hidden(&crate::markdown::spans(line), None);
            // 標點旁置 makes the reading take the rows *above* the base
            // outright, so every ruby group has padding rows — with it on, a
            // one-character reading is not the safe case either.
            for grid in [
                RUBY,
                Grid {
                    hanging: true,
                    ..RUBY
                },
            ] {
                let slots = line_slots_in(line, grid, &hidden);
                let n = line.chars().count();
                for at in 0..n {
                    assert!(
                        slots.iter().any(|s| at >= s.start && at < s.end),
                        "char {at} of {line:?} is in no slot (hanging={})",
                        grid.hanging
                    );
                }
                // …and in document order, because `position` looks a caret up
                // in them with a binary search, which on unsorted rows does not
                // fail — it answers with the wrong row.
                assert!(
                    slots.windows(2).all(|w| w[0].start <= w[1].start),
                    "{line:?} (hanging={}) is out of order: {:?}",
                    grid.hanging,
                    slots.iter().map(|s| s.start).collect::<Vec<_>>()
                );
                assert!(!slots.is_empty(), "{line:?} has nowhere to put the cursor");
            }
        }
    }

    /// 所見即所得 does not turn 標點旁置 off, and does not turn 禁則處理 off.
    ///
    /// Neither reads the character at a slot's *start*, which after a hidden
    /// run is an asterisk: 那年**冬天**。 would give its 。 a whole square while
    /// 那年冬天。 hangs it, and a 。 at a column's head would be let through
    /// because the rule was asked about `*`.
    #[test]
    fn what_comes_off_the_page_does_not_change_the_other_settings() {
        let hang = Grid { hanging: true, ..G };
        let mark_of = |line: &str| -> Vec<Option<char>> {
            let hidden = crate::markdown::hidden(&crate::markdown::spans(line), None);
            line_slots_in(line, hang, &hidden)
                .iter()
                .map(|s| s.mark)
                .collect()
        };
        assert!(mark_of("那年冬天。").contains(&Some('｡')), "the 。 hangs");
        assert!(
            mark_of("那年**冬天**。").contains(&Some('｡')),
            "…and it still hangs when there is markup on the page"
        );

        // 禁則: a 。 may not open a 縱, markup or no markup.
        let opens_with = |line: &str, len: usize| -> Vec<char> {
            let hidden = crate::markdown::hidden(&crate::markdown::spans(line), None);
            let chars: Vec<char> = line.chars().collect();
            let grid = Grid { zong_len: len, ..G };
            let slots = line_slots_in(line, grid, &hidden);
            let groups = crate::ruby::groups(&chars, grid.ruby);
            zong_breaks(&chars, &slots, len, &groups, &hidden, false)
                .iter()
                .filter_map(|&b| slots.get(b))
                .filter_map(|s| s.text.chars().next())
                .collect()
        };
        for line in [
            "一二三四五六七八九十甲乙。丙丁戊己",
            "一二三四五六七八九十甲**乙**。丙丁戊己",
        ] {
            let heads = opens_with(line, 12);
            assert!(
                !heads.contains(&'︒') && !heads.contains(&'。'),
                "{line:?} opens a 縱 with 。: {heads:?}"
            );
        }
    }

    /// `:view-sentence` (Feature #237): a 縱 ends where the 句 does — and the file
    /// is not touched, which is what the manual's `:%s/。/。\n/g` could never
    /// say.
    #[test]
    fn one_sentence_to_a_zong() {
        // Each 縱's opening character, at a measure far longer than any of the
        // sentences: without `sentences` the whole line is one 縱.
        let heads = |line: &str, len: usize, sentences: bool| -> Vec<String> {
            let grid = Grid {
                zong_len: len,
                sentences,
                ..G
            };
            let chars: Vec<char> = line.chars().collect();
            let slots = line_slots_in(line, grid, &[]);
            let groups = crate::ruby::groups(&chars, grid.ruby);
            zong_breaks(&chars, &slots, len, &groups, &[], sentences)
                .iter()
                .filter_map(|&b| slots.get(b))
                .map(|s| s.text.to_string())
                .collect()
        };

        let line = "雪下得極早。她說：「你回來了。」他沒有答話。";
        assert_eq!(heads(line, 40, false).len(), 1, "one 縱 without it");
        // Three 句 — and the third opens at 他, not at 」: a quotation closes
        // the sentence it belongs to.
        assert_eq!(heads(line, 40, true), ["雪", "她", "他"]);

        // A 句 longer than the measure still wraps: one 句 to a 縱 is the most a
        // 縱 holds, not a licence to run off the foot of the page.
        let long = "一二三四五六七八九十。甲乙丙";
        assert_eq!(heads(long, 6, true), ["一", "七", "甲"]);

        // 禁則 still holds where the measure does the breaking, and a sentence
        // break never leaves a 。 at the head of a 縱.
        for zong in heads("一二三四五。六七八九十。", 4, true) {
            assert_ne!(zong, "︒");
            assert_ne!(zong, "。");
        }
    }

    /// **Every character in exactly one row, and the rows in document order** —
    /// over every short line that can be built from the characters that fight.
    ///
    /// Enumerated rather than chosen: each of these defects was found by
    /// somebody reading the code and none by the tests, because the test that
    /// existed asked whether every character was in *at least* one slot. Two
    /// rows holding one character is the same defect as none holding it —
    /// `position` binary-searches the rows, and a caret that resolves into the
    /// wrong one of two overlapping rows is drawn a row off the mark.
    /// 禁則處理 against the marks a Chinese manuscript actually uses.
    ///
    /// The set is not derived from what fits in a one-cell margin, which is a
    /// rendering question — that would leave `》〉』】〕` and the 簡體 quotes
    /// `”’` free to open a column, thirteen times on one page of 論語集解.
    #[test]
    fn the_marks_that_may_not_open_a_line_are_the_ones_clreq_names() {
        for c in [
            '、', '，', '。', '：', '；', '！', '？', '」', '』', '”', '’', '）', '〕', '】', '》',
            '〉', '·', '—', '…', '～',
        ] {
            assert!(
                crate::wrap::forbidden_at_row_start(c),
                "{c} may not open a line (clreq §6.1.1)"
            );
        }
        for c in ['「', '『', '“', '‘', '（', '〔', '【', '《', '〈'] {
            assert!(
                crate::wrap::forbidden_at_row_end(c),
                "{c} may not end a line (clreq §6.1.1)"
            );
        }
        // …and a 漢字 is free at either end, which is the whole point.
        assert!(!crate::wrap::forbidden_at_row_start('雪'));
        assert!(!crate::wrap::forbidden_at_row_end('雪'));

        // 分離禁止: `——` and `……` are one mark of two squares.
        let text = "一二三四五六七八九十甲——乙丙";
        for len in [11usize, 12] {
            let grid = Grid { zong_len: len, ..G };
            let slots = line_slots_in(text, grid, &[]);
            let chars: Vec<char> = text.chars().collect();
            let groups = crate::ruby::groups(&chars, grid.ruby);
            let breaks = zong_breaks(&chars, &slots, len, &groups, &[], false);
            for &at in &breaks {
                if let Some(slot) = slots.get(at) {
                    let head = slot.start;
                    assert!(
                        !(chars.get(head) == Some(&'—') && chars.get(head + 1) == Some(&'—'))
                            || head == 0,
                        "a 縱 opens with half a 破折號 at {head}, zong_len {len}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_rows_of_a_line_tile_it_exactly_and_in_order() {
        const ATOMS: &[&str] = &[
            "文",
            "。",
            "、",
            "「",
            "」",
            "（",
            "）",
            "**",
            "*",
            "<ruby>永<rt>えい</rt></ruby>",
            // An empty base: not a thing anybody writes, and the shape that
            // made the rows overlap.
            "<ruby><rt>えい</rt></ruby>",
        ];
        let grids = [
            G,
            Grid { hanging: true, ..G },
            RUBY,
            Grid {
                hanging: true,
                ..RUBY
            },
            Grid {
                hanging: true,
                tatechuyoko: TATECHUYOKO_CLASSIC,
                indent: 2,
                ..RUBY
            },
            Grid {
                hanging: true,
                tatechuyoko: TATECHUYOKO_MAX,
                indent: 2,
                ..RUBY
            },
        ];
        let mut lines: Vec<String> = vec![String::new()];
        // Four atoms deep: the families that break need a bracket, a run of
        // markup, a mark and *another* run of markup — `「**。**` is the
        // shortest of them — and at four this is a second of testing.
        for _ in 0..4 {
            let mut next = Vec::new();
            for line in &lines {
                for atom in ATOMS {
                    next.push(format!("{line}{atom}"));
                }
            }
            lines.extend(next);
        }
        let mut broken: Vec<String> = Vec::new();
        for line in &lines {
            if line.is_empty() {
                continue;
            }
            let markup = crate::markdown::hidden(&crate::markdown::spans(line), None);
            for hidden in [Vec::new(), markup] {
                for grid in grids {
                    let slots = line_slots_in(line, grid, &hidden);
                    if !slots.windows(2).all(|w| w[0].start <= w[1].start) {
                        broken.push(format!(
                            "{line:?} hanging={} wysiwyg={}: out of order {:?}",
                            grid.hanging,
                            !hidden.is_empty(),
                            slots.iter().map(|s| (s.start, s.end)).collect::<Vec<_>>()
                        ));
                        continue;
                    }
                    for at in 0..line.chars().count() {
                        let holding = slots.iter().filter(|s| at >= s.start && at < s.end).count();
                        if holding != 1 {
                            broken.push(format!(
                                "{line:?} hanging={} wysiwyg={}: char {at} is in {holding} rows {:?}",
                                grid.hanging,
                                !hidden.is_empty(),
                                slots.iter().map(|s| (s.start, s.end)).collect::<Vec<_>>()
                            ));
                            break;
                        }
                    }
                }
            }
        }
        assert!(
            broken.is_empty(),
            "{} of {} lines:\n{}",
            broken.len(),
            lines.len(),
            broken
                .iter()
                .take(8)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n")
        );
    }

    /// The markup inside a ruby base comes off the page like any other.
    ///
    /// `push_ruby` was the one function never handed `hidden`: it laid the base
    /// out from the raw characters, so 縱書 drew the `**` that 橫排 hid — the
    /// same divergence the page-as-data refactor closed everywhere else.
    #[test]
    fn markup_inside_a_ruby_base_comes_off_the_page() {
        let line = "<ruby>**永和**<rt>えいわ</rt></ruby>九年。";
        let hidden = crate::markdown::hidden(&crate::markdown::spans(line), None);
        let drawn: String = line_slots_in(line, RUBY, &hidden)
            .iter()
            .map(|s| s.text.as_str())
            .collect();
        // 。 is drawn in its vertical form; the asterisks are drawn not at all.
        assert_eq!(drawn, "永和九年︒", "the asterisks are markup");
    }

    #[test]
    fn markup_at_the_end_of_a_line_joins_the_slot_before_it() {
        let hidden = |line: &str| crate::markdown::hidden(&crate::markdown::spans(line), None);
        let slots = line_slots_in("那年**冬**", G, &hidden("那年**冬**"));
        let texts: Vec<&str> = slots.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["那", "年", "冬"]);
        // The last slot reaches the end of the line, so the caret past it sits
        // past the whole thing rather than between two asterisks.
        assert_eq!(slots.last().unwrap().end, 7);
    }

    #[test]
    fn a_bracket_waiting_for_a_ruby_group_hangs_on_its_base() {
        // The bracket introduces the character the group annotates, and that
        // character is inside the group. Losing the wait at the group's edge
        // left the bracket as a row of its own — the square hanging exists to
        // save.
        let grid = Grid::plain(8, Dialects::only(crate::ruby::Dialect::Html)).with_hanging(true);
        let slots = line_slots_in("曰「<ruby>漢<rt>hàn</rt></ruby>字", grid, &[]);
        let texts: Vec<&str> = slots.iter().map(|s| s.text.as_str()).collect();
        let marks: Vec<Option<char>> = slots.iter().map(|s| s.mark).collect();
        // Three rows of reading above, then 漢 carrying the bracket, then 字.
        assert_eq!(texts, ["曰", "", "", "", "漢", "字"]);
        assert_eq!(marks[4], Some('｢'), "「 hangs on the base it introduces");
        assert!(marks[1..4].iter().all(Option::is_none));
        assert!(
            !texts[1..4].iter().any(|t| !t.is_empty()),
            "and it costs no text row"
        );
    }

    #[test]
    fn marks_hang_in_their_narrow_forms() {
        // The margin is one cell. A full-width mark in it spills onto the 縱 to
        // the right; a narrow one is what the margin was sized for.
        let grid = Grid::plain(8, Dialects::NONE).with_hanging(true);
        let slots = line_slots_in("春。夏、秋「冬」", grid, &[]);
        let marks: Vec<Option<char>> = slots.iter().map(|s| s.mark).collect();
        // 秋 carries nothing: the 「 after it waits for 冬, which it introduces.
        // Warning: The closing 」 finds 冬's margin already taken, and **keeps a
        // square of its own** rather than a margin row with a blank square
        // beside it (#231) — a row is a row either way, and one of the two
        // leaves a hole in the column.
        assert_eq!(marks, [Some('｡'), Some('､'), None, Some('｢'), None]);
        assert_eq!(
            slots[4].text, "﹂",
            "the bracket is in the square, not the margin"
        );
        for mark in marks.into_iter().flatten() {
            assert_eq!(yumete_cjk::char_width(mark), 1, "{mark} must be one cell");
        }

        // A mark with no narrow form keeps its square rather than making the
        // margin two cells wide for every 縱 on the page.
        let slots = line_slots_in("讀《詩》", grid, &[]);
        let texts: Vec<&str> = slots.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["讀", "︽", "詩", "︾"]);
        assert!(slots.iter().all(|s| s.mark.is_none()));
    }

    #[test]
    fn two_marks_running_share_a_square_instead_of_hanging() {
        // JLREQ §3.1.4① and clreq §6.3.2.2: a 句點 followed by a closing
        // bracket is set solid, and since each is a half-em glyph the pair
        // fills exactly one em — one terminal square, one cell each. clreq
        // §6.1.3 says it from the other side: 連續標點不作懸掛.
        //
        // Before this, the second mark took a margin row of its own and the
        // text square beside it was left empty — a hole in the middle of the
        // column, at the end of almost every line of Chinese dialogue.
        let slots = line_slots_in("春。」", G.with_hanging(true), &[]);
        assert_eq!(slots.len(), 2, "a row for the pair, not one each");
        assert_eq!(slots[0].text, "春");
        assert_eq!(slots[0].mark, None, "the 。 came back out of the margin");
        assert_eq!(slots[1].text, "｡｣", "both marks, one square, one cell each");
        assert_eq!(slots[1].mark, None);
        assert_eq!(yumete_cjk::str_width(&slots[1].text), 2, "a full square");
        // The square covers both characters, so the cursor crosses it in one
        // step and 、`d` takes the pair.
        assert_eq!(slots[1].start + 2, slots[1].end);

        // One mark still hangs — that is where the space is actually saved.
        let slots = line_slots_in("春。夏", G.with_hanging(true), &[]);
        assert_eq!(slots[0].mark, Some('｡'));

        // …and a closing bracket after a base that is carrying its own opener
        // is not a cluster: 「 belongs *before* 冬, and pulling it out would
        // put it after the character it opens.
        let slots = line_slots_in("秋「冬」", G.with_hanging(true), &[]);
        let marks: Vec<Option<char>> = slots.iter().map(|s| s.mark).collect();
        // …and the closing bracket keeps a square rather than a hole (#231).
        assert_eq!(marks, [None, Some('｢'), None]);
        assert_eq!(slots[1].text, "冬");
        assert_eq!(slots[2].text, "﹂");
    }

    /// **A mark that cannot hang keeps its own square, never an empty one**
    /// — Feature #231.
    ///
    /// The hole this closes is not rare. A base already carrying an opener has
    /// no margin left to give, so every mark after it would take a margin row
    /// with the text square beside it **blank**: 秋「冬」」 makes two of those
    /// and 春（。）」 makes four. A row is a row either way — the margin
    /// is beside the square, not instead of it — so putting the glyph in the
    /// square costs nothing and leaves nothing blank.
    #[test]
    fn a_mark_that_cannot_hang_takes_a_square_rather_than_leaving_a_hole() {
        for line in [
            "秋「冬」」",
            "春（。）」",
            "「春」。」",
            "（（春",
            "春。」」」",
            "春？」」",
        ] {
            let slots = line_slots_in(line, G.with_hanging(true), &[]);
            assert!(
                slots.iter().all(|s| !s.text.is_empty()),
                "{line}: a blank square in the column: {slots:?}"
            );
        }
        // What each of them actually comes to, so a change here has to be
        // meant rather than merely allowed.
        let shape = |line: &str| -> Vec<(String, Option<char>)> {
            line_slots_in(line, G.with_hanging(true), &[])
                .iter()
                .map(|s| (s.text.clone(), s.mark))
                .collect()
        };
        assert_eq!(
            shape("秋「冬」」"),
            vec![
                ("秋".to_string(), None),
                ("冬".to_string(), Some('｢')),
                ("﹂".to_string(), Some('｣')),
            ]
        );
        // Warning: An opener that never reached a base is still a mark.
        assert_eq!(
            shape("（（春"),
            vec![("︵".to_string(), None), ("春".to_string(), Some('('))]
        );
    }

    /// **Only 。 and 、 squeeze; ？ ！ ， do not** — Feature #230.
    ///
    /// clreq §6.3.2 separates the 問號/嘆號 from the 句號 group, and the
    /// reason carries straight into a terminal: 。 and 、 are half-em glyphs
    /// whose right half is blank, and Unicode gives them a **true** narrow
    /// form (`｡` `､`). ？ and ！ and ， fill their em, and the only narrow
    /// twin they have is the **ASCII** mark — so squeezing them wrote `?」`
    /// and `,」` into a manuscript set in Chinese.
    #[test]
    fn only_the_marks_with_a_true_narrow_form_share_a_square() {
        for (line, want) in [("春。」", vec!["春", "｡｣"]), ("春、」", vec!["春", "､｣"])]
        {
            let slots = line_slots_in(line, G.with_hanging(true), &[]);
            let bodies: Vec<&str> = slots.iter().map(|s| s.text.as_str()).collect();
            assert_eq!(bodies, want, "{line}");
        }
        // The other three: neither mark hangs, each takes a square, and the
        // glyphs are the **vertical** forms — not an ASCII twin in sight.
        for (line, second) in [("春？」", '︖'), ("春！」", '︕'), ("春，」", '︐')] {
            let slots = line_slots_in(line, G.with_hanging(true), &[]);
            assert_eq!(slots.len(), 3, "{line}: a square each");
            assert_eq!(slots[0].text, "春");
            assert_eq!(
                slots[0].mark, None,
                "{line}: it came back out of the margin"
            );
            assert_eq!(slots[1].text, second.to_string(), "{line}");
            assert_eq!(slots[2].text, "﹂", "{line}");
            assert!(
                slots.iter().all(|s| s.mark.is_none()),
                "{line}: 連續標點不作懸掛"
            );
            assert!(
                !slots
                    .iter()
                    .any(|s| s.text.chars().any(|c| c.is_ascii_punctuation())),
                "{line}: no ASCII mark in a Chinese manuscript: {slots:?}"
            );
        }
        // Warning: And one of them alone still hangs — that is where the space is
        // saved, and a lone mark in a half-cell margin is what the ASCII twin
        // is *for*.
        let slots = line_slots_in("春？夏", G.with_hanging(true), &[]);
        assert_eq!(slots[0].mark, Some('?'));
    }

    /// The reading gives way upward, leaving the base's own row for a mark.
    #[test]
    fn a_reading_moves_above_its_base_when_marks_hang() {
        let slots = line_slots_in(
            "<ruby>漢<rt>hàn</rt></ruby>。",
            RUBY.with_hanging(true),
            &[],
        );
        let bodies: Vec<&str> = slots.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(bodies, ["", "", "", "漢"], "three rows of space, then 漢");
        assert_eq!(
            slots.iter().map(|s| s.ruby).collect::<Vec<_>>(),
            [Some('h'), Some('à'), Some('n'), None],
            "the reading is wholly above"
        );
        assert_eq!(slots[3].mark, Some('｡'), "and the mark has the base's row");
    }

    #[test]
    fn the_blank_line_an_indent_replaces_is_not_a_zong() {
        // 縱書 pays more for it than 橫排 does: a blank line is a whole empty
        // column down the page, in the one layout where columns are the page.
        let rope = Rope::from_str("第一段\n\n第二段\n\n\n第三段\n");
        let plain = Grid { indent: 2, ..G };
        // **The page decides, and it decides once** — this is the editor's own
        // rule (`Editor::line_is_folded`), which the horizontal page asks too.
        // The 縱書 side keeps no second copy of it.
        let folds = |line: usize| line == 1;
        let folded_grid = plain.with_folds(&folds);
        assert!(!folded(&rope, 1, plain), "…unless the page says to fold");
        assert!(
            folded(&rope, 1, folded_grid),
            "the one between two paragraphs"
        );
        assert!(
            !folded(&rope, 3, folded_grid),
            "two blanks are a scene break"
        );
        assert!(!folded(&rope, 4, folded_grid));
        // …and the page skips it: the 縱 run 0, 2, … with no column for line
        // 1, while the scene break keeps both of its.
        let page = zongs_from(&rope, Anchor::default(), folded_grid, 8);
        let lines: Vec<usize> = page.iter().map(|z| z.line).collect();
        assert!(!lines.contains(&1), "{lines:?}");
        assert_eq!(lines, [0, 2, 3, 4, 5, 6], "{page:?}");
    }

    #[test]
    fn a_variation_sequence_fills_one_slot() {
        let r = rope("葛\u{E0100}城");
        let zongs = layout(&r, G);
        assert_eq!(zongs[0].slots, 2);
        assert_eq!(position(&r, 2, G).slot, 1);
    }
    /// Feature #210: text on the page the file has no bytes for.
    ///
    /// Down the column it takes rows of its own — a candidate is as much on
    /// the page as anything else — while standing for no characters, so the
    /// cursor steps past it exactly as it steps past the indent's padding.
    #[test]
    fn drawn_text_stands_in_rows_of_its_own() {
        let r = rope("春夏秋冬\n");
        let runs = |_: usize| vec![crate::drawn::Run::new(2, "候", crate::drawn::Ink::Typed)];
        let grid = G.with_drawn(&runs);
        let slots = line_grid_in(&r, 0, grid, &[]);
        assert_eq!(slots.len(), 5, "four 字 and the candidate");
        assert_eq!(slots[2].text, "候");
        assert!(slots[2].is_drawn());
        assert_eq!((slots[2].start, slots[2].end), (2, 2), "stands for no char");
        // …and nothing else on the 縱 is drawn, least of all the character it
        // stands before.
        assert_eq!(slots[3].text, "秋");
        assert!(!slots[3].is_drawn());
    }

    #[test]
    fn a_multi_character_run_takes_a_row_each() {
        let r = rope("春夏\n");
        let runs = |_: usize| vec![crate::drawn::Run::new(1, "候補", crate::drawn::Ink::Typed)];
        let slots = line_grid_in(&r, 0, G.with_drawn(&runs), &[]);
        let drawn: Vec<&str> = slots.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(drawn, vec!["春", "候", "補", "夏"]);
    }

    #[test]
    fn the_cursor_steps_past_a_drawn_row() {
        // The candidate is drawn between 夏 and 秋, so 秋 is one row further
        // down the column — but the cursor on it is still on 秋.
        let r = rope("春夏秋冬\n");
        let runs = |_: usize| vec![crate::drawn::Run::new(2, "候", crate::drawn::Ink::Typed)];
        let grid = G.with_drawn(&runs);
        assert_eq!(position(&r, 1, grid).slot, 1, "夏, before the candidate");
        assert_eq!(position(&r, 2, grid).slot, 3, "秋, one row past it");
        assert_eq!(char_at(&r, 0, 0, 3, grid), 2, "and that row is 秋's");
    }

    #[test]
    fn a_candidate_at_the_head_of_a_paragraph_stands_after_the_indent() {
        // 首行縮進 is two empty squares, and a candidate typed at the head of
        // the paragraph belongs after them: the indent is the shape of the
        // paragraph, not something the candidate was typed in front of.
        let r = rope("春夏\n");
        let runs = |_: usize| vec![crate::drawn::Run::new(0, "候", crate::drawn::Ink::Typed)];
        let grid = Grid {
            indent: 2,
            ..G.with_drawn(&runs)
        };
        let slots = line_grid_in(&r, 0, grid, &[]);
        let drawn: Vec<&str> = slots.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(drawn, vec!["", "", "候", "春", "夏"]);
        assert!(!slots[1].is_drawn(), "padding draws nothing, so it is not");
    }

    #[test]
    fn a_line_is_laid_out_again_when_only_the_candidate_changed() {
        // The layout memo is keyed on the buffer's revision, and a candidate
        // moves while the buffer does not move at all. Keyed without it, the
        // 縱 would keep being drawn with the candidate before last.
        let r = rope("春夏\n");
        let stamped = Grid { stamp: 7, ..G };
        let one = |_: usize| vec![crate::drawn::Run::new(1, "候", crate::drawn::Ink::Typed)];
        let two = |_: usize| vec![crate::drawn::Run::new(1, "補", crate::drawn::Ink::Typed)];
        let drawn = |grid: Grid| -> Vec<String> {
            line_grid_in(&r, 0, grid, &[])
                .iter()
                .map(|s| s.text.clone())
                .collect()
        };
        assert_eq!(drawn(stamped.with_drawn(&one)), ["春", "候", "夏"]);
        assert_eq!(drawn(stamped.with_drawn(&two)), ["春", "補", "夏"]);
    }
}

#[cfg(test)]
mod forms_tests {
    use super::*;

    /// **The `:render` level decides the vertical forms**: off draws the file's own marks, basic the CJK forms, and
    /// full the curly quotes as corner brackets too.
    #[test]
    fn the_render_level_decides_the_vertical_forms() {
        let texts = |forms: Forms| -> Vec<String> {
            line_slots_in(
                "他说：“走。”",
                Grid::plain(20, Dialects::NONE).with_forms(forms),
                &[],
            )
            .into_iter()
            .map(|s| s.text)
            .collect()
        };
        assert_eq!(
            texts(Forms::Source),
            ["他", "说", "：", "“", "走", "。", "”"]
        );
        assert_eq!(
            texts(Forms::Marks),
            ["他", "说", "︓", "“", "走", "︒", "”"]
        );
        assert_eq!(
            texts(Forms::Quotes),
            ["他", "说", "︓", "﹃", "走", "︒", "﹄"]
        );
    }
}

#[cfg(test)]
mod turned_tables {
    use super::tests::{G, PACKED, PACKED_LONG, RUBY};
    use super::*;
    use crate::drawn::{Ink, Run};
    use crate::mdtable::Align;
    use std::rc::Rc;

    /// One table's bands, handed to every row that asks.
    struct Measured(Rc<TableBands>);

    impl Bands for Measured {
        fn bands(&self, _line: usize, _room: usize) -> Option<Rc<TableBands>> {
            Some(self.0.clone())
        }
    }

    fn is_row(rope: &Rope, line: usize) -> bool {
        crate::mdtable::is_row(&line_text(rope, line))
    }

    /// Lay `text` out as a turned table at `room` slots, every row of it
    /// measured as one table with these column `aligns`, and hand the grid to
    /// `f`. The source is written without cushions: nothing is hidden unless
    /// `base` says so.
    fn with_table<T>(
        text: &str,
        base: Grid,
        room: usize,
        aligns: &[Align],
        f: impl FnOnce(&Rope, Grid) -> T,
    ) -> T {
        let rope = Rope::from_str(text);
        let rows = |line: usize| is_row(&rope, line);
        let bands = table_bands(
            &rope,
            (0..rope.len_lines()).filter(|&l| is_row(&rope, l)),
            base,
            room,
            aligns,
        );
        let measured = Measured(Rc::new(bands));
        let grid = base
            .with_zong_len(room)
            .with_turned_tables(&rows)
            .with_bands(&measured);
        f(&rope, grid)
    }

    /// Each row's 縱, each written as its slots: a wall `|`, blank padding
    /// `·`, everything else as drawn.
    fn picture(text: &str, base: Grid, room: usize, aligns: &[Align]) -> Vec<Vec<String>> {
        with_table(text, base, room, aligns, |rope, grid| {
            (0..rope.len_lines())
                .filter(|&line| is_row(rope, line))
                .map(|line| {
                    let count = zong_count_in_line(rope, line, grid);
                    zongs_from(
                        rope,
                        Anchor {
                            line,
                            index_in_line: 0,
                        },
                        grid,
                        count,
                    )
                    .iter()
                    .map(|z| {
                        zong_slots(rope, z, grid)
                            .iter()
                            .map(|s| match (s.ink, s.text.as_str()) {
                                (Some(Ink::Padding), " ") => "·".to_string(),
                                (_, t) => t.to_string(),
                            })
                            .collect()
                    })
                    .collect()
                })
                .collect()
        })
    }

    /// Where the walls stand in every 縱 of every row.
    fn walls(picture: &[Vec<String>]) -> Vec<Vec<usize>> {
        picture
            .iter()
            .flatten()
            .map(|z| {
                z.chars()
                    .enumerate()
                    .filter(|&(_, c)| c == '|')
                    .map(|(i, _)| i)
                    .collect()
            })
            .collect()
    }

    /// **A row that fits is one 縱**, each band filled out to the depth of
    /// the fullest cell in that column, the rule row with its own dash.
    #[test]
    fn a_row_that_fits_is_one_zong_padded_to_its_bands() {
        let table = "|甲|乙乙乙|\n|-|-|\n|一二三|四|\n";
        assert_eq!(
            picture(table, G, 32, &[]),
            [
                vec!["|甲··|乙乙乙|"],
                vec!["|---|---|"],
                vec!["|一二三|四··|"]
            ]
        );
    }

    /// **A long cell wraps inside its band**, and its row takes as many 縱
    /// as its band has pieces. Every one of them carries every wall at the
    /// same depth, so the walls of the whole table line up and no 縱 is
    /// deeper than the room.
    #[test]
    fn a_long_cell_wraps_inside_its_band() {
        let table = "|年|事|\n|-|-|\n|一九一一|辛亥革命爆發於武昌|\n";
        let page = picture(table, G, 10, &[]);
        assert_eq!(
            page,
            [
                vec!["|年···|事··|"],
                vec!["|----|---|"],
                vec!["|一九一一|辛亥革|", "|····|命爆發|", "|····|於武昌|"],
            ]
        );
        let walls = walls(&page);
        assert!(walls.iter().all(|w| *w == walls[0]), "{walls:?}");
        assert!(page.iter().flatten().all(|z| z.chars().count() <= 10));
    }

    /// Two long bands share the room in proportion and wrap into different
    /// numbers of pieces; a band with nothing left for a 縱 is blank there.
    #[test]
    fn bands_wrap_into_as_many_pieces_as_each_needs() {
        let page = picture("|甲乙丙丁戊己庚|子丑寅卯辰巳午未申酉|\n", G, 12, &[]);
        assert_eq!(
            page,
            [vec![
                "|甲乙丙|子丑寅卯辰巳|",
                "|丁戊己|午未申酉··|",
                "|庚··|······|"
            ]]
        );
    }

    /// **A column's alignment holds inside a band that wraps**: each piece
    /// is set at the band's head, middle or foot, so a right-aligned column's
    /// short last piece sits at the foot and an empty one is all padding.
    #[test]
    fn a_wrapped_band_keeps_its_column_s_alignment() {
        let table = "|年|事|\n|-|-|\n|一九一一|辛亥革命爆發於武|\n|甲|乙|\n";
        let page = picture(table, G, 10, &[Align::Right, Align::Center]);
        assert_eq!(
            page,
            [
                vec!["|···年|·事·|"],
                vec!["|----|---|"],
                vec!["|一九一一|辛亥革|", "|····|命爆發|", "|····|於武·|"],
                vec!["|···甲|·乙·|"],
            ]
        );
        let page = picture(table, G, 10, &[Align::Right, Align::Right]);
        assert_eq!(page[2][2], "|····|·於武|");
    }

    /// **A band is counted as the page lays it**: a hung 句讀 shares its
    /// character's slot, so a cell of four 字 and two marks is four deep.
    #[test]
    fn hung_marks_do_not_deepen_a_band() {
        let rope = Rope::from_str("|春|花開，鳥鳴。|\n");
        assert_eq!(row_bands(&rope, 0, G.with_hanging(true)).0, [0, 1, 4, 0]);
        assert_eq!(row_bands(&rope, 0, G).0, [0, 1, 6, 0]);
        let page = picture(
            "|春|花開，鳥鳴。|\n|夏|蟬|\n",
            G.with_hanging(true),
            32,
            &[],
        );
        assert_eq!(page, [vec!["|春|花開鳥鳴|"], vec!["|夏|蟬···|"]]);
    }

    /// …and so is a 緃中横 group: one slot when it is packed, a slot each
    /// when it is too long to be.
    #[test]
    fn a_packed_number_is_one_slot_of_its_band() {
        let rope = Rope::from_str("|1911|辛亥|\n");
        assert_eq!(row_bands(&rope, 0, PACKED_LONG).0, [0, 1, 2, 0]);
        assert_eq!(row_bands(&rope, 0, PACKED).0, [0, 4, 2, 0]);
    }

    /// A drawn footnote mark takes the slots it is drawn in and is never
    /// parted from its character; what the writer is typing and what a diff
    /// marks are not the table's and do not count.
    #[test]
    fn a_footnote_mark_counts_and_a_candidate_does_not() {
        let rope = Rope::from_str("|春|夏|\n");
        let runs = |_: usize| {
            vec![
                Run::new(1, "候", Ink::Typed),
                Run::new(3, "⁽¹⁾", Ink::Footnote),
                Run::new(4, "␊", Ink::DiffBreak),
            ]
        };
        assert_eq!(
            row_bands(&rope, 0, G.with_drawn(&runs)),
            (vec![0, 1, 4, 0], vec![0, 1, 4, 0])
        );
    }

    /// **What the writer is typing never deepens a band, and never makes a
    /// piece longer than one**: it takes a slot of its own, beside the
    /// character it stands before rather than with it, so a squeezed band
    /// still holds every one of its 縱 to its depth and the walls stay put.
    #[test]
    fn a_candidate_in_a_squeezed_band_keeps_the_walls_where_they_are() {
        let table = "|年|事|\n|-|-|\n|一九一一|辛亥革命爆發於武昌|\n";
        let typed = |line: usize| match line {
            2 => vec![
                Run::new(7, "候補", Ink::Typed),
                Run::new(10, "⁽¹⁾", Ink::Footnote),
            ],
            _ => Vec::new(),
        };
        let mark = |line: usize| match line {
            2 => vec![Run::new(10, "⁽¹⁾", Ink::Footnote)],
            _ => Vec::new(),
        };
        let without = picture(table, G.with_drawn(&mark), 12, &[]);
        let with = picture(table, G.with_drawn(&typed), 12, &[]);
        let room = |page: &[Vec<String>]| page.iter().flatten().all(|z| z.chars().count() <= 12);
        assert!(room(&with), "{with:?}");
        let walls = walls(&with);
        assert!(walls.iter().all(|w| *w == walls[0]), "{with:?}");
        assert_eq!(
            walls[0],
            self::walls(&without)[0],
            "the candidate moved no wall"
        );
    }

    /// The bands' depths, as the room is shared out.
    #[test]
    fn short_bands_keep_their_depth_and_long_ones_share_the_rest() {
        let ones = [0, 1, 1, 0];
        assert_eq!(band_depths(&[0, 4, 3, 0], &ones, 20), [0, 4, 3, 0]);
        assert_eq!(
            band_depths(&[0, 4, 3, 0], &ones, 10),
            [0, 4, 3, 0],
            "walls and all, exactly the room"
        );
        assert_eq!(band_depths(&[0, 4, 9, 0], &ones, 10), [0, 4, 3, 0]);
        assert_eq!(band_depths(&[0, 6, 30, 0], &ones, 20), [0, 6, 11, 0]);
        // In proportion, and what the rounding leaves goes to the band that
        // gave most.
        assert_eq!(band_depths(&[0, 7, 10, 0], &ones, 12), [0, 3, 6, 0]);
        // Still too long: every band gives way toward one slot, and below
        // that the row runs long.
        assert_eq!(
            band_depths(&[0, 20, 3, 3, 3, 0], &[0, 1, 1, 1, 1, 0], 13),
            [0, 2, 2, 2, 2, 0]
        );
        assert_eq!(
            band_depths(&[0, 5, 5, 5, 0], &[0, 1, 1, 1, 0], 6),
            [0, 1, 1, 1, 0]
        );
    }

    /// No band gives way below the longest run it cannot part.
    #[test]
    fn a_band_keeps_room_for_its_longest_run() {
        assert_eq!(band_depths(&[0, 6, 6, 0], &[0, 1, 4, 0], 10), [0, 3, 4, 0]);
        assert_eq!(
            band_depths(&[0, 6, 6, 0], &[0, 1, 4, 0], 6),
            [0, 1, 4, 0],
            "and runs long when even that does not fit"
        );
    }

    /// The promise, over many shapes: never deeper than wanted nor shallower
    /// than its longest run, an empty band stays empty, and the table fits
    /// its 縱 whenever its least does.
    #[test]
    fn the_bands_fit_the_room_whenever_they_can() {
        let mut seed = 7u64;
        let mut next = |most: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((seed >> 33) % most) as usize
        };
        for _ in 0..2000 {
            let n = 1 + next(6);
            let natural: Vec<usize> = (0..n + 2)
                .map(|i| if i == 0 || i == n + 1 { 0 } else { next(40) })
                .collect();
            let least: Vec<usize> = natural
                .iter()
                .map(|&w| if w == 0 { 0 } else { 1 + next(w as u64) })
                .collect();
            let room = next(60);
            let depths = band_depths(&natural, &least, room);
            assert_eq!(depths.len(), natural.len());
            for ((d, n), l) in depths.iter().zip(&natural).zip(&least) {
                assert!(d <= n && d >= l, "{natural:?} {least:?} {room}: {depths:?}");
            }
            let walls = natural.len() - 1;
            if least.iter().sum::<usize>() + walls <= room {
                assert!(
                    depths.iter().sum::<usize>() + walls <= room,
                    "{natural:?} {least:?} {room}: {depths:?}"
                );
            }
        }
    }

    /// **The cursor can neither get lost in a wrapped row nor stall in it.**
    ///
    /// Every character is found in a 縱 that holds it, inside that 縱's range;
    /// every 縱 holds a character; every row of every 縱 a motion can ask for
    /// lands in that same 縱 — padding and wall copies included — and
    /// `next_zong`/`prev_zong` walk the row's 縱 one by one, whatever slot
    /// they aim for.
    fn walkable(text: &str, base: Grid, room: usize) {
        with_table(text, base, room, &[], |rope, grid| {
            let mut every = Vec::new();
            for line in 0..rope.len_lines() {
                let start = rope.line_to_char(line);
                let count = zong_count_in_line(rope, line, grid);
                let zongs = zongs_from(
                    rope,
                    Anchor {
                        line,
                        index_in_line: 0,
                    },
                    grid,
                    count,
                );
                for col in 0..line_text(rope, line).chars().count() {
                    let p = position(rope, start + col, grid);
                    assert_eq!(p.line, line);
                    let z = zongs[p.index_in_line];
                    let row = &zong_slots(rope, &z, grid)[p.slot];
                    assert!(
                        !row.is_drawn() && row.start <= col && col < row.end,
                        "{text:?} line {line} col {col}: {row:?}"
                    );
                    assert!(
                        z.start <= start + col && start + col < z.end,
                        "{text:?} line {line} col {col}: {z:?}"
                    );
                }
                for (j, z) in zongs.iter().enumerate() {
                    every.push((line, j));
                    if line + 1 < rope.len_lines() {
                        assert!(
                            z.start < z.end,
                            "{text:?} line {line} 縱 {j} holds no character"
                        );
                    }
                    assert_eq!(
                        position(rope, z.start, grid).index_in_line,
                        j,
                        "{text:?} line {line}: {z:?}"
                    );
                    for slot in 0..=z.slots {
                        let at = at_slot(
                            rope,
                            Anchor {
                                line,
                                index_in_line: j,
                            },
                            slot,
                            grid,
                        );
                        assert_eq!(
                            position(rope, at, grid).index_in_line,
                            j,
                            "{text:?} line {line} 縱 {j} slot {slot}"
                        );
                    }
                }
            }
            for goal in [0, 2, 5, 9] {
                let mut at = 0;
                let mut walked = vec![(0, 0)];
                loop {
                    let next = next_zong(rope, at, grid, goal);
                    if next == at {
                        break;
                    }
                    at = next;
                    let p = position(rope, at, grid);
                    walked.push((p.line, p.index_in_line));
                }
                assert_eq!(walked, every, "{text:?} onward, aiming at slot {goal}");
                let mut back = vec![*walked.last().unwrap()];
                loop {
                    let next = prev_zong(rope, at, grid, goal);
                    if next == at {
                        break;
                    }
                    at = next;
                    let p = position(rope, at, grid);
                    back.push((p.line, p.index_in_line));
                }
                back.reverse();
                assert_eq!(back, every, "{text:?} back, aiming at slot {goal}");
            }
        });
    }

    #[test]
    fn the_cursor_finds_every_character_and_never_stalls() {
        walkable("|年|事|\n|-|-|\n|一九一一|辛亥革命爆發於武昌|\n|一九一二|民國|\n|甲乙丙丁戊己庚|子丑寅卯辰巳午未申酉|\n", G, 10);
        // The end-of-line caret sits on the spare row past the closing wall,
        // in the row's first 縱.
        with_table(
            "|一九一一|辛亥革命爆發於武昌|\n",
            G,
            8,
            &[],
            |rope, grid| {
                let end = position(rope, line_text(rope, 0).chars().count(), grid);
                let first = zongs_from(
                    rope,
                    Anchor {
                        line: 0,
                        index_in_line: 0,
                    },
                    grid,
                    1,
                )[0];
                assert_eq!((end.index_in_line, end.slot), (0, first.slots));
            },
        );
    }

    /// **Nothing that stands for no character is parted from one**, so no 縱
    /// of a wrapped row is drawn slots alone: the space a tab opens, a drawn
    /// footnote mark and a reading's padding rows each stay with their
    /// character, and every 縱 still has somewhere for the caret to stand.
    #[test]
    fn a_tab_a_footnote_mark_and_a_reading_stay_with_their_characters() {
        let tabs = |_: usize| vec![Run::new(8, "   ", Ink::Tab), Run::new(9, "   ", Ink::Tab)];
        walkable(
            "|甲|乙|丙|丁|\n|-|-|-|-|\n|天|洪|辰|暑\t\t往|\n",
            G.with_drawn(&tabs),
            12,
        );
        let hidden = |line: usize| match line {
            2 => vec![(11, 15)],
            _ => Vec::new(),
        };
        let mark = |line: usize| match line {
            2 => vec![Run::new(11, "⁽¹⁾", Ink::Footnote)],
            _ => Vec::new(),
        };
        walkable(
            "|甲|乙|丙|丁|\n|-|-|-|-|\n|天|洪|辰|暑往秋冬[^1]|\n",
            G.with_hidden(&hidden).with_drawn(&mark),
            12,
        );
        walkable(
            "|年|事|\n|-|-|\n|甲|說<ruby>漢<rt>ㄏㄢˋ</rt></ruby>字的讀音|\n",
            RUBY,
            9,
        );
    }

    /// **A page's span names its 縱**: cut a run of 縱 anywhere — inside a
    /// wrapped row too, whose first 縱 spans the whole row — and the span of
    /// the cut reads back as exactly those 縱, and the characters they draw
    /// are those of their own slots and no others.
    #[test]
    fn a_page_cut_inside_a_wrapped_row_reads_back_as_itself() {
        let table = "前言。\n|年|事|\n|-|-|\n|甲|子丑寅卯辰巳午未申酉戌亥天地玄黃宇宙洪荒|\n|乙|短|\n後記。\n";
        with_table(table, G, 8, &[], |rope, grid| {
            let all = zongs_from(rope, Anchor::default(), grid, 64);
            assert!(all.iter().filter(|z| z.line == 3).count() >= 4, "{all:?}");
            for from in 0..all.len() {
                for to in from + 1..=all.len() {
                    let page = &all[from..to];
                    let span = span_of(page).unwrap();
                    assert_eq!(page_of(rope, span, grid, 64), page, "{from}..{to}");
                    let drawn = chars_drawn(rope, page, grid);
                    for z in page {
                        for s in zong_slots(rope, z, grid).iter().filter(|s| holds_text(s)) {
                            let at = rope.line_to_char(z.line) + s.start;
                            assert!(
                                drawn.iter().any(|&(a, b)| a <= at && at < b),
                                "{from}..{to}: {at} is drawn"
                            );
                        }
                    }
                    let off: Vec<&Zong> = all.iter().filter(|z| !page.contains(z)).collect();
                    for z in off {
                        for s in zong_slots(rope, z, grid).iter().filter(|s| holds_text(s)) {
                            let at = rope.line_to_char(z.line) + s.start;
                            assert!(
                                !drawn.iter().any(|&(a, b)| a <= at && at < b),
                                "{from}..{to}: {at} is not drawn"
                            );
                        }
                    }
                }
            }
        });
    }

    /// A click on padding or a wall copy lands where a motion to that row
    /// would — a character of the same 縱, in the same band when it has one.
    #[test]
    fn a_click_on_padding_lands_in_the_same_band() {
        let table = "|年|事|\n|-|-|\n|一九一一|辛亥革命爆發於武昌|\n";
        with_table(table, G, 10, &[], |rope, grid| {
            let row = zongs_from(
                rope,
                Anchor {
                    line: 2,
                    index_in_line: 1,
                },
                grid,
                1,
            )[0];
            let start = rope.line_to_char(2);
            let line: Vec<char> = line_text(rope, 2).chars().collect();
            let hit = |slot: usize| line[char_in(rope, &row, slot, grid) - start];
            // `|····|命爆發|`: the year band holds nothing in this 縱, so its
            // padding (slot 2) and the wall copy (slot 5) go to the nearest
            // character, 命 below them.
            assert_eq!([hit(2), hit(5), hit(6), hit(8)], ['命', '命', '命', '發']);
        });
    }
}
