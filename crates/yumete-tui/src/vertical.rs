//! Vertical-layout rendering — Feature #61.
//!
//! The terminal grid turns out to suit vertical CJK typesetting almost exactly.
//! A cell is about 1:2, so a full-width character — two cells wide, one row
//! tall — is square; stack those downward and you have a 縱, put the next 縱 to
//! its *left*, and the page reads the way a novel does.
//!
//! What the terminal will not do for you is the punctuation. It applies no
//! OpenType `vert` feature, so `。` and `「` are substituted by codepoint on the
//! way to the screen (see [`yumete_cjk::vertical_form`]); the buffer keeps the
//! ordinary characters. Nor will it rotate Latin text: a Latin run stacks letter
//! by letter, which is legible but is the one place where a real typesetter
//! still wins.
//!
//! A **縱** (*zong*) is one such run of text — what a line is in horizontal
//! layout, named separately because "line" and "column" are both ambiguous here.
//! Unlike the horizontal view, this one draws straight into the frame buffer
//! rather than through `Paragraph`: the unit of layout is a slot on a
//! two-dimensional grid, not a line of spans.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::Frame;

use yumete_cjk::{graphemes, str_width, WordMark};
use yumete_config::{Config, LineNumbers};
use yumete_core::zong::{self, Anchor, IndentHint};
use yumete_core::{Editor, Mode, Rope, TextStore};
use yumete_ime::{Candidate, ImeSession};

/// The width of one 縱 in cells. A full-width character is two cells, and the
/// grid is built around that, not around any particular character's width.
const SLOT_WIDTH: u16 = 2;

/// 着重號 — the mark Chinese typesetting puts beside an emphasised character
/// (Feature #236).
///
/// A 漢字 cannot lean and does not want to: the Chinese setting of `<em>` is a
/// dot beside every character of the run, which 縱書 puts in the margin to the
/// right — the column this page already draws readings and hung 句讀 in. Which
/// is why `*字*` **is** the markup for it rather than something new: 着重號 is
/// what emphasis *means* here.
///
/// It sits in the margin the way a hung mark does, and the layout buys that
/// margin for it, the way it buys one for a reading. **How wide is asked, not
/// assumed**: `·` is East-Asian *ambiguous* — one cell in a Latin font, two in
/// a CJK one — so [`Metrics::ruby_cell`] measures it with
/// [`yumete_cjk::char_width`], the same call the readings go through. Reserving
/// one cell for a glyph the terminal draws in two walks the whole row a column
/// left. See [`Margin`].
const EMPHASIS: char = '·';

/// 平仄 in the margin (Feature #247), in the 詞譜's own notation.
///
/// Hollow is 平 and solid is 仄, which is how every 詞譜 in print draws it; the
/// triangles are the same two at a 韻腳 — the last character of a 句, where a
/// rhyme falls. Four glyphs of one width, so a column of them reads as a
/// pattern rather than as a sentence.
const PING: char = '○';
const ZE: char = '●';
const PING_RHYME: char = '△';
const ZE_RHYME: char = '▲';

/// Which of the four a mark is drawn as.
pub(crate) fn meter_glyph(mark: yumete_core::meter::Mark) -> char {
    use yumete_core::meter::Level;
    match (mark.level, mark.rhyme) {
        (Level::Ping, false) => PING,
        (Level::Ze, false) => ZE,
        (Level::Ping, true) => PING_RHYME,
        (Level::Ze, true) => ZE_RHYME,
    }
}

/// What the cell to the right of one 縱 has to hold — which is what decides how
/// far the next 縱 sits from it.
///
/// Both of these are read off the 縱's own text, unlike the gap and the 稿紙
/// rule, which the page has whether or not anything wants them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Margin {
    /// A reading or a hung 句讀 mark: `ruby_width` cells.
    reading: bool,
    /// A 着重號: as many cells as the terminal draws `·` in.
    dot: bool,
    /// A 平仄 mark: as many cells as the terminal draws `○` in.
    ///
    /// Asked of the *page* rather than of the line — `:view-meter` is on or it is
    /// not — so that the 縱 do not change width as a poem scrolls past a line
    /// with no 漢字 on it.
    tone: bool,
    /// `:view-margin always`: the lane is kept whether or not anything is in it.
    forced: bool,
}

/// The screen geometry of a vertically laid-out page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Metrics {
    /// Graphemes per 縱 — the wrap length actually in force, which is the
    /// configured one unless the terminal is too short for it.
    pub zong_len: usize,
    /// Cells from the left edge of one 縱 to the left edge of the next.
    pub pitch: u16,
    /// Rows reserved above the text for paragraph numbers **and the 改動條**.
    pub head_rows: u16,
    /// 改動條佔的那一列：`1` 或 `0`（#55/#298）。
    ///
    /// 它在號碼帶的**最底下**，貼着正文——橫排那一格（行號後面、緊挨正文的那
    /// 一格）轉過九十度就是這裏。
    ///
    /// Warning: **自己一列，不是塗在號碼那幾列的底下。** 塗在號碼底下試過：竪排的
    /// 號碼**坐在正文自己的那兩格上**，底下一上色，灰色的數字就壓在一塊 3:1 的
    /// 綠上，而朱色那一行的號碼乾脆變成朱底朱字。#298 當初說的也正是「號碼帶
    /// **旁邊**的一條橫帶」。一列的代價是縱短一個字，而且只在開着的時候付。
    pub diff_row: u16,
    /// **The diagnostics row**, `1` or `0`: the horizontal gutter's sign
    /// column turned the quarter turn, at the **top** of the number band —
    /// the outer edge, as the sign is the gutter's outer cell — so the band
    /// reads sign, number, change bar down to the 縱 as the gutter reads
    /// across to the row. There when the gutter has a lane for diagnostics
    /// and the numbers are shown, and gone with them, as the lane goes with
    /// the gutter.
    pub problem_row: u16,
    /// Cells between one 縱 and the next, from the config.
    pub gap: u16,
    /// Whether readings are being laid out at all.
    pub ruby: bool,
    /// Whether 句讀 hang in the margin, which needs the same column.
    pub hanging: bool,
    /// Whether 平仄 are drawn, which asks for that column too.
    pub metered: bool,
    /// How many cells the reading margin takes: one for pinyin, two once any
    /// reading on the page is full-width. Uniform across the page, because a
    /// margin that changed width from 縱 to 縱 would not be a margin.
    pub ruby_width: u16,
    /// Whether the page is ruled like 稿紙, which needs a margin of its own on
    /// every 縱 — including the rightmost, which otherwise sits flush against
    /// the edge and would have nowhere to put a tick.
    pub ticks: bool,
    /// Which 縱 keep the margin lane (`:view-margin`).
    pub margin: yumete_cjk::Margin,
    /// How many bands the page is divided into (段組).
    ///
    /// Japanese vertical typesetting halves a tall page and uses the width
    /// instead: a 縱 of fifty characters is tiring to read, and the traditional
    /// answer is two bands of twenty-five, read top-right to top-left and then
    /// bottom-right to bottom-left. A terminal is a wide, short shape, which is
    /// exactly the shape 段組 is for.
    pub bands: usize,
    /// Rows from the top of one band to the top of the next, numbers included.
    pub band_height: u16,
}

impl Metrics {
    /// Work out the geometry for a text area `height` rows tall in a buffer of
    /// `total_lines` paragraphs.
    ///
    /// The configured 縱 length is a typographic choice and is never *raised* to
    /// fill a tall terminal, only lowered when the terminal cannot hold it. One
    /// row beyond the 縱 is kept spare so the end-of-paragraph caret has
    /// somewhere to sit below a full 縱.
    pub fn new(config: &Config, height: u16, total_lines: usize, look: Look) -> Metrics {
        let Look {
            numbers,
            ruby,
            hanging,
            zong,
            gap,
            margin,
            bands,
            diff,
            metered,
            problems,
        } = look;
        let numbers = number_rows(numbers, total_lines);
        // 改動條跟着行號走：號碼帶沒有，那一條也沒有。兩邊同一條規矩——橫排那
        // 一格本來就是行號後面那兩格空氣裏的一格，`:view-numbers none` 一關，
        // 整個 gutter 都不在了。
        let diff_row = u16::from(diff && numbers > 0);
        let problem_row = u16::from(problems && numbers > 0);
        let head_rows = problem_row + numbers + diff_row;
        // …and never taller than the page it sits on. A novel of ten thousand
        // paragraphs spends five rows on numbers, and on a seven-row page the
        // writing was then laid out *below* the page — over the command row and
        // the status line, which are drawn after it and painted the numbers
        // out. The page showed its numbers and none of its text.
        let head_rows = head_rows.min(height.saturating_sub(1));
        // 矮到連號碼都擺不下的頁面上，這一列跟着一起沒有。
        let diff_row = diff_row.min(head_rows);
        // …and the diagnostics row goes before the numbers do.
        let problem_row = problem_row.min(head_rows.saturating_sub(diff_row + numbers));
        // Bands are equal by construction: the page is divided, not packed, so
        // the second band can never be a row shorter than the first.
        let bands = bands.clamp(1, 4);
        let band_height = height / bands as u16;
        // A band too short to hold a 縱 at all is not a band; fall back to one.
        let bands = if band_height <= head_rows + 1 {
            1
        } else {
            bands
        };
        let band_height = height / bands as u16;
        let rows = band_height.saturating_sub(head_rows) as usize;
        // A 縱 is as long as the writer said, or — by default — as long as the
        // window allows. The window is the default in both directions and for
        // the same reason: a fixed count is a decision about the *book*, and
        // the editor has no business making one on the writer's behalf. `:view-wrap
        // 40` is that decision, in either layout, and vertically the measure
        // *is* the length of a column.
        let want = zong
            .or((config.editor.zong_length > 0).then_some(config.editor.zong_length))
            .unwrap_or(usize::MAX);
        let zong_len = want.min(rows.saturating_sub(1)).max(1);
        // The writer's own gap wins over the config's, the way the measure does.
        let gap = gap.unwrap_or(config.editor.zong_gap) as u16;
        Metrics {
            zong_len,
            pitch: SLOT_WIDTH + gap,
            head_rows,
            diff_row,
            problem_row,
            gap,
            ruby,
            hanging,
            metered,
            ruby_width: 1,
            // Ticks live in the lane; with no lane there is nowhere to rule.
            ticks: config.editor.paper_ticks > 0 && margin.shown(),
            margin,
            bands,
            band_height,
        }
    }

    /// How wide a margin a 縱 needs on its right.
    ///
    /// `ruby_width` cells for a reading, not one: a reading in 注音符號 (ㄩㄥˇ)
    /// or in kana is full-width, and squeezing it into one cell walks every 縱
    /// after it a column to the left — the page comes apart into a staircase.
    /// Pinyin is half-width and keeps the one cell it always had.
    ///
    /// A 着重號 asks the same way, and asks whether or not the page is showing
    /// readings: it is the text's own emphasis, not an annotation laid over it,
    /// so `:ruby-render off` has nothing to say about it. What it asks for is measured
    /// rather than assumed — see [`EMPHASIS`].
    fn ruby_cell(&self, margin: Margin) -> u16 {
        let reading = if margin.reading && (self.ruby || self.hanging) {
            self.ruby_width
        } else {
            0
        };
        let dot = match margin.dot {
            true => yumete_cjk::char_width(EMPHASIS) as u16,
            false => 0,
        };
        let tone = match margin.tone {
            true => yumete_cjk::char_width(PING) as u16,
            false => 0,
        };
        // `always`: the lane is there empty, as wide as a reading on this page
        // would make it, so a reading arriving does not move the page.
        let forced = match margin.forced {
            true => self.ruby_width,
            false => 0,
        };
        reading
            .max(u16::from(self.ticks))
            .max(dot)
            .max(tone)
            .max(forced)
    }

    /// How many 縱 fit across an area `width` cells wide. Only the gaps
    /// *between* 縱 count, so the leftmost one may sit flush against the edge.
    /// The most 縱 that could fit, were every one of them flush.
    ///
    /// An upper bound, used to decide how many to lay out before measuring; the
    /// real count comes out of `place`, which knows which of them carry a
    /// reading.
    pub fn capacity(&self, width: u16) -> usize {
        (width / SLOT_WIDTH.max(1)) as usize * self.bands
    }
}

/// Which character of the buffer a click landed on, in the vertical page.
///
/// The page is laid out again rather than remembered: the layout depends on
/// which 縱 carry a reading, which depends on where the cursor is, and a
/// remembered one could be a frame out of date — a click that put the cursor
/// somewhere else than where it was pointed.
pub fn char_at(
    editor: &Editor,
    config: &Config,
    area: Rect,
    viewport: Anchor,
    mouse: ratatui::crossterm::event::MouseEvent,
) -> Option<usize> {
    hit(editor, config, area, viewport, mouse).map(|hit| hit.at)
}

/// What the pointer is on, on a 竪排 page.
pub struct Hit {
    /// The character a click there means ([`char_at`]).
    pub at: usize,
    /// **The cells across of the 縱 that character is drawn in**, when the
    /// pointer is on the character itself: not in the gap beside a 縱, not
    /// below its last row, not on a row that is drawn and not in the file.
    pub ink: Option<(u16, u16)>,
}

/// [`char_at`], and whether the pointer is on that character's own cells.
pub fn hit(
    editor: &Editor,
    config: &Config,
    area: Rect,
    viewport: Anchor,
    mouse: ratatui::crossterm::event::MouseEvent,
) -> Option<Hit> {
    let buffer = editor.current_buffer();
    let metrics = Metrics::new(
        config,
        area.height,
        buffer.line_count(),
        Look::of(editor, config),
    );
    // The same two answers the horizontal page is drawn from — asked of the
    // editor, not worked out again here.
    let hidden = |line: usize| editor.markup_hidden_on_line(line);
    let folded = |line: usize| editor.line_is_folded(line);
    let drawn = |line: usize| editor.drawn_runs_on_line(line);
    // 「這一行是不是一條轉過來的表格行」——渲染、折行、藏字三處同一個答案。
    let turned = |line: usize| editor.line_is_table_row(line);
    // A closed fold's line fills one 縱.
    editor.note_fold_width(metrics.zong_len);
    let grid = editor
        .grid_with(&hidden, &folded, &drawn, &turned)
        .with_zong_len(metrics.zong_len);
    let capacity = metrics.capacity(area.width);
    // The same page the drawing laid out, 着重號 and all: a click lands on the
    // character it looks like it landed on only if both agree where the 縱 are.
    let markup = Markup::of(editor);
    let Laid { page, .. } = layout_page(
        buffer.rope(),
        viewport,
        grid,
        &metrics,
        area,
        capacity,
        &|line, from, to| markup.dotted(line, from, to),
    );

    // Which band the row fell in, then which 縱 of it the column fell in — or,
    // failing that, the nearest one to its right, since a click in a gap means
    // the 縱 beside it.
    // A 縱 holding a long 緃中横 group reaches `overhang` cells past its own
    // left edge, and those cells are its own — the page bought them for it.
    let left = |p: &Placed| p.x.saturating_sub(p.overhang);
    let placed = page
        .iter()
        .filter(|p| mouse.column >= left(p) && mouse.row >= p.top)
        .min_by_key(|p| (mouse.row - p.top, mouse.column - left(p)))?;
    // Past the end of that 縱 the caret sits after its last character; on a
    // wrapped table row a click on padding or a wall goes where a motion to
    // that row would.
    let slot = (mouse.row - placed.top) as usize;
    let at = zong::char_in(buffer.rope(), &placed.zong, slot, grid);
    let right = placed.x + SLOT_WIDTH;
    let head = buffer.rope().line_to_char(placed.zong.line);
    let ink = placed
        .slots
        .get(slot)
        .filter(|row| {
            mouse.column < right
                && !row.is_drawn()
                && (head + row.start..head + row.end).contains(&at)
        })
        .map(|_| (left(placed), right + placed.margin_cells));
    Some(Hit { at, ink })
}

/// One 縱 as it was placed on the page.
#[derive(Debug, Clone)]
pub struct Placed {
    pub zong: zong::Zong,
    pub slots: Vec<zong::Slot>,
    /// The left edge of its two cells.
    pub x: u16,
    /// The row its first slot is drawn on — which band it landed in.
    pub top: u16,
    /// **How many cells this 縱 hangs past its own left edge** — what a 緃中横
    /// group longer than a 字 costs, from [`zong::zong_overhang`].
    ///
    /// Carried for the same reason `margin_cells` is: the page paid for these
    /// cells when it placed the 縱 to the left, and a click that lands in them
    /// landed on *this* 縱.
    pub overhang: u16,
    /// How many cells this 縱 bought to its right, from `Metrics::ruby_cell`.
    ///
    /// **Carried rather than re-derived.** The renderer has to know whether the
    /// second margin cell is its to blank, and the answer is per-縱 — a page
    /// where one 縱 carries a 注音 reading and the next only a 着重號 buys two
    /// cells for the first and one for the second. Asking the page instead
    /// (「is any reading on it full-width」) blanks a cell the dotted 縱 never
    /// bought, which is the cell the 縱 to its right is drawn in.
    pub margin_cells: u16,
}

/// The 縱 of one page, in reading order: down a band right to left, then the
/// next band.
type Page = Vec<Placed>;

/// How wide a reading margin the readings on `slots` need.
///
/// Readings only. A hung 句讀 is full-width by nature and has always leaned into
/// the gap beside it; widening the margin for one would move every 縱.
fn ruby_width_of(slots: &[Vec<zong::Slot>]) -> u16 {
    slots
        .iter()
        .flatten()
        .filter_map(|r| r.ruby)
        .map(|c| yumete_cjk::char_width(c) as u16)
        .max()
        .unwrap_or(1)
        .max(1)
}

/// The Markdown of the lines a page is drawn from, asked of the editor once.
///
/// Three callers want the same answers: the **layout**, which has to know
/// before it places anything whether a line's 縱 need a cell for a 着重號, the
/// **drawing**, which needs the runs themselves, and [`char_at`], which has to
/// place the 縱 exactly where the drawing did or a click lands a character off.
struct Markup<'a> {
    editor: &'a Editor,
}

impl<'a> Markup<'a> {
    fn of(editor: &'a Editor) -> Self {
        Markup { editor }
    }

    /// What kind of line this is. Inside a fence or a page's metadata nothing is
    /// markup, and colouring `**` there — let alone dotting beside it — would
    /// misreport what the file says.
    ///
    /// The editor answers this in O(1) from a cache of its own
    /// ([`Editor::block_of`]); the page must not build a second one. Asking for
    /// a run of lines instead — `blocks_through` — hands back a copy of every
    /// line above as well, which is 364 µs a frame at line 19,883 of 資治通鑑.
    fn block(&self, line: usize) -> yumete_core::markdown::Block {
        self.editor.block_of(line)
    }

    /// The Markdown runs of one line — empty when the markup is not being
    /// rendered at all, which is what `:render off` means.
    fn runs(&self, line: usize) -> Vec<yumete_core::markdown::Span> {
        match self.editor.markup_visible() {
            true => self.editor.markup_line_in(line, self.block(line)),
            false => Vec::new(),
        }
    }

    /// Whether chars `from..to` of this line carry a `*emphasis*`, and so need
    /// the cell beside their 縱 for the 着重號 (Feature #236). The whole line is
    /// `0..usize::MAX`, which is what `:view-margin loose` asks.
    fn dotted(&self, line: usize, from: usize, to: usize) -> bool {
        self.runs(line).iter().any(|r| {
            r.kind == yumete_core::markdown::Kind::Emphasis && r.end > from && r.start < to
        })
    }
}

/// **這一頁，加上「這塊螢幕放得下幾縱」**。
///
/// 後面那個數和文章有多長**無關**——它是版面的性質，不是內容的。分開交出來，是
/// 因為把兩者當成一個數會出一整族 bug，見 [`how_many_fit`]。
struct Laid {
    page: Page,
    /// 這塊地方放得下幾縱，當作後面還有字。`page.len()` 是它和「文章還剩幾縱」
    /// 裏小的那一個。
    holds: usize,
}

/// Lay out a page from `anchor`: fetch the 縱, work out their rows, and place
/// them right to left until the width runs out.
fn layout_page(
    rope: &Rope,
    anchor: Anchor,
    grid: zong::Grid,
    metrics: &Metrics,
    area: Rect,
    capacity: usize,
    dotted: &dyn Fn(usize, usize, usize) -> bool,
) -> Laid {
    let metered = metrics.metered;
    let zongs = zong::zongs_from(rope, anchor, grid, capacity);
    let slots: Vec<Vec<zong::Slot>> = zongs
        .iter()
        .map(|z| zong::zong_slots(rope, z, grid))
        .collect();
    // What each 縱 needs the cell to its right for — asked the way
    // `:view-margin` says (see [`yumete_cjk::Margin`]):
    //
    // * `dense` asks **this 縱**: a paragraph folded into three 縱 with one
    //   reading in the first buys the cell for the first alone. What was
    //   asked for first — 「只對存在注釋的視覺縱出現」 — and the page it costs
    //   is one whose 縱 are not all the same width.
    // * `loose` asks **the paragraph**: any 縱 of it carrying something buys
    //   the cell for all of them. This is how a 着重號 is asked, for the
    //   reason worth having — the page does not change shape as it scrolls
    //   through a paragraph — and readings can be asked it too.
    // * `never` asks nothing; `always` keeps the cell empty.
    //
    // A paragraph's other 縱 may be off the page, so `loose` lays the whole
    // paragraph out once per paragraph on the page to ask. Bounded by the page:
    // a page shows a handful of paragraphs.
    let mode = metrics.margin;
    let mut whole: std::collections::HashMap<usize, bool> = std::collections::HashMap::new();
    let mut paragraph_carries = |line: usize| -> bool {
        *whole.entry(line).or_insert_with(|| {
            let count = zong::zong_count_in_line(rope, line, grid);
            zong::zongs_from(
                rope,
                zong::Anchor {
                    line,
                    index_in_line: 0,
                },
                grid,
                count,
            )
            .iter()
            .take_while(|z| z.line == line)
            .any(|z| {
                zong::zong_slots(rope, z, grid)
                    .iter()
                    .any(|r| r.ruby.is_some() || r.mark.is_some())
            })
        })
    };
    let margins: Vec<Margin> = zongs
        .iter()
        .zip(&slots)
        .map(|(z, rows)| {
            let own = rows.iter().any(|r| r.ruby.is_some() || r.mark.is_some());
            let base = rope.line_to_char(z.line);
            // The characters this 縱 draws, not its range: a wrapped table
            // row's first 縱 spans the whole row.
            let own_dot = zong::chars_drawn(rope, std::slice::from_ref(z), grid)
                .into_iter()
                .any(|(from, to)| dotted(z.line, from - base, to - base));
            match mode {
                yumete_cjk::Margin::Never => Margin::default(),
                yumete_cjk::Margin::Dense => Margin {
                    reading: own,
                    dot: own_dot,
                    tone: metered,
                    forced: false,
                },
                yumete_cjk::Margin::Loose => Margin {
                    reading: own || paragraph_carries(z.line),
                    dot: dotted(z.line, 0, usize::MAX),
                    tone: metered,
                    forced: false,
                },
                yumete_cjk::Margin::Always => Margin {
                    reading: own,
                    dot: own_dot,
                    tone: metered,
                    forced: true,
                },
            }
        })
        .collect();
    // Measured from the page itself: one full-width reading anywhere on it
    // widens the margin for all of them.
    let mut metrics = *metrics;
    metrics.ruby_width = ruby_width_of(&slots);
    // What a long 緃中横 group hangs into the 行間, per 縱 — nothing at all
    // unless a group is wider than the 字 it stands in.
    let overhangs: Vec<u16> = slots
        .iter()
        .map(|rows| zong::zong_overhang(rows) as u16)
        .collect();
    // Each band is laid out as its own short page: filled right to left, and
    // when it runs out of width the next one starts again at the right edge.
    // Which is all 段組 is — the reading order is the sequence, and the bands
    // are where the sequence is put.
    let mut spots: Vec<(u16, u16)> = Vec::new();
    for band in 0..metrics.bands {
        let top = area.y + band as u16 * metrics.band_height + metrics.head_rows;
        let from = spots.len().min(margins.len());
        let xs = place(&metrics, area, &margins[from..], &overhangs[from..]);
        if xs.is_empty() {
            break;
        }
        for x in xs {
            spots.push((x, top));
        }
    }
    // **這塊螢幕放得下幾縱**——當作文章後面還有字。見 [`how_many_fit`]。
    let holds = how_many_fit(&metrics, area, &margins, &overhangs, capacity);
    let page = zongs
        .into_iter()
        .zip(slots)
        .zip(margins)
        .zip(overhangs)
        .zip(spots)
        .map(|((((zong, slots), margin), overhang), (x, top))| Placed {
            zong,
            slots,
            x,
            top,
            overhang,
            margin_cells: metrics.ruby_cell(margin),
        })
        .collect();
    Laid { page, holds }
}

/// **光標那一頁放得下幾縱**——量一次版面，不要那一頁的內容。
///
/// 和 [`how_many_fit`] 是同一個問題問在另一個錨點上：跳轉那一幀的視口還是舊
/// 的，從它量出來的寬度不是跳完之後那一頁的寬度。
#[allow(clippy::too_many_arguments)]
fn found_at_cursor(
    rope: &Rope,
    cursor: Anchor,
    grid: zong::Grid,
    metrics: &Metrics,
    area: Rect,
    capacity: usize,
    markup: &Markup,
) -> usize {
    layout_page(
        rope,
        cursor,
        grid,
        metrics,
        area,
        capacity,
        &|line, from, to| markup.dotted(line, from, to),
    )
    .holds
}

/// **這塊地方放得下幾縱**，當作文章後面還有字。
///
/// Warning: **這不是 `page.len()`**。`page.len()` 是「從這個視口起畫得出幾縱」，文章
/// 快到頭的時候它自己變小——視口那一層要是拿它當「這一頁有多大」來算 `scrolloff`，
/// 末尾那幾縱觸發一次捲動，捲完 `page.len()` 更小，下一幀再觸發一次……畫面**閃三
/// 四下直到左邊空白越來越多**：9 → 6 → 4 → 3 縱，每約一秒半一下。
///
/// 已經排好的那幾縱用它們自己的邊欄，後面補的用出廠寬度：一塊地方放得下幾縱和
/// 文章在哪兒結束無關，和**眼前這幾縱有多寬**有關。
///
/// Warning: **Every band, not the first.** `place` lays out one band; with
/// one band's count the page would think it held half its 縱 and, since a
/// step off the page's edge scrolls by one 縱, scroll one 縱 at a time
/// instead of letting the cursor move to the band below — the cursor would
/// walk the top band to its left edge and never go on into the lower one.
/// The bands are counted the way [`layout_page`] fills them.
fn how_many_fit(
    metrics: &Metrics,
    area: Rect,
    margins: &[Margin],
    overhangs: &[u16],
    capacity: usize,
) -> usize {
    let mut margins = margins.to_vec();
    let mut overhangs = overhangs.to_vec();
    if margins.len() < capacity {
        margins.resize(capacity, Margin::default());
        overhangs.resize(capacity, 0);
    }
    let mut held = 0;
    for _ in 0..metrics.bands.max(1) {
        if held >= margins.len() {
            break;
        }
        let n = place(metrics, area, &margins[held..], &overhangs[held..]).len();
        if n == 0 {
            break;
        }
        held += n;
    }
    held
}

/// Where each 縱 of a page starts, right to left, and how many of them fit.
///
/// Positions are walked rather than computed, because a 縱's width is no longer
/// the same for all of them: with the gap set to zero, one carrying a reading
/// takes a cell more than one that does not, and one holding a long 緃中横
/// group hangs past its own left edge.
fn place(metrics: &Metrics, area: Rect, margins: &[Margin], overhangs: &[u16]) -> Vec<u16> {
    let hang = |i: usize| overhangs.get(i).copied().unwrap_or(0);
    let mut xs: Vec<u16> = Vec::with_capacity(margins.len());
    for (i, &margin) in margins.iter().enumerate() {
        // A reading sits in the cell to the *right* of its own 縱, while the gap
        // sits *between* two — and they are the same cell. So one column apart
        // costs whichever is larger, and the rightmost 縱 pays for a reading
        // alone, since it has no neighbour to borrow the cell from.
        //
        // A long 緃中横 group in the 縱 to the **right** hangs into that same
        // space, and is **added** to the reading rather than sharing it: the
        // reading's cell belongs to the character it is written against, and a
        // digit landing on it would rub out one or the other. Against the gap
        // it is the larger that wins — the gap is air, and print lets the group
        // stand in the 行間.
        let ruby = metrics.ruby_cell(margin);
        let x = match xs.last() {
            None => (area.x + area.width).checked_sub(SLOT_WIDTH + ruby),
            Some(&previous) => {
                previous.checked_sub(SLOT_WIDTH + metrics.gap.max(ruby + hang(i - 1)))
            }
        };
        // Its own hang goes past its left edge, so that has to be on the page
        // too — otherwise the leftmost 縱 would draw its group off the margin.
        let Some(x) = x.filter(|&x| x >= area.x + hang(i)) else {
            break;
        };
        xs.push(x);
    }
    xs
}

/// How many rows the paragraph-number header needs: two digits stack into one
/// row 緃中横-style, so a four-digit novel needs two rows.
pub(crate) fn number_rows(mode: LineNumbers, total_lines: usize) -> u16 {
    match mode {
        LineNumbers::None => 0,
        // One row per digit. Two digits to a row packed twice as short, but
        // with the 縱 packed tight (no gap, the factory page) there is nothing between them and
        // 「119」「118」 ran together into 「11」「11」 over 「9」「8」 — a wall of
        // digits nobody can read a line number out of. One digit to a row
        // cannot merge with its neighbour, because there is nothing beside it.
        // Two digits to a row (#512) — see `put_number`.
        _ => (total_lines.max(1).to_string().len().div_ceil(2)).clamp(1, 3) as u16,
    }
}

/// The 縱 length in force for a terminal `height` rows tall (including the
/// status line), so the event loop can tell the editor where 縱 break before the
/// motions that depend on it run.
pub fn zong_length_for(config: &Config, height: u16, total_lines: usize, look: Look) -> usize {
    // `height` is the page's own, already free of the status line, the hint
    // row, the tab bar and the detail panel — so nothing is subtracted here,
    // or the 縱 the cursor moves on would be longer than the drawn one.
    Metrics::new(config, height, total_lines, look).zong_len
}

/// What the editor says about how this page is to be set.
///
/// Answers to one question — how much of the window is writing — and they
/// travel together everywhere: the 縱 length, the pitch, the reading column and
/// the tick column are all worked out from them at once.
#[derive(Debug, Clone, Copy)]
pub struct Look {
    /// How lines are numbered, from the editor.
    pub numbers: LineNumbers,
    /// Whether readings are laid out beside the 縱.
    pub ruby: bool,
    /// Whether 句讀 hang in the margin.
    pub hanging: bool,
    /// **一列寫幾個字**（`:view-wrap-height`），if the writer asked.
    ///
    /// Warning: **橫排那個 measure 不在這裏**。這一格要是 `editor.measure()`，
    /// `:view-wrap 40` 在橫排是行寬、切到竖排同一個 40 就成了一列的長度——一條命令
    /// 兩件事。各管各的，這一格只有 `:view-wrap-height` 填得出來。
    pub zong: Option<usize>,
    /// The gap between 縱 the writer asked for, if any.
    pub gap: Option<usize>,
    /// Which 縱 keep the margin lane (`:view-margin`).
    pub margin: yumete_cjk::Margin,
    /// How many bands the page is divided into (段組).
    pub bands: usize,
    /// 改動條開着沒有（`:view-diff`）——它在號碼帶底下自己佔一列。
    pub diff: bool,
    /// 平仄畫着沒有（`:meter`）。
    ///
    /// 和 `ruby`、`hanging` 同一族：它們說的都是「這一頁要不要那條邊欄」，所以它
    /// 在這裏，不是 `layout_page` 的一個參數一路從畫面頂上傳到邊欄那三支 `match`。
    pub metered: bool,
    /// Whether the gutter has a lane for diagnostics
    /// ([`Editor::has_a_problem_lane`]): the band then opens with a row for
    /// their signs.
    pub problems: bool,
}

impl Look {
    /// Ask the editor. The flags come from *it*, not from the config: `:ruby-off`,
    /// `:view-hanging` and `:view-margin` change them at runtime, and a page laid out from
    /// the config would disagree with the grid the cursor moves on.
    pub fn of(editor: &Editor, config: &Config) -> Look {
        Look {
            numbers: crate::numbers(editor, config),
            ruby: !editor.ruby().is_empty(),
            hanging: editor.hanging_punctuation(),
            zong: editor.zong_measure(),
            gap: editor.zong_gap(),
            margin: editor.margin(),
            bands: editor.pages_vertical(),
            diff: editor.diff_gutter(),
            metered: editor.meter_drawn(),
            problems: editor.has_a_problem_lane(),
        }
    }
}

/// Blank any wide glyph that reaches *into* `rect` from the column on its left.
///
/// A two-cell character at `rect.x - 1` covers `rect.x` as well, and the
/// renderer skips the cell a wide glyph covers — so the overlay's own left
/// border is computed, stored, and then never emitted. Cutting the glyph back to
/// a space is what lets the border be drawn at all.
pub fn clear_wide_left_edge(buf: &mut Buffer, rect: Rect) {
    if rect.x == 0 {
        return;
    }
    for y in rect.y..rect.y + rect.height {
        let wide = buf
            .cell((rect.x - 1, y))
            .is_some_and(|c| str_width(c.symbol()) > 1);
        if wide {
            if let Some(cell) = buf.cell_mut((rect.x - 1, y)) {
                cell.set_symbol(" ");
            }
        }
    }
}

/// Paint one 縱 slot: the grapheme in the left cell, the style across both, so
/// a selection or the cursor covers the whole square.
fn put_slot(buf: &mut Buffer, x: u16, y: u16, symbol: &str, style: Style) {
    // Never write an empty symbol. To the renderer an empty cell is the
    // *continuation* of a wide glyph, so it emits nothing and everything after
    // it on the row slides a column left — which paints the panel's ground
    // across its own border.
    // A control character in a manuscript is not a glyph, it is an instruction
    // to the terminal — see `crate::drawable`. It measures zero cells, so
    // dropping it moves nothing on the page.
    let clean = crate::drawable(symbol);
    let symbol = if clean.is_empty() {
        " "
    } else {
        clean.as_ref()
    };
    // The trailing cell first: a wide symbol makes the renderer skip it, and a
    // half-width one leaves it as the styled other half of the slot.
    if let Some(cell) = buf.cell_mut((x + 1, y)) {
        cell.set_symbol(" ").set_style(style);
    }
    if let Some(cell) = buf.cell_mut((x, y)) {
        cell.set_symbol(symbol).set_style(style);
    }
}

/// Paint a slot with a half-width symbol pushed against its **right** edge.
///
/// A column of single letters set flush left drifts away from the 漢字 beside
/// it; hung on the right they line up as one edge running down the panel. A
/// full-width symbol fills the slot either way, so this only moves the narrow
/// ones.
fn put_slot_right(buf: &mut Buffer, x: u16, y: u16, symbol: &str, style: Style) {
    if str_width(symbol) >= 2 {
        return put_slot(buf, x, y, symbol, style);
    }
    // A control character in a manuscript is not a glyph, it is an instruction
    // to the terminal — see `crate::drawable`. It measures zero cells, so
    // dropping it moves nothing on the page.
    let clean = crate::drawable(symbol);
    let symbol = if clean.is_empty() {
        " "
    } else {
        clean.as_ref()
    };
    if let Some(cell) = buf.cell_mut((x, y)) {
        cell.set_symbol(" ").set_style(style);
    }
    if let Some(cell) = buf.cell_mut((x + 1, y)) {
        cell.set_symbol(symbol).set_style(style);
    }
}

/// Paint a slot body of any width, hung against the 縱's **right** edge.
///
/// A 緃中横 group of three or more half-width characters is one row and wider
/// than the 縱 it stands in, so it is drawn from the 縱's right edge *leftward*,
/// into the cells the page bought for it when it placed the neighbour (see
/// [`zong::zong_overhang`]). Hung right for the same reason a lone letter is:
/// the group's last character lands on the 縱's own edge, so a column of them
/// still reads as one edge running down beside the 漢字.
///
/// Warning: **Cell by cell, not one symbol into one cell.** To the renderer a cell
/// holds one grapheme and the cells a wide glyph covers are skipped — writing
/// `1997` into the cell at `x` would make the row four cells too long and walk
/// everything after it off its 縱.
fn put_slot_wide(buf: &mut Buffer, x: u16, y: u16, symbol: &str, style: Style) {
    let cells = str_width(symbol) as u16;
    if cells <= SLOT_WIDTH {
        return put_slot_right(buf, x, y, symbol, style);
    }
    let Some(mut at) = (x + SLOT_WIDTH).checked_sub(cells) else {
        return;
    };
    for g in graphemes(symbol) {
        if let Some(cell) = buf.cell_mut((at, y)) {
            cell.set_symbol(g).set_style(style);
        }
        at += str_width(g).max(1) as u16;
    }
}

/// One column of a vertical panel, with half-width runs set 緃中横.
///
/// A 漢字 is a row to itself, as it is anywhere in 縱書. Latin letters and
/// digits are not: set one to a row they read as a column of nothing and cost
/// a row each, so consecutive ones are paired into a single slot — which is
/// what 緃中横 is for, and what the page's own text already does with a year.
fn packed(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut half = String::new();
    for g in graphemes(text) {
        if str_width(g) == 1 {
            half.push_str(g);
            if str_width(&half) == 2 {
                out.push(std::mem::take(&mut half));
            }
            continue;
        }
        if !half.is_empty() {
            out.push(std::mem::take(&mut half));
        }
        out.push(g.to_string());
    }
    if !half.is_empty() {
        out.push(half);
    }
    out
}

/// The character candidate `i` is numbered with.
///
/// Taken from the configured list — **full-width digits `１２３` by default**.
/// Whatever is in the list has to
/// be two cells wide or the column comes apart: a half-width `1` in a 縱 sits in
/// the left cell and the candidate under it does not, five cells adrift by the
/// time the panel is three wide. That also rules out the circled Arabic ①②③,
/// which are East-Asian *ambiguous* and may be drawn either way.
/// Past the end of the list a plain digit stands in.
pub(crate) fn index_mark(markers: &str, i: usize) -> String {
    match markers.chars().nth(i) {
        Some(c) => c.to_string(),
        None => (i + 1).to_string(),
    }
}

/// Draw a paragraph number above its 縱, two digits to a row (緃中横), so it
/// reads as a number rather than a stack of loose digits.
fn put_number(buf: &mut Buffer, x: u16, top: u16, rows: u16, digits: &str, style: Style) {
    // Warning: **Two digits to a row — 緃中横, which is what a Japanese book does with
    // a number in a column** (#512). A 縱 is two cells wide and a digit is one,
    // so the pair costs nothing and a four-digit line number is two rows deep
    // instead of four. On an eighty-row terminal that is two rows of every
    // column given back to the writing.
    //
    // Alone it would not work: 「119」「118」 in neighbouring 縱 read as
    // 「11」「11」 over 「9」「8」, a wall of digits. It stands because the
    // *neighbours* are told apart — every other 縱's
    // number is drawn a rung back — so two numbers side by side are two
    // colours, not one run. Position could never separate them here (the
    // number sits above the text, in the text's own columns), and colour is
    // what vertical layout has instead.
    let room = rows as usize * 2;
    // A number too long for the header loses its leading digits rather than its
    // trailing ones: it is the units that tell two neighbouring 縱 apart.
    let digits = &digits[digits.len().saturating_sub(room)..];
    let chars: Vec<char> = digits.chars().collect();
    // Bottom-aligned against the text it labels, and **the top row is the one
    // that goes short**: `123` is 「 1」 over 「23」, the way it is written.
    let used = chars.len().div_ceil(2) as u16;
    let odd = chars.len() % 2 == 1;
    for (i, ch) in chars.iter().enumerate() {
        let at = i + usize::from(odd);
        let y = top + rows - used + (at / 2) as u16;
        // Hung on the same two cells the 漢字 below are hung on, so the number
        // reads as belonging to this 縱 and not to the one beside it.
        if let Some(cell) = buf.cell_mut((x + (at % 2) as u16, y)) {
            cell.set_symbol(&ch.to_string()).set_style(style);
        }
    }
    // The ground runs the whole header, so a short top row is still a band.
    for row in 0..rows {
        for cell in 0..2u16 {
            if let Some(c) = buf.cell_mut((x + cell, top + row)) {
                if c.symbol().trim().is_empty() {
                    c.set_symbol(" ").set_style(style);
                }
            }
        }
    }
}

/// Draw the buffer vertically into `area`, returning the cell the cursor is on.
///
/// The caller does not place a terminal cursor over this: a hardware cursor is
/// one cell wide and would sit inside a two-cell slot, so the cursor is drawn
/// here as a block covering the whole slot.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw(
    frame: &mut Frame,
    editor: &Editor,
    config: &Config,
    area: Rect,
    viewport: &mut Anchor,
    span: &mut Option<(usize, usize)>,
    peek: Option<&yumete_core::editor::Pane>,
    bar: Option<Bar<'_>>,
) -> (u16, u16) {
    let buffer = editor.current_buffer();
    let total_lines = buffer.line_count();
    // Both flags come from the **editor**, not the config: `:ruby-off` and
    // `:view-hanging` change them at runtime, and a page laid out from the config
    // would disagree with the grid the cursor moves on.
    let metrics = Metrics::new(config, area.height, total_lines, Look::of(editor, config));
    let rope = buffer.rope();

    // The grid the editor navigates by, at the wrap length this page settled on.
    // It must be *the editor's* grid and not a fresh one, or a setting the
    // editor holds — 緃中横, say — would apply to motion and not to drawing, and
    // the cursor would sit a row out from the character it is on.
    // The same two answers the horizontal page is drawn from — asked of the
    // editor, not worked out again here.
    let hidden = |line: usize| editor.markup_hidden_on_line(line);
    let folded = |line: usize| editor.line_is_folded(line);
    let drawn = |line: usize| editor.drawn_runs_on_line(line);
    // 「這一行是不是一條轉過來的表格行」——渲染、折行、藏字三處同一個答案。
    let turned = |line: usize| editor.line_is_table_row(line);
    editor.note_fold_width(metrics.zong_len);
    let grid = editor
        .grid_with(&hidden, &folded, &drawn, &turned)
        .with_zong_len(metrics.zong_len);
    // A pane that is only being read has no cursor: the page is laid out
    // around the place it was left at, and the hit is what it marks.
    let at = peek.map_or_else(|| editor.cursor(), |pane| pane.cursor());
    let cursor_pos = zong::position(rope, at, grid);
    let cursor_anchor = Anchor::from(cursor_pos);

    // Scroll leftward/rightward so the cursor's 縱 stays on the page, keeping
    // `scrolloff` 縱 of context on either side — the horizontal view's rule,
    // counted in 縱 instead of lines.
    //
    // The page is anchored at a paragraph rather than at a 縱 *number*: numbering
    // the cursor's 縱 would mean walking the document from the top on every
    // keystroke, which on a novel-length buffer is the whole novel. Everything
    // here is bounded by the width of the page instead.
    // How many 縱 fit depends on which of them carry a reading, and which fit
    // depends on where the page is scrolled to — so it is measured, scrolled,
    // and measured again. Twice is enough: the second measurement is of the
    // page actually being drawn.
    let capacity = metrics.capacity(area.width);
    let markup = Markup::of(editor);
    let Laid { mut page, holds } = layout_page(
        rope,
        *viewport,
        grid,
        &metrics,
        area,
        capacity,
        &|line, from, to| markup.dotted(line, from, to),
    );
    // **一頁有多大，問的是螢幕，不是文章**。
    //
    // 數 `page.len()`——「從這個視口起畫得出幾縱」——不行：文章快到頭的時候它
    // 自己變小，這一頁的「末端」跟着往前挪，末尾那幾縱就無限觸發捲動：捲一下
    // `page.len()` 更小，下一幀再捲一下。同一個根有三種樣子：
    //
    // * 短檔按 `G` 或 `o`：整篇只有六縱、螢幕放得下二十幾縱，而它照樣把前面兩
    //   縱推出右邊，左半片空着；
    // * 移至 5 縱時左右各 2、3 縱；移至 6 縱時各 1、2 縱；移至 7 縱時右側只
    //   有 1 縱——末三縱逐格複現；
    // * 長文按 `ge`／`G` 之後**沒有按鍵也自己動**，9 → 6 → 4 → 3 縱，每約一秒
    //   半一下。
    // Warning: **從光標那一縱量，不從視口量**。`holds` 算的
    // 是眼前這幾縱有多寬，而「眼前」在跳轉那一幀是**舊的**那一頁——跳完之後畫
    // 的是另一批縱，寬度不同，於是下一幀量出另一個 `holds`、又挪一下。跳轉之後
    // 畫的就是光標周圍那幾縱，從那裏量，兩幀量的是同一批，落在哪就停在哪。
    let holds = match found_at_cursor(rope, cursor_anchor, grid, &metrics, area, capacity, &markup)
    {
        0 => holds,
        n => n,
    };
    let visible = holds.max(1);
    let scrolloff = config.editor.scrolloff.min(visible.saturating_sub(1) / 2);
    let last_column = visible.saturating_sub(1);
    // **Where the cursor sits on a page is the editor's answer** — the same
    // one the horizontal page and the grid ask, so a jump lands in the middle
    // whichever way the text runs and `:view-typewriter` means something here too.
    // A second copy of that rule would be the copy that never heard of
    // typewriter mode.
    //
    // `capacity` is the *bound* — the most 縱 that could fit were every one of
    // them flush. With a gap, or with 稿紙 ticks, the page holds fewer, so
    // centring on the bound would push the cursor's 縱 off the left edge. 夾一道，
    // Warning: **夾在 `holds` 上，不是 `page.len()` 上**——同上面那條規矩。`:6` 是一次跳轉，跳轉落在正
    // 中，而「正中」照 `page.len()` 算就是「剩下這幾縱的正中」：整篇七縱的時候
    // 它是第四縱，於是跳到第六縱照樣往左退兩縱。照 `holds` 算是螢幕的正中，退
    // 到頭就停在開頭，一縱都不動。
    let found = zong::distance(rope, *viewport, cursor_anchor, grid, last_column);
    let cursor_column =
        match editor.page_inset(found, cursor_anchor < *viewport, last_column, scrolloff) {
            None => found.unwrap_or(0),
            Some(inset) => {
                // Warning: **沒有「不許超過半頁」這一道**。`inset.min(visible / 2)` 會把
                // **每一個落位都夾進半頁以內**：`zb` 要的是 `last - scrolloff`（30 縱的
                // 頁上是 26），夾完成了 15，正中；走出左邊那一下要的也是 26，同樣成了
                // 正中——下一個 `j` 和 `zb` 都會把那一縱挪到正中。
                //
                // 那道夾子能防的只有跳轉：跳轉落在正中，`page_inset` 自己就回
                // `last / 2`，本來就不超過半頁。所以它對跳轉是空操作，對其餘一律是錯
                // 的。退到頭停在開頭那一條由 `zong::retreat` 自己管，不靠這裏。
                let inset = inset.max(match found {
                    Some(d) if d < scrolloff => scrolloff,
                    _ => 0,
                });
                *viewport = zong::retreat(rope, cursor_anchor, grid, inset);
                let laid = layout_page(
                    rope,
                    *viewport,
                    grid,
                    &metrics,
                    area,
                    capacity,
                    &|line, from, to| markup.dotted(line, from, to),
                );
                // `holds` 不重量：它是版面的性質，而這一趟只換了視口的起點。重量
                // 一次就是把剛纔那個迴路從兩幀縮成一幀，不是修好它。
                page = laid.page;
                zong::distance(rope, *viewport, cursor_anchor, grid, page.len()).unwrap_or(0)
            }
        };
    let visible = page.len();

    // Lay the number band down as a band, before anything is drawn on it. In
    // every other editor a line number is separated from the text by position —
    // a gutter column the text never enters. Here the numbers sit *above* the
    // 縱, in the text's own columns, so position separates nothing and a bare
    // dim digit reads as a digit somebody typed. The colour is the gutter.
    let ink = match peek {
        None => crate::theme::Palette::of(config),
        // A rung back, all of it: the half that is only being read.
        Some(_) => crate::theme::Palette::of(config).reading(editor.focus()),
    };
    // **The page is painted, here too.** A 縱書 page is mostly margin — the
    // squares a 縱 does not reach are the page as much as the ones it does —
    // and until this line every one of them was the terminal's own ground, so
    // the paper stopped wherever the writing did.
    if ink.paints() {
        let ground = ink.page();
        let buf = frame.buffer_mut();
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                if let Some(cell) = buf.cell_mut((x, y)) {
                    cell.set_style(ground);
                }
            }
        }
    }
    // The number band's own ground, when it is asked for. Off by default and
    // in both layouts: 縱書 painted this band and 橫排 painted nothing, which
    // is one editor giving two answers to one question. What tells the numbers
    // from the writing is their colour and their row, not a fill.
    let band_ground = match editor.number_fill() {
        true => ink.ground(yumete_config::rung::HEAD),
        false => ink.page(),
    };
    if metrics.head_rows > 0 {
        let ground = band_ground;
        let buf = frame.buffer_mut();
        // One band per 段: each is a page of its own and each opens with its
        // own row of paragraph numbers.
        for band in 0..metrics.bands as u16 {
            let top = area.y + band * metrics.band_height;
            for y in top..(top + metrics.head_rows).min(area.y + area.height) {
                for x in area.x..area.x + area.width {
                    if let Some(cell) = buf.cell_mut((x, y)) {
                        cell.set_symbol(" ").set_style(ground);
                    }
                }
            }
        }
    }

    let text_top = area.y + metrics.head_rows;
    let (sel_start, sel_end) = match peek {
        None => editor.selection(),
        Some(pane) => pane.highlight.unwrap_or((at, at)),
    };
    // Asked of the editor, not of the range: the selection always covers the
    // cursor's own grapheme, so a bare cursor would otherwise be drawn as a
    // one-character highlight and the word-tint overlay would never appear.
    // …and a peeked hit is a selection for drawing purposes: it is the one
    // thing that pane is showing you.
    let has_selection = match peek {
        None => editor.has_selection(),
        Some(pane) => pane.highlight.is_some(),
    };
    // A ground, and only a ground: `fg(White)` would flatten every colour
    // underneath — a heading, a reading, a hung mark — at the moment the writer
    // is looking hardest at them.
    let sel_style = Style::default().bg(ink.selection());
    // **次選區用同一塊底色**（#405，理由與橫排同一條：灰梯子上沒有第三檔
    // 可退）。竪排這邊主次分得更開一些——主選區的光標是畫進頁面的反白方塊，深底淺字，
    // 和灰底不是一回事。只在自己這一半畫，`peek` 那一半沒有光標。
    let secondary = match peek {
        None => editor.secondary_selections(),
        Some(_) => Vec::new(),
    };
    // What a yank just copied, lit on the same ground for a moment
    // (`[editor] yank_flash`), as the horizontal page does.
    let flashed = match peek.is_none() && config.editor.yank_flash {
        true => editor.yank_flash(),
        false => Vec::new(),
    };
    // **The selection's other copies on this page** (`[editor]
    // selection_highlight`), on the faint ground the horizontal page gives
    // them: looked for in the 縱 drawn, each line's 縱 as one span.
    let copies = match peek.is_none() && config.editor.selection_highlight {
        true => {
            let zongs: Vec<zong::Zong> = page.iter().map(|p| p.zong).collect();
            let spans = zong::chars_drawn(rope, &zongs, grid);
            editor.selection_copies(&spans, crate::copy_rule(config))
        }
        false => Vec::new(),
    };
    let faint_style = Style::default().bg(ink.faint_wash());
    // **Whitespace marks** (`[editor] whitespace`), as the horizontal page
    // draws them: a blank slot takes the glyph in the guide's faint ink.
    let blank_marks = crate::BlankMarks::of(
        config,
        peek.is_some(),
        crate::BlankMarks::selections(editor, has_selection, (sel_start, sel_end), &secondary),
    );
    // **光標停在括號上的時候，另一半那一格塗成金的**——竪排這一頁
    // 也有，理由與規矩全在 `lib.rs` 的 `partner` 那一段：只畫遠那一半，金，不換
    // 底色。兩頁同形，不然同一份稿子換個版面就少一個記號。
    let partner = match peek {
        None => editor.matching_bracket(),
        Some(_) => None,
    };
    // **The cell you are standing on** (#229), on the vertical page too. A `|`
    // table inside a 縱書 manuscript is edited where it lies — the page is not
    // turned for it (`turn_for_table`) — so this is the only surface that ever
    // says which cell Insert is confined to. `HEAD`, one rung quieter than a
    // selection, so a selection inside the cell still reads first.
    //
    // Warning: **竪排的格子沒有底色**：竪排的表都是只讀的，光標本身就夠了。理由
    // 比「夠用」更硬：
    //
    // 一、**這一頭的表本來就是只讀的**（見 `Editor::table_view_opens_itself`
    //    那一段：進入表格後還是只讀狀態，必須 `t t` 才能編輯，而 `t t` 把頁面
    //    轉平了纔編）。那層底說的是「改動
    //    會落在這裏」，而這裏不落。
    // 二、**這一頭的表自己畫格線**（`│` 與 `────┼───`），每一格四邊都圍着，
    //    不像橫排那一頭要靠兩道金牆說。
    // 三、它和選中那一塊擠在梯子相鄰的兩鬥上，量出來選中落在格子裏只剩
    //    1.37:1——同橫排那一刀的理由。
    //
    // 所以這裏不必像橫排那樣「底換成牆」，直接沒有：底色歸選中一個人，位置由
    // 光標說（竪排的光標是頁面自己畫的方塊，看得見）。
    let show_segmentation = editor.segmentation_visible();
    let mark = editor.word_mark();
    let cursor_line = editor.cursor_line();
    let numbers = crate::numbers(editor, config);
    let tail = crate::tail_row(rope);

    // Warning: **問算出來的那一格，不是配置**。[`Metrics::ticks`] 自己的註釋寫着
    // 「Ticks live in the lane; with no lane there is nowhere to rule」；直接讀配置
    // 的話，`:view-margin never` 底下沒有邊欄，點照樣畫，而那時 `x + SLOT_WIDTH`
    // **是右邊那一縱自己的那一格**：它那裏沒字的時候，點就落在人家的字欄裏。
    let ticks = match metrics.ticks {
        true => config.editor.paper_ticks,
        false => 0,
    };
    // What marks a paragraph's opening squares, and how many there are.
    let hint = editor.indent_hint();
    let indent = editor.paragraph_indent();

    // 焦點模式 (#246): every 縱 but the one being written stands back a rung —
    // the same `faded()` a peeked pane recedes by, applied a 縱 at a time.
    //
    // **The 段, not the 縱.** A wrap point is not a unit of writing: stand back
    // everything outside the cursor's own visual column and the sentence just
    // finished — which wrapped into the 縱 to the right — goes quiet with the
    // rest of the page. What a focus mode lights horizontally is the line, and
    // in 縱書 the line is the 段.
    //
    // Not in a pane that is only being read: that half is already a rung back,
    // and standing part of it back again would say it has a cursor.
    let focus = peek.is_none() && editor.focus();
    let stood_back = ink.stood_back();

    // Word ranges are per paragraph, and consecutive 縱 usually share one, so
    // segment each paragraph once as the page is walked. Its Markdown runs are
    // held the same way, for the same reason.
    let mut segmented: Option<(usize, Vec<(usize, usize)>)> = None;
    // The wiki names of the line last asked about (#287), for the same reason.
    let mut wiki_names: Option<(usize, Vec<(usize, usize)>)> = None;
    let mut marked: Option<(usize, Vec<yumete_core::markdown::Span>)> = None;
    // The marked line's colours from its syntax tree, kept beside it: a Typst
    // manuscript's, `None` where the runs colour themselves.
    let mut colours: Option<Vec<yumete_core::markdown::Span>> = None;
    // The tags in the line's comments (`TODO:`), as the horizontal page draws them.
    let mut tags: Vec<(usize, usize, Style)> = Vec::new();
    // And its 平仄, for the same reason: the editor caches the answer per line
    // too, but a page is forty 縱 and this saves the lookup as well as the walk.
    let mut metered: Option<(usize, Vec<yumete_core::meter::Mark>)> = None;

    let buf = frame.buffer_mut();
    for (i, placed) in page.iter().enumerate() {
        let (zong, slots, x) = (&placed.zong, &placed.slots, placed.x);
        // **Where the 縱 drawn just before this one stands, when it is the
        // same table row's**: a wrapped row's rules run on through the cells
        // between its 縱 — a reading's lane, a hung mark's, the gap — or the
        // one row reads as two.
        let wrapped_from = match i.checked_sub(1).map(|j| &page[j]) {
            Some(right)
                if zong.index_in_line > 0
                    && right.zong.line == zong.line
                    && right.top == placed.top =>
            {
                Some(right.x)
            }
            _ => None,
        };
        // Which palette this 縱 is drawn off. Everything below asks `ink`, so
        // 焦點模式 is one decision here rather than six dimmings further down.
        // The number *band* is not one of them: it is the page's furniture and
        // stays where it is, or the dimmed 縱 would punch holes in it.
        let stands_back = focus && zong.line != cursor_line;
        // The band is the page's furniture and its ground is painted off the
        // lit palette above; its **digits** have to come off the same one, or
        // a stood-back 縱's number is drawn at 1.39:1 against a band that did
        // not move — a number that recedes from furniture that does not.
        let band_ink = ink;
        let ink = match stands_back {
            true => stood_back,
            false => ink,
        };
        // A reading is set back — **a rung, not `DIM`**. It was DIM with no
        // colour at all, so on a terminal that ignores DIM a reading and the
        // character it annotates were the same colour, in a two-cell margin,
        // down a 縱. That is the flagship of this editor and its only
        // separation was an attribute several terminals drop.
        let reading_style = Style::default().fg(ink.quiet());
        // A rule, on the ladder's own rung for one, not the ruler's *tint* — a
        // ground colour used as a foreground measures 1.11:1 against the page,
        // which is to say it is never seen.
        let tick_style = Style::default().fg(ink.rule());
        // A hung 句讀 *is* the sentence, set beside the character it follows,
        // so it keeps the writing's own colour and is told apart by position.
        let mark_style = Style::default().fg(ink.text());
        // 平仄 are furniture, not writing: they are the editor talking about
        // the poem, so they sit on the rung the line numbers do rather than in
        // the reading's own shade, which belongs to something the *file* says.
        let tone_style = Style::default().fg(ink.furniture());
        // Which band this 縱 landed in decides where its first slot is drawn.
        let text_top = placed.top;
        // Room for a tick: a 縱 that carries a reading or a hung mark has a
        // margin of its own, and with a gap between 縱 the cell to the right is
        // blank anyway. With neither, the next 縱 begins there.
        // Every 縱 has a margin when the page is ruled, so the tick has a cell
        // even on the rightmost one.
        let has_margin = x + SLOT_WIDTH < area.x + area.width;

        if numbers != LineNumbers::None && zong.starts_line() {
            // 檔末換行符畫出來的那一縱寫 `~`，不是一個行號——理由同橫排的
            // [`crate::tail_row`]。
            let n = match Some(zong.line) == tail {
                true => "~".to_string(),
                false => match numbers {
                    LineNumbers::Relative if zong.line != cursor_line => {
                        zong.line.abs_diff(cursor_line).to_string()
                    }
                    _ => (zong.line + 1).to_string(),
                },
            };
            // Set vertically the numbers sit *above* the 縱, in the text's own
            // columns — position separates nothing, so colour does the whole
            // job. Both halves of it: the band is a real ground and the digits
            // are a real rung. The terminal's own foreground on a band at
            // 1.04:1 would make the cursor's number the brightest thing on a
            // page of somebody's novel.
            // Warning: **Every other 縱's number stands a rung back** (#512). Two
            // numbers sit two cells apart with nothing between them, so
            // 「23」「24」 would read as 「2324」. Every other 縱's number is told
            // apart by its rung, the device the table's own banding already
            // uses. The *line* number decides the parity, not the 縱's
            // place on the screen, so scrolling does not make the pattern
            // crawl.
            let style = band_ground;
            let style = match (zong.line == cursor_line, zong.line % 2 == 0) {
                // 朱 for the one you are in: the one question vertical layout
                // strips position of, answered by the one colour off the ladder.
                (true, _) => style.fg(band_ink.mark()),
                (false, true) => style.fg(band_ink.furniture()),
                (false, false) => style.fg(band_ink.at(yumete_config::rung::RULE)),
            };
            // Above its own band, not above the page — and **above the 改動條's
            // own row**, which is the bottom of the header and not the numbers'
            // to write in.
            let band_top = text_top.saturating_sub(metrics.head_rows) + metrics.problem_row;
            let rows = metrics.head_rows - metrics.diff_row - metrics.problem_row;
            put_number(buf, x, band_top, rows, &n, style);
        }

        // **The diagnostics sign, turned**: the gutter's outer cell, in the
        // band's top row over the 縱, the glyph hung right as a half-width
        // character is in its slot. Over a paragraph's first 縱 alone — it
        // speaks of the line, and a 縱 the wrap made starts none.
        if metrics.problem_row > 0 && zong.starts_line() {
            if let Some(severity) = editor.problem_on_line(zong.line) {
                let y = text_top.saturating_sub(metrics.head_rows);
                let sign = crate::problem_cell(severity, band_ink, band_ground);
                for cell_x in x..x + SLOT_WIDTH {
                    if let Some(c) = buf.cell_mut((cell_x, y)) {
                        c.set_symbol(" ").set_style(sign.style);
                    }
                }
                if let Some(c) = buf.cell_mut((x + SLOT_WIDTH - 1, y)) {
                    c.set_symbol(&sign.content);
                }
                // **The sign has every diagnostic of its line** in a hover
                // panel, as the horizontal gutter's does.
                crate::hover::offer(Rect::new(x, y, SLOT_WIDTH, 1), false, |_| {
                    crate::hover::problem_words(
                        editor
                            .problems_here()
                            .iter()
                            .filter(|p| p.line == zong.line),
                    )
                });
            }
        }

        // **改動條，轉過九十度**（#55/#298）。橫排那一條是行號後面、貼着正文
        // 的一格；這裏是號碼帶最底下、貼着 縱 頭的那一列（[`Metrics::diff_row`]
        // 說了為什麼它自己佔一列，而不是塗在號碼底下）。
        //
        // Warning: **剪口在這裏是「右半格」，不是一條上緣。** 橫排的剪口畫在一格的
        // 頭上（`CUT_ABOVE`），因為上一行在它上面；竪排從右往左讀，上一段在它
        // **右邊**，所以那一道縫在這一縱的右側——兩格裏只上右邊那一格，半格的
        // 寬度本身就說了「這不是一整段，是一道邊」。
        if metrics.diff_row > 0 {
            if let Some(change) = editor.vcs_mark(zong.line) {
                // 剪口只畫在段首那一縱：它說的是這一段和上一段之間的事。折行
                // 折出來的每一縱都不是段首。
                if zong.starts_line() || !change.is_cut() {
                    use yumete_core::vcs::Change;
                    let y = text_top.saturating_sub(1);
                    let (from, ground) = match change {
                        Change::Added => (x, band_ink.vcs(crate::theme::Accent::Green)),
                        Change::Changed => (x, band_ink.vcs(crate::theme::Accent::Azure)),
                        // 檔尾那一種在竪排沒有「下面」，同樣落在右側——它已經是
                        // 這一頁**最左**那一縱，位置自己說得清。
                        _ => (x + SLOT_WIDTH - 1, band_ink.mark()),
                    };
                    for cell_x in from..x + SLOT_WIDTH {
                        if let Some(c) = buf.cell_mut((cell_x, y)) {
                            c.set_symbol(" ").set_bg(ground);
                        }
                    }
                    // **The bar has the text from before the change** in a
                    // hover panel, as the horizontal page's bar does.
                    crate::hover::offer(
                        Rect::new(from, y, x + SLOT_WIDTH - from, 1),
                        false,
                        |_| {
                            crate::hover::change_words(
                                editor
                                    .change_on(zong.line)
                                    .map_or(&[], |run| run.was.as_slice()),
                            )
                        },
                    );
                }
            }
        }

        let line_start = rope.line_to_char(zong.line);
        let blanks = blank_marks.on(rope, zong.line, zong.start, zong.end);
        // Warning: **Which `|` is a wall, worked out once for the 縱**.
        // The glyph swap below must not fire on *any* pipe in a table row:
        // Markdown's one escape is `\|` — a pipe the cell holds. A cell
        // written `a \| b` would be cut in two: a band drawn through the middle
        // of it, and the rest of the row shifted off its bands.
        let walls = editor.table_walls_on_line(zong.line);
        // Asked once per 縱, not once per glyph: each answer re-reads the whole
        // line, and a long `|` line would take seconds a frame (40,000
        // characters, 12.8 s).
        let (table_row, table_rule) = (
            editor.line_is_table_row(zong.line),
            editor.line_is_table_rule(zong.line),
        );
        // **A block's ground is a rectangle, and it is laid before the
        // writing**. Painted with each slot — and a slot exists only where
        // there is writing — a `::: tip` would lose a step off its side wherever
        // a 縱 is shorter than its neighbour, and a half-width glyph (hung
        // right) would leave the other cell of its own 縱 bare.
        // Horizontally the ground runs to the window's edge on every row of the
        // block; turned, it runs to the foot of the page. The glyphs carry the
        // same ground themselves, so drawing over this changes nothing.
        if let Some(ground) = crate::block_style(markup.block(zong.line), ink) {
            let foot = (text_top + metrics.zong_len as u16).min(area.y + area.height);
            for y in text_top..foot {
                for at in [x, x + 1] {
                    if let Some(cell) = buf.cell_mut((at, y)) {
                        cell.set_style(ground);
                    }
                }
            }
        }
        // Rows, not graphemes: a 緃中横 pair is one row holding two characters, a
        // ruby group is however many rows its reading needs, and the punctuation
        // is already rotated.
        for (slot, row) in slots.iter().cloned().enumerate() {
            let y = text_top + slot as u16;
            // This line's markup runs, wanted twice over: here, for the 着重號
            // that goes in the margin, and below for the ink of the character
            // itself. Cached per line, because consecutive 縱 share one — and
            // inside a fence or a page's metadata nothing is markup, so the
            // block decides before the line is scanned at all.
            if marked.as_ref().is_none_or(|(l, _)| *l != zong.line) {
                let runs = markup.runs(zong.line);
                colours = crate::tree_colours(editor, zong.line, ink);
                let painted = colours.as_deref().unwrap_or(&runs);
                tags = crate::comment_tag_styles(
                    || rope.line(zong.line).chars().collect(),
                    painted,
                    ink,
                );
                marked = Some((zong.line, runs));
            }
            let runs: &[yumete_core::markdown::Span] = match &marked {
                Some((l, r)) if *l == zong.line => r.as_slice(),
                _ => &[],
            };
            // Whether a `*emphasis*` covers this slot. **Emphasis, not strong**:
            // `**` is set in another weight, and doubling both marks would put
            // dots down half a page. The cell is there — the layout reserved it
            // for this line — but `has_margin` is still asked, because a page
            // one 縱 wide has run out of width before it could.
            let emphasised = has_margin
                // …and only where this 縱 bought the lane: with `:view-margin
                // never` (or a `dense` 縱 whose own text has no emphasis) the
                // cell to the right is the next 縱's.
                && placed.margin_cells > 0
                && !row.text.is_empty()
                && runs.iter().any(|r| {
                    r.kind == yumete_core::markdown::Kind::Emphasis
                        && r.end > row.start
                        && r.start < row.end
                });
            // The margin to the right of the 縱 carries both a reading and a
            // hung 句讀 mark. The mark wins the cell — it belongs against the
            // character it follows, and the reading has already given way
            // upward to leave that row free — and it is tinted apart from a
            // reading so the two are never mistaken for one another. A 着重號
            // is last of the three: it says 「this word」, which the reading and
            // the sentence's own punctuation both outrank, and it is the only
            // one of the three that can be read off the page without it.
            // 平仄 (#247) go in the same column, under the reading and over the
            // 着重號: a tone is computed and can be read nowhere else on the
            // page, while the dot repeats what `*` already says in the file.
            // With `:view-meter` off the line is never asked, so a manuscript that
            // is not a poem pays nothing.
            let tone = match editor.meter_drawn() && !row.text.is_empty() {
                false => None,
                true => {
                    if metered.as_ref().is_none_or(|(l, _)| *l != zong.line) {
                        metered = Some((zong.line, editor.meter_on_line(zong.line)));
                    }
                    metered
                        .as_ref()
                        .filter(|(l, _)| *l == zong.line)
                        .and_then(|(_, marks)| {
                            // A slot may hold more than one character — a ruby
                            // group, a 緃中横 pair — and the mark belongs to the
                            // first of them, which is the one the reader sees.
                            marks.iter().find(|m| m.column == row.start).copied()
                        })
                        .map(meter_glyph)
                }
            };
            let margin = row
                .mark
                .map(|m| (m, mark_style))
                .or_else(|| row.ruby.map(|r| (r, reading_style)))
                .or_else(|| tone.map(|g| (g, tone_style)))
                .or_else(|| emphasised.then_some((EMPHASIS, mark_style)));
            // 稿紙 is ruled, and a writer estimates length by it. A tick every
            // `paper_ticks` characters down the 縱 is the vertical page's own
            // version of that, and it costs one dim cell in a margin that is
            // otherwise blank. It yields to a reading and to a hung mark, both
            // of which carry meaning where this only guides the eye — and it is
            // skipped where there is no margin to put it in.
            if ticks > 0 && margin.is_none() && (slot + 1) % ticks == 0 && has_margin {
                if let Some(cell) = buf.cell_mut((x + SLOT_WIDTH, y)) {
                    if cell.symbol().trim().is_empty() {
                        cell.set_symbol(".").set_style(tick_style);
                    }
                }
            }
            if let Some((glyph, style)) = margin {
                let mx = x + SLOT_WIDTH;
                // A full-width glyph covers the cell after it, and that cell is
                // only ours to blank when **this 縱** widened its margin for it.
                // With a one-cell margin the glyph leans into the gap instead —
                // which is what a hung 句讀 has always done — and blanking there
                // would rub out the 縱 to the right.
                if placed.margin_cells >= 2 {
                    if let Some(cell) = buf.cell_mut((mx + 1, y)) {
                        cell.set_symbol(" ").set_style(style);
                    }
                }
                if let Some(cell) = buf.cell_mut((mx, y)) {
                    cell.set_symbol(&glyph.to_string()).set_style(style);
                }
            }
            // A control character gets its picture (#398): handed to the
            // terminal as itself it draws nothing, and a 縱 with a NUL in it
            // looked like a 縱 with a gap. One cell either way, which is the
            // cell the slot was measured for.
            // …and so does a combining mark with no base: the
            // same cell, the same reason, and the same dotted circle the
            // horizontal page draws, so the two never show a slot differently.
            let symbol: String = {
                let mut chars: Vec<char> = row
                    .text
                    .chars()
                    .map(|c| yumete_cjk::control_picture(c).unwrap_or(c))
                    .collect();
                yumete_cjk::show_orphan_marks(&mut chars);
                chars.into_iter().collect()
            };
            // **A table's walls turn with it**. A row is laid out in its bands
            // (`zong::turned_row`), so the grid is the page's own
            // grid turned a quarter turn — and the walls have to turn too or
            // the reader is handed a column of loose pipes. A `|` between two
            // columns is a band **across** the 縱, two cells wide so it reaches
            // the next one; the `---` under the header is a wall **down** it.
            //
            // Warning: **The crossings are the rule row's own pipes**, drawn as
            // crosses where the lines meet. Turned,
            // the `---` row *is* the wall and the `|` in it are exactly the
            // places a band rule runs into it — so those, and only those, are
            // `┼`. Elsewhere a `|` is a band and a `-` is wall.
            // Warning: **A slot spans the characters hidden with it**, so the wall
            // is looked for in `start..end` rather than at `start`: the
            // cushion in front of a `|` is off the page, and the slot that
            // draws the pipe begins at the cushion.
            let is_wall = walls
                .iter()
                .any(|&w| w >= row.start && w < row.end.max(row.start + 1));
            // **A wall in a wrapped row's later 縱 is the row's own `|`,
            // drawn again**, and painted as that pipe is, so the rule does not
            // change colour where the row wraps.
            let drawn_wall = row.ink == Some(yumete_core::drawn::Ink::Wall);
            let symbol = match table_row && (symbol != "|" || is_wall) {
                true => match (symbol.as_str(), table_rule) {
                    // Two cells: the cross, and the rule carrying on to the
                    // 縱 on its right — otherwise the band stops dead at the
                    // wall with a blank cell beside it.
                    ("|", true) => "┼─".to_string(),
                    ("|", false) => "──".to_string(),
                    // Warning: **Only the rule row's own `-` is a wall.** A `-` or
                    // a `+` inside a cell is writing — `UTF-8` came out as
                    // `U T F │ 8` and `C++` as `C ┼ ┼`, and each false glyph
                    // shifted its band, so three 縱 ruled at three depths.
                    ("-", true) => "│".to_string(),
                    ("+", true) => "┼".to_string(),
                    _ => symbol,
                },
                false => symbol,
            };
            // **A wall stands at the head of its 縱, not against the next
            // one.** A 縱 is two cells and these glyphs are one, and
            // `put_slot_right` hangs a narrow glyph on the right — which put
            // the wall hard against the column to its right instead of down
            // the middle of its own. The 百科 float has always drawn its own
            // grid from the left edge, and that is the one that reads right.
            let boxy = matches!(symbol.as_str(), "│" | "┼");
            if symbol.is_empty() {
                // A paragraph's opening squares are empty slots, and what goes
                // in them is the same question the horizontal page answers:
                // white, a band, or a mark in the first one.
                if hint != IndentHint::None && zong.starts_line() && slot < indent {
                    match hint {
                        IndentHint::Colour => {
                            let ground = ink.ground(yumete_config::rung::BAND);
                            put_slot_right(buf, x, y, " ", ground);
                            if let Some(cell) = buf.cell_mut((x, y)) {
                                cell.set_symbol(" ").set_style(ground);
                            }
                        }
                        IndentHint::Symbol if slot == 0 => {
                            let style = ink.page().fg(ink.rule());
                            put_slot_right(buf, x, y, editor.indent_symbol(), style);
                        }
                        _ => {}
                    }
                }
                continue;
            }
            let at = line_start + row.start;
            let len = row.end - row.start;

            // Virtual text (#248) is not the manuscript, and 縱書 is where
            // a writer reads: a note set in the writing's own ink would be read
            // as a word of it. It takes the ink it was drawn in — a note in the
            // marker's colour, a candidate or a table's padding in the quiet
            // one — and none of the layers below, every one of which describes
            // characters the file actually holds.
            if let Some(kind) = row.ink.filter(|_| !drawn_wall) {
                // Warning: **Virtual text takes the block's ground, not the page's.**
                // A table's rows are banded, and what squares a row up is
                // *padding* — virtual text. Painting it on the page's own
                // ground would cut every stripe off where its cell's writing
                // ended, so the band would read as a smear behind the words
                // rather than as a row. The ink is
                // this branch's business; the ground below it is not.
                let under = crate::block_style(markup.block(zong.line), ink).unwrap_or(ink.page());
                let style = match kind {
                    yumete_core::drawn::Ink::Note => under.fg(ink.marker()),
                    _ => under.fg(ink.quiet()),
                };
                match boxy {
                    true => put_slot(buf, x, y, &symbol, style),
                    false => put_slot_wide(buf, x, y, &symbol, style),
                }
                continue;
            }

            // The same three layers the horizontal page composes, in the same
            // order: the block's ground, the inline runs patched onto it, then
            // the selection over everything. Vertical had only the last of the
            // three, so a 縱書 draft got the markup taken off the page but
            // never coloured — half of 所見即所得.
            let column = at - line_start;
            let mut style = crate::block_style(markup.block(zong.line), ink).unwrap_or_default();
            // What the tree leaves uncoloured in a code body is writing, as on
            // the horizontal page.
            if colours.is_some()
                && matches!(
                    markup.block(zong.line),
                    yumete_core::markdown::Block::Code { .. }
                )
            {
                style = style.fg(ink.text());
            }

            // A slot is one display unit and may hold several characters — a
            // ruby group, or a 緃中横 pair — so it takes the style of any run it
            // overlaps. `runs` is empty when markup is not being rendered.
            let painted = colours.as_deref().unwrap_or(runs);
            for run in painted
                .iter()
                .filter(|r| r.end > column && r.start < column + len)
            {
                let ch = symbol.chars().next();
                let at = column.max(run.start);
                style = style.patch(crate::markup_style_at(run, painted, at, ch, ink));
            }
            for &(_, _, tag) in tags
                .iter()
                .filter(|&&(a, b, _)| b > column && a < column + len.max(1))
            {
                style = style.patch(tag);
            }
            // The input's own colours (`ye --pager`), as on the horizontal page.
            for run in buffer.input_ink_on_line(zong.line) {
                if run.end > column && run.start < column + len.max(1) {
                    style = crate::input_ink_style(&run.ink, style, ink.page());
                }
            }

            // Warning: **Not `&& !has_selection`** (#450, and again here for #457).
            // The horizontal page had the same gate and the same bug: every
            // paragraph on the screen went out the moment anything was
            // selected, and a motion *is* a selection here, so holding `w`
            // down flashed the whole page once a keystroke. The selection's
            // own ground is patched on further down, **after** this, so the
            // cells it covers were never going to show a word mark anyway.
            //
            // Fixed in one renderer and not the other is worse than not fixed:
            // 「模式不应该影响分词的闪烁」.
            // **A wiki name in 縱書**: 金 ink under `:wiki color`, otherwise one
            // cell of ground at 第 80 檔, ink untouched (#287, §5.8.4) — an
            // underline down a column is a stack of dashes between the glyphs,
            // and the margin is already contended. Set before the word tint,
            // which then finds the ground taken: the wiki mark must be seen.
            let names = match &wiki_names {
                Some((line, names)) if *line == zong.line => names,
                _ => {
                    wiki_names = Some((zong.line, editor.wiki_marks_on_line(zong.line)));
                    &wiki_names.as_ref().unwrap().1
                }
            };
            if names.iter().any(|&(a, b)| column >= a && column < b) {
                style = match editor.wiki_mark() {
                    yumete_core::wiki::Mark::Color => style.fg(ink.gold()),
                    _ => style.bg(ink.at(8000)),
                };
            }
            if show_segmentation && (mark == WordMark::Ink || style.bg.is_none()) {
                let ranges = match &segmented {
                    Some((line, ranges)) if *line == zong.line => ranges,
                    _ => {
                        segmented = Some((zong.line, editor.segment_line(zong.line)));
                        &segmented.as_ref().unwrap().1
                    }
                };
                // The quietest layer of the three: only where nothing else has
                // claimed the ground, so it never rubs out a `==highlight==`.
                // **One tint, alternating with the page**, not two tints
                // alternating with each other. Two differed by temperature and
                // not by weight — 1.04 and 1.07 against the ground, which is to
                // say one read as the ground and the other as a stain. The
                // alternation is strict per word, so an untinted word is always
                // between two tinted ones and says exactly as much.
                if let Some(word) = ranges.iter().position(|&(a, b)| column >= a && column < b) {
                    // Warning: **線 does not alternate** (#501). Down a column an
                    // underline is drawn under each *character*, so underlining
                    // every other word would give a run of ticks rather than a
                    // boundary. Marking only each word's **last** cell puts one
                    // short rule exactly where the word ends — which is the
                    // whole of what the mark is for, and it is then every word
                    // rather than every second one.
                    // Warning: **線 draws nothing here** (#503). The rule would land
                    // on the cell's bottom edge, which in 縱書 is where the
                    // Insert caret is — a terminal has one horizontal rule per
                    // cell and the cursor has taken it. `:word-mark line` on a
                    // 縱書 page says so and turns the tint off instead; this is
                    // the other door into the same state (the mark was chosen
                    // on a 橫排 page and the layout changed under it).
                    if mark == WordMark::Line {
                    } else if word % 2 == 0 {
                        // 字色 leaves the paper alone and moves the writing
                        // instead (#278) — **whatever colour that writing
                        // already has, stepped 第 15 檔 toward the page**
                        // (#461). Standing back from a coloured run, as this
                        // did, means a link or a heading shows no word
                        // boundaries at all. The horizontal renderer does the
                        // same thing in the same words.
                        match mark {
                            WordMark::Tint => style = style.bg(ink.word()),
                            WordMark::Ink => {
                                let from = style.fg.unwrap_or(ink.text());
                                style = style.fg(ink.marked(from, yumete_config::rung::WORD_INK));
                            }
                            // 色相: one hue at the ink's own brightness, and
                            // only where the writing *is* the plain ink — see
                            // [`Ink::word_hue`].
                            WordMark::Color => {
                                let from = style.fg.unwrap_or(ink.text());
                                if let Some(hue) = ink.word_hue(from) {
                                    style = style.fg(hue);
                                }
                            }
                            // Answered above, before the parity test.
                            WordMark::Line => {}
                        }
                    }
                }
            }

            // The page's ground was painted off the lit palette, and a
            // character with no colour of its own takes the colour of the cell
            // it lands on — so a 縱 that stands back has to say its ink out
            // loud. Only where nothing else has: markup, a 着重 run and 字色
            // word marking all colour off this 縱's own palette already.
            if stands_back && style.fg.is_none() {
                style = style.fg(ink.text());
            }

            // The selection's copies, under every selection: none overlaps one.
            // In order and apart, so the first that ends past this slot is the
            // only one that can cover it.
            let next = copies.partition_point(|&(_, to)| to <= at);
            if copies
                .get(next)
                .is_some_and(|&(from, _)| from < at + len.max(1))
            {
                style = style.patch(faint_style);
            }

            // 次選區墊在主選區之前。不變式保證不重疊，寫成這個次序是因為「主選區壓在
            // 最上面」是這一族唯一不許被推翻的次序。
            for &(from, to) in secondary.iter().chain(&flashed) {
                if at < to && at + len > from {
                    style = style.patch(sel_style);
                }
            }

            if has_selection && at < sel_end && at + len > sel_start {
                style = style.patch(sel_style);
                // A flash over the selection, reversed, as the horizontal
                // page draws it.
                if flashed
                    .iter()
                    .any(|&(from, to)| at < to.min(sel_end) && at + len > from.max(sel_start))
                {
                    style = ink.reversed(style);
                }
            }

            // …和配對的那一半，一格金。擺在最後，同橫排那一頭：它只改墨色，上面
            // 每一層改的都是底色。
            //
            // Warning: **一格可能裝着好幾個字符**（注音的一組、緃中横的一對），所以問的是
            // 「那一半落在這一格裏嗎」，不是「這一格就是那一格嗎」。
            if partner.is_some_and(|mate| at <= mate && mate < at + len.max(1)) {
                style = style.fg(ink.gold());
            }

            // A blank slot marked takes the glyph and the guide's faint ink,
            // and nothing else: its ground is every layer's above.
            let symbol = match len == 1
                && matches!(symbol.as_str(), " " | "\t")
                && blanks.binary_search(&at).is_ok()
            {
                true => {
                    style = style.fg(ink.rule());
                    match symbol.as_str() {
                        " " => blank_marks.space,
                        _ => blank_marks.tab,
                    }
                    .to_string()
                }
                false => symbol,
            };

            // Hung right, so half-width characters line up as one edge running
            // down the 縱 beside the 漢字 rather than drifting to its left — and
            // a 緃中横 group too long for the 字 hangs out to the left from
            // there, into the cells the page bought it.
            match boxy {
                true => put_slot(buf, x, y, &symbol, style),
                false => put_slot_wide(buf, x, y, &symbol, style),
            }
            if let (Some(right), true) = (wrapped_from, table_row && is_wall) {
                for cell in x + SLOT_WIDTH..right {
                    if let Some(c) = buf.cell_mut((cell, y)) {
                        c.set_symbol("─").set_style(style);
                    }
                }
            }
        }
        // **A cursor on the line break is drawn there**, one
        // slot past the 縱's last character, as the horizontal page draws it
        // one cell past the row's: otherwise `C` from the end of a line, or
        // `A` on several lines, makes cursors nobody sees.
        let ends_line = matches!(rope.get_char(zong.end), None | Some('\n'));
        let foot = text_top + slots.len() as u16;
        let on_break = secondary
            .iter()
            .chain(&flashed)
            .any(|&(from, to)| from <= zong.end && to > zong.end);
        // **The line break, shown** (`:view-line-breaks`), in that same slot:
        // the one past the 縱's last character, which the page keeps spare for
        // the caret, so the mark takes nothing from the writing. Hung right as
        // a narrow character is, in the gutter's ink. Only where the 縱 ends a
        // line that has a break — not the last line of a file with none, and
        // not a closed fold's line, whose break is the fold's.
        // Where the line's text stops: before its `\n`, and before the `\r`
        // of a `\r\n`, which the slots leave out as well.
        let text_end = |next: usize| match next >= 2 && rope.char(next - 2) == '\r' {
            true => next - 2,
            false => next - 1,
        };
        let mark_break = editor.line_breaks()
            && zong.line + 1 < rope.len_lines()
            && zong.end >= text_end(rope.line_to_char(zong.line + 1))
            && !editor.fold_head(zong.line)
            && foot < area.y + area.height;
        if mark_break {
            // The block's ground runs to the 縱's length and no further.
            let ground = match foot < text_top + metrics.zong_len as u16 {
                true => crate::block_style(markup.block(zong.line), ink).unwrap_or(ink.page()),
                false => ink.page(),
            };
            let quiet = ground.fg(ink.furniture());
            let style = if on_break {
                quiet.patch(sel_style)
            } else {
                quiet
            };
            put_slot_right(
                buf,
                x,
                foot,
                &yumete_cjk::LINE_FEED_PICTURE.to_string(),
                style,
            );
        } else if ends_line && foot < area.y + area.height && on_break {
            put_slot(buf, x, foot, " ", sel_style);
        }
    }

    // **這一趟畫了哪一段**，交給核心去算 `gw` 的落腳點（#406）。同橫排那一支：
    // 落腳點只算屏幕上的，而哪一段在屏幕上只有畫的這一方知道。
    *span = zong::span_of(&page.iter().map(|p| p.zong).collect::<Vec<_>>());

    // **The scrollbar**, under the labels and the caret, which are drawn
    // over it where they fall in its row.
    if let Some(bar) = bar {
        *bar.held = holds.max(1);
        draw_the_bar(
            buf,
            editor,
            bar.rect,
            bar.rows,
            *viewport,
            holds.max(1),
            *span,
            metrics.zong_len,
            ink,
        );
    }

    // **`gw` 的標籤，蓋在它那個字所在的那一格上**（#406）。
    //
    // Warning: **一個縱正好兩格，而一個標籤永遠是兩個字母**，所以並排填滿——就是縱中橫，
    // 同行號那一套（`put_number` 兩個數字一格）。橫排那一頭是同一件事：兩個字母的
    // 寬度正好是一個漢字。
    let mut labelled: Vec<(u16, u16)> = Vec::new();
    if editor.showing_labels() {
        // 金，同橫排那一頭——理由見 `lib.rs` 畫標籤那一段。
        let mark = ink
            .page()
            .fg(ink.paper())
            .bg(ink.gold())
            .add_modifier(Modifier::BOLD);
        for (at, label) in editor.labels_on_the_page() {
            // The 縱 whose rows hold it, not the first whose range does: the
            // 縱 of a wrapped table row overlap, and the first of them spans
            // the whole row without holding all of it.
            let found = page
                .iter()
                .filter(|p| at >= p.zong.start && at < p.zong.end)
                .find_map(|p| {
                    let line_start = rope.line_to_char(p.zong.line);
                    p.slots
                        .iter()
                        .position(|r| {
                            !r.is_drawn() && line_start + r.start <= at && at < line_start + r.end
                        })
                        .map(|slot| (p, slot))
                });
            let Some((placed, slot)) = found else {
                continue;
            };
            let y = placed.top + slot as u16;
            if y >= area.y + area.height {
                continue;
            }
            put_slot_wide(buf, placed.x, y, label, mark);
            labelled.push((placed.x, y));
        }
    }

    // The cursor, drawn last so it wins over a selection or a word tint.
    let at_cursor = page.get(cursor_column).or_else(|| page.last());
    let cursor_x = at_cursor.map(|p| p.x).unwrap_or(area.x);
    let cursor_y = (at_cursor.map(|p| p.top).unwrap_or(text_top) + cursor_pos.slot as u16)
        .min((area.y + area.height).saturating_sub(1));
    // **插入態的那條橫線自己畫，終端光標只當輸入法的錨**。
    //
    // The rule is the bar of a horizontal editor turned the quarter turn the
    // text turned, and it goes on the boundary the text arrives at: typing
    // inserts *before* the character the cursor is on, pushing it down, so the
    // boundary is that character's **top** edge — drawn here as an underline on
    // the slot above it.
    //
    // Warning: **不用終端自己的下劃線光標擺在上面那一格**。那樣線畫對了，而光標
    // **格**落在上面那個字上——macOS 的系統輸入法把 inline preedit 畫在光標格
    // 上，於是蓋住上面那個字，而該蓋的是下面那個（文字就出現在它那裏）：在「餅」
    // 上按 `i`，preedit 會蓋住它上面的「蛋」。
    //
    // 沒有「上劃線」這種光標形狀，所以兩件事拆開：線是我們的筆，光標交給輸入法，
    // 並且**藏起來**（[`crate::backend::keep_the_cursor_hidden`]）。`caret_y` 就是
    // 光標自己那一格。
    let caret_y = cursor_y;
    if cursor_column < visible && editor.mode() == Mode::Insert {
        let rule_y = cursor_y.saturating_sub(1).max(area.y);
        // A blank slot would show no rule at all — an underline is drawn under
        // a cell's glyph, and an empty cell has none to draw under. An
        // ideographic space is two cells and shows nothing, which gives the
        // rule the width of the 縱.
        //
        // *Both* cells decide whether the slot is blank. A half-width character
        // hangs against the slot's right edge, so asking only the left one says
        // "blank" over a digit — and the ideographic space then paints it out.
        // The character comes back the moment the caret moves on, which is what
        // "I typed 1 and got a space" looks like.
        let occupied = |x: u16| {
            buf.cell((x, rule_y))
                .is_some_and(|c| !c.symbol().trim().is_empty())
        };
        if !occupied(cursor_x) && !occupied(cursor_x + 1) {
            put_slot(buf, cursor_x, rule_y, "\u{3000}", Style::default());
        }
        for x in cursor_x..cursor_x + SLOT_WIDTH {
            if let Some(cell) = buf.cell_mut((x, rule_y)) {
                cell.set_style(cell.style().add_modifier(Modifier::UNDERLINED));
            }
        }
    }
    // Warning: **光標不重畫已經有標籤的那一格**（#406）。竪排的光標是**畫進頁面**的一塊反白（橫排那
    // 頭是終端自己的硬件光標，碰不到這裏），而第一個落腳點常常正是光標站的那一格——`REVERSED` 會把金
    // 底深字翻成深底金字，於是滿屏標籤裏有一個長得不一樣。
    //
    // **所有標籤必須長得一樣**：不一樣的那一個會被讀成另一種東西。光標照畫，只是
    // 讓開這一格——標籤亮着的那一瞬間，你正要離開光標所在的地方。
    let under_a_label = labelled.contains(&(cursor_x, cursor_y));
    // **站在吊出去的句讀上，反白要跟到旁邊那一欄去**。
    //
    // 標點旁置把 `。` 掛在它跟着的那個字旁邊，而那個字和它**共用一個 slot**——
    // `line_slots` 把前一格的 `end` 往後拉了一個字。於是光標走到 `。` 上時 slot 沒
    // 變，只看 slot 的話反白照舊畫在正文那兩格上，讀者看見的是「光標蓋着前一個字，
    // 句讀在旁邊亮着不動」。問正文那一格不夠，要問這一格到底站在哪一個字上。
    let on_the_hung_mark = at_cursor
        .and_then(|p| p.slots.get(cursor_pos.slot))
        .is_some_and(|row| {
            if row.mark.is_none() {
                return false;
            }
            // 自己一整格就是標記的那一種（沒有基字的開引號），站在哪裏都是站在它上面。
            if row.text.is_empty() {
                return true;
            }
            let line_at = rope.line_to_char(cursor_pos.line);
            let in_line = at.saturating_sub(line_at);
            // **開的排在基字前面，收的排在基字後面。** `曰：` 的 `：` 是這一格的最後
            // 一個字；`「學` 的 `「` 是第一個——它在等它引出來的那個字，兩個共用
            // 一格。問這一格頭上那個字自己是不是個掛得起來的標記就分得開。
            let first =
                (line_at + row.start < rope.len_chars()).then(|| rope.char(line_at + row.start));
            match first.is_some_and(|c| yumete_cjk::margin_form(c).is_some()) {
                true => in_line == row.start,
                false => in_line + 1 >= row.end,
            }
        });
    if cursor_column < visible && editor.mode() != Mode::Insert && !under_a_label {
        // 旁邊那一欄真畫出東西來了纔跟過去：沒有邊欄的時候（一縱寬的頁、
        // `:view-margin never`）標記根本沒畫，反白一格空白等於光標憑空消失。
        let mx = cursor_x + SLOT_WIDTH;
        let hung_is_drawn = buf
            .cell((mx, cursor_y))
            .is_some_and(|c| !c.symbol().trim().is_empty());
        if on_the_hung_mark && hung_is_drawn {
            if let Some(cell) = buf.cell_mut((mx, cursor_y)) {
                cell.set_style(ink.reversed(cell.style()));
            }
            return (cursor_x, caret_y);
        }
        // **長的緃中横是一格，而光標只站在它裏頭的一個字上**。
        //
        // 不把整組一起反白：`1997` 是**四個**落腳點（狀態列逐步走 字 4→5→6→7），
        // 四格一起反白的話畫面逐像素相同，按 `j`/`k` 沒有任何反饋，光標看着卡在
        // 詞裏不動。
        //
        // 要防的是「只畫右半格」那種幾何殘影——一個漢字兩格，畫半格就像把它劈
        // 開了。一個字母本來就占一格，畫它自己那一格不會有那個毛病。
        let here = at_cursor.and_then(|p| p.slots.get(cursor_pos.slot));
        let cells = here.map_or(SLOT_WIDTH, |row| zong::slot_cells(&row.text) as u16);
        if cells > SLOT_WIDTH {
            let block = ink.reversed(Style::default());
            let from = (cursor_x + SLOT_WIDTH).saturating_sub(cells);
            // 組裏第幾個字 → 從組的左端起第幾格。按**寬度**走而不是按字數，
            // 組裏混着半角和全角的時候纔對得上。
            let (skip, wide) = here.map_or((0, SLOT_WIDTH), |row| {
                let line_at = rope.line_to_char(cursor_pos.line);
                let in_line = at.saturating_sub(line_at);
                let nth = in_line.saturating_sub(row.start);
                let before: usize = row.text.chars().take(nth).map(yumete_cjk::char_width).sum();
                let own = row
                    .text
                    .chars()
                    .nth(nth)
                    .map_or(1, yumete_cjk::char_width)
                    .max(1);
                (before as u16, own as u16)
            });
            let head = (from + skip).min(cursor_x + SLOT_WIDTH);
            let tail = (head + wide).min(from + cells);
            for at in head..tail {
                if let Some(cell) = buf.cell_mut((at, cursor_y)) {
                    cell.set_style(block);
                }
            }
            return (cursor_x, caret_y);
        }
        // Normal: a solid block over the whole two-cell slot, keeping whatever
        // is under it — and keeping *where* it is. A half-width character hangs
        // against the slot's right edge, so reading only the left cell would
        // paint the block over a space and lose the character.
        let read = |x: u16| {
            buf.cell((x, cursor_y))
                .map(|c| c.symbol().to_string())
                .filter(|sym| !sym.trim().is_empty())
        };
        // 顏色而不是屬性，見 `Palette::reversed`：那半格的屬性在 Windows Terminal
        // 上不跟着頭一格走。
        let block = ink.reversed(Style::default());
        match (read(cursor_x), read(cursor_x + 1)) {
            (Some(left), _) => put_slot(buf, cursor_x, cursor_y, &left, block),
            (None, Some(right)) => put_slot_right(buf, cursor_x, cursor_y, &right, block),
            (None, None) => put_slot(buf, cursor_x, cursor_y, " ", block),
        }
    }
    (cursor_x, caret_y)
}

/// **What a vertical page's scrollbar is drawn from**: the row it lies in,
/// the tables of 縱 it is measured in, and where the page leaves how many
/// 縱 it held, which a drag of the thumb measures against.
///
/// **The row is the page's foot.** A 縱 is read downward and ends at the
/// foot, as a row ends at the right, so the foot is the edge the horizontal
/// bar's column is turned to; the page scrolls sideways, so the bar runs
/// sideways, its first cell — the document's start — at the right where the
/// text begins, the thumb moving left as the page reads on. The foot row is
/// the spare one the page keeps below a full 縱 for the caret
/// ([`Metrics::new`]), so the bar takes nothing from the writing: no 縱
/// gets shorter, and the caret after a full 縱 stands in the bar's row, as
/// the caret after a full row stands in the bar's column.
pub(crate) struct Bar<'a> {
    pub rect: Rect,
    pub rows: &'a mut crate::scrollbar::Estimates,
    pub held: &'a mut usize,
}

/// **The cell of a bar along the foot that its `n`th cell is drawn in**:
/// the first at the right.
pub(crate) fn along_x(bar: Rect, n: usize) -> u16 {
    (bar.x + bar.width).saturating_sub(1 + n as u16).max(bar.x)
}

/// **Which cell of a bar along the foot column `x` is**, counted from the
/// right: what [`along_x`] places, turned round.
pub(crate) fn along_nth(bar: Rect, x: u16) -> usize {
    (bar.x + bar.width).saturating_sub(1).saturating_sub(x) as usize
}

/// **Draw the scrollbar along the page's foot**: the track, the thumb where
/// the page stands, `held` 縱 of the document's, and the marks, each as the
/// horizontal bar draws them, laid right to left. While the whole document
/// is on the page the track alone. Measured in the estimated 縱 of
/// [`crate::scrollbar::Estimates::zongs`], built once for each text and 縱
/// length, so a frame pays a lookup and the bar's own cells.
#[allow(clippy::too_many_arguments)]
fn draw_the_bar(
    buf: &mut Buffer,
    editor: &Editor,
    rect: Rect,
    estimates: &mut crate::scrollbar::Estimates,
    top: Anchor,
    held: usize,
    span: Option<(usize, usize)>,
    zong_len: usize,
    ink: crate::theme::Palette,
) {
    use crate::scrollbar;
    let length = rect.width as usize;
    crate::paint_the_track(buf, rect, ink.scrollbar_track());
    let len = editor.current_buffer().rope().len_chars();
    let (a, b) = span.unwrap_or((0, len));
    if length == 0 || (a == 0 && b >= len) {
        return;
    }
    let folds = editor.closed_folds();
    let rows = estimates.zongs(editor, zong_len);
    let top = yumete_core::wrap::Anchor {
        line: top.line,
        index_in_line: top.index_in_line,
    };
    let (above, total) = scrollbar::rows_above_and_total(rows, &folds, top);
    let Some((at, cells)) = scrollbar::window_thumb(length, held, above, total, b >= len) else {
        return;
    };
    for n in at..(at + cells).min(length) {
        if let Some(cell) = buf.cell_mut((along_x(rect, n), rect.y)) {
            cell.set_bg(ink.scrollbar());
        }
    }
    // The column bar's own glyph: a lower half block, the half turned, is
    // East Asian ambiguous and two cells wide in a CJK terminal, where the
    // right half is one in every terminal — and across a track that runs
    // sideways it reads as a tick.
    let marks = scrollbar::marks(editor, rows, &folds, total, length);
    for (n, mark) in marks.iter().enumerate() {
        let Some(mark) = *mark else { continue };
        if let Some(cell) = buf
            .cell_mut((along_x(rect, n), rect.y))
            .filter(|cell| cell.symbol() == " ")
        {
            let thumb = (at..at + cells).contains(&n);
            cell.set_symbol(scrollbar::MARK)
                .set_fg(scrollbar::on_the_thumb(mark, ink, thumb));
        }
    }
    // **A mark under the pointer says what its cell holds**; an unmarked
    // cell says nothing.
    crate::hover::offer(rect, false, |(x, _)| {
        let cell = along_nth(rect, x);
        marks.get(cell).copied().flatten()?;
        crate::hover::scrollbar_words(&scrollbar::covered(
            editor, rows, &folds, total, length, cell,
        ))
    });
}

/// **The candidate panel's colours, taken from the theme**, so the candidate
/// panel and bar match the editor's theme. Its own `[panel] ink` and `paper`
/// would stay a dark box on a light theme. It is drawn as the other floats
/// are, the completion list among them: their ground and ring, candidates in
/// the text's ink, the code, the numbers and the annotations a step back, and
/// the keys still owed in 金, the theme's one warm colour, because they are
/// what the next keystrokes are. The highlighted candidate stands on 金 across
/// the whole panel, every glyph on it in the paper's colour: the selection's
/// colour stands only 1.6–2.2:1 off the ground, too faint in a one-line strip.
/// The box, the strips and the vertical panel all read this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Skin {
    paper: Color,
    border: Color,
    text: Color,
    helper: Color,
    highlight: Color,
    completion: Color,
}

impl Skin {
    /// The panel's ground: the floats' ground.
    pub fn paper(self) -> Color {
        self.paper
    }
    /// The ring around the panel, where every other ring is drawn.
    pub fn border(self) -> Color {
        self.border
    }
    /// A candidate.
    pub fn text(self) -> Color {
        self.text
    }
    /// Numbers, the code and the annotations, one step back from the
    /// candidates.
    pub fn helper(self) -> Color {
        self.helper
    }
    /// The keys still owed after a candidate (`犬 a`).
    pub fn completion(self) -> Color {
        self.completion
    }
    /// The ground of the highlighted candidate; every glyph on it is
    /// [`Skin::on_highlight`].
    pub fn highlight(self) -> Color {
        self.highlight
    }
    pub fn on_highlight(self) -> Color {
        self.paper
    }
}

impl From<&Config> for Skin {
    fn from(config: &Config) -> Skin {
        let ink = crate::theme::Palette::of(config);
        Skin {
            paper: crate::chrome::panel_ground(ink),
            border: ink.rule(),
            text: ink.text(),
            helper: ink.quiet(),
            highlight: ink.gold(),
            completion: ink.gold(),
        }
    }
}

/// Draw the candidate panel for vertical layout (Feature #61).
///
/// It is the horizontal panel turned a quarter turn: the preedit occupies the
/// rightmost column, and the candidates run **right to left** after it, each in
/// its own column with its selection digit on top. Reading order therefore
/// matches the text it is about to be committed into.
#[allow(clippy::too_many_arguments)]
pub fn draw_candidate_panel(
    frame: &mut Frame,
    ime: &ImeSession,
    config: &Config,
    area: Rect,
    cursor_x: u16,
    cursor_y: u16,
    show_code: bool,
) {
    let candidates = ime.page_candidates();
    // A code with no candidates still gets a panel — with nothing but the code
    // in it. In 形碼 a dead code is the ordinary way to mistype, the code lives
    // only in this panel, and a panel that vanishes leaves the writer nothing
    // to see and nothing to know to backspace.
    //
    // Warning: **除非編碼這一幀寫進了正文**：那時它有地方待，而一個只裝
    // 着一列碼、沒有一個候選的框是白遮一片稿子。
    let code = match show_code {
        true => ime.display_buffer(),
        false => String::new(),
    };
    if candidates.is_empty() && code.is_empty() {
        return;
    }
    let at = (cursor_x, cursor_y);
    draw_candidate_columns(frame, config, area, at, &code, &candidates, ime.highlight());
}

/// The panel [`draw_candidate_panel`] draws, from what it read off the
/// session: the `code` heading the rightmost column (empty for none), the
/// page of `candidates`, and which of them is `highlight`ed.
pub(crate) fn draw_candidate_columns(
    frame: &mut Frame,
    config: &Config,
    area: Rect,
    (cursor_x, cursor_y): (u16, u16),
    code: &str,
    candidates: &[Candidate],
    highlight: usize,
) {
    let skin = Skin::from(config);

    // Everything in the panel is a 縱, the 下標 included: one character to a
    // row, hung against the slot's right edge so the letters line up as a single
    // edge running down beside the 漢字. Two letters side by side read as a
    // syllable that is not there.
    let pitch = SLOT_WIDTH;

    // The code as typed runs down the rightmost column — but **packed**: a run
    // of half-width letters goes two to a row (緃中横), the way a year does in
    // 縱書. `Dyu_Do_Ne` set one letter to a row is nine rows of nothing, and
    // with 拆分 on it made the panel taller than the page it was covering.
    // 編碼那一列：內嵌的時候不畫，那一段已經在正文裏了。
    let header = packed(code);
    // Each column is the number, a blank row, then the candidate. The gap is
    // what stops the number reading as the first character of the word.
    // Column 0 is the header; the candidates run leftward from column 1, the
    // direction the text they are joining runs.
    //
    // **Each candidate carries its own 拆分**, under it and set back. It used
    // to be one extra column showing the *highlighted* candidate's — which is
    // the one thing 拆分 is not for: you turn it on to see why 相 and 想 want
    // different codes, and that means seeing both at once. (That column also
    // shifted every candidate one place right of the number the style code
    // thought it was, so with annotations on the highlight was off by one.)
    let mut columns: Vec<Vec<String>> = vec![header];
    let mut comment_from: Vec<usize> = vec![usize::MAX];
    let heads: Vec<Vec<String>> = candidates
        .iter()
        .enumerate()
        .map(|(i, cand)| {
            // Number, a blank row, the candidate, then the keys still owed.
            let mut column = vec![index_mark(&config.panel.markers, i), String::new()];
            column.extend(graphemes(&cand.text).map(String::from));
            column.extend(graphemes(&cand.completion).map(String::from));
            column
        })
        .collect();
    // **The annotations start on one row**, after the longest
    // candidate, as they start at one column in the box; what the panel's
    // height cannot hold goes a field at a time, with `…`.
    let at = heads.iter().map(Vec::len).max().unwrap_or(0) + 1;
    let room = (area.height as usize).saturating_sub(2 + at);
    for (mut column, cand) in heads.into_iter().zip(candidates.iter()) {
        let fields = cand.fields();
        let from = if fields.is_empty() || room < 1 {
            usize::MAX
        } else {
            let note = yumete_ime::fit_fields(&fields, room, |s| packed(s).len());
            column.resize(at, String::new());
            column.extend(packed(&note));
            at
        };
        columns.push(column);
        comment_from.push(from);
    }

    let depth = columns.iter().map(|c| c.len()).max().unwrap_or(1);
    let count = columns.len();
    // The header column is only ever a slot wide, whatever the candidates need.
    let inner_w = SLOT_WIDTH + (count as u16).saturating_sub(1) * pitch;
    // Each wall takes the cells its stroke is counted (`chrome::wall`); with
    // two, an even inside lets the top and bottom rules meet the corners.
    let wall = crate::chrome::wall();
    let inner_w = inner_w + inner_w % wall;
    let panel_w = (inner_w + 2 * wall).min(area.width.max(1));
    let panel_h = (depth as u16 + 2).min(area.height.max(1));

    // The text reads leftward, so the panel opens to the left of the cursor's
    // 縱 — the direction the text is going — and flips right only when there is
    // no room for it there.
    let x = if cursor_x >= area.x + panel_w {
        cursor_x - panel_w
    } else {
        (cursor_x + SLOT_WIDTH).min(area.x + area.width.saturating_sub(panel_w))
    };
    let y = cursor_y.min(area.y + area.height.saturating_sub(panel_h));
    let panel = Rect::new(x, y, panel_w, panel_h);

    let ground = Style::default().bg(skin.paper()).fg(skin.text());
    // The candidate list's ring is the editor's ring with the IME's own
    // colours in it — one shape, two palettes (`chrome`).
    let inner = crate::chrome::draw(
        frame,
        panel,
        &crate::chrome::Ring {
            foot: None,
            rounded: config.panel.rounded,
            open_sides: false,
            border: Style::default().fg(skin.border()).bg(skin.paper()),
            ground,
            title: None,
        },
    );

    let buf = frame.buffer_mut();
    let dim = ground.fg(skin.helper());
    let chosen = Style::default()
        .bg(skin.highlight())
        .fg(skin.on_highlight());

    let top = inner.y;

    // Candidate ㊀ is rightmost and they run leftward, the direction the text
    // they are joining runs. `None` means the column would fall past the panel's
    // left border, which is what a pane too narrow for them all produces.
    // Column 0 (the header) sits flush at the right in a plain slot; the
    // candidate columns step leftward by `pitch`, which widens only to fit a
    // 下標.
    let column_x = |k: usize| -> Option<u16> {
        let offset = match k {
            0 => SLOT_WIDTH,
            _ => SLOT_WIDTH.checked_add((k as u16).checked_mul(pitch)?)?,
        };
        let x = (inner.x + inner.width).checked_sub(offset)?;
        (x >= inner.x).then_some(x)
    };
    let owed = ground.fg(skin.completion());
    for (i, column) in columns.iter().enumerate() {
        let Some(x) = column_x(i) else {
            break;
        };
        // Column 0 is the header, which is never highlighted; the candidates
        // start at 1, so their number is `i - 1`.
        let lit = i > 0 && i - 1 == highlight;
        // **The highlight is a bar down the whole panel**, ring to ring, as
        // the box's runs border to border: the columns are of every length.
        if lit {
            for cy in inner.y..inner.y + inner.height {
                for dx in 0..SLOT_WIDTH {
                    if let Some(cell) = buf.cell_mut((x + dx, cy)) {
                        cell.set_symbol(" ").set_style(chosen);
                    }
                }
            }
        }
        let (text_rows, owed_rows) = candidates.get(i.wrapping_sub(1)).map_or((0, 0), |c| {
            let text_rows = 2 + graphemes(&c.text).count();
            (text_rows, text_rows + graphemes(&c.completion).count())
        });
        let annotated = comment_from.get(i).copied().unwrap_or(usize::MAX);
        for (slot, symbol) in column.iter().enumerate() {
            let cy = top + slot as u16;
            if cy >= inner.y + inner.height {
                break;
            }
            // Within a column the number and the 拆分 sit a shade back from
            // the candidate and the keys still owed stand out in 金, so the
            // parts separate without a rule between them.
            let style = if lit {
                chosen
            } else if i == 0 || slot == 0 || slot >= annotated {
                dim
            } else if (text_rows..owed_rows).contains(&slot) {
                owed
            } else {
                ground
            };
            put_slot_right(buf, x, cy, symbol, style);
        }
    }
}

/// **行中那一條，竪排的樣子**。
///
/// 橫排的行中是光標下面那一行，竪排的行中就是光標**左邊那一縱**——竪排的下一行往左走——而候選在那一縱
/// 裏自上往下排，一條候選的編號在它自己的字上面，同候選框裏那一列。
///
/// 一縱寬，一頁高：蓋住的正是那一整縱稿子，和橫排那一條蓋住一整行是同一筆帳。
/// 擺不下（光標已經在最左那一縱）就翻到右邊去，同 [`draw_candidate_panel`]。
///
/// 一條候選只有編號和字，拆分與注解不進來——那是 `Tab` 查字典的事。
/// 編碼這一幀沒寫進正文的時候，它打頭，打包成緃中横，同面板那一列。
pub fn candidate_slots(cand: &Candidate) -> usize {
    // 編號一格，字各一格。
    1 + graphemes(&cand.text).count()
}

/// **這一縱裝得下幾條候選**。
///
/// 同 `candidates_across` 的竪排對偶：量的是真的候選，`[panel] page_size` 仍是
/// 上限。至少一條，擺不下就由畫那一頭切掉——一頁一條都沒有是打不了字的。
pub fn candidates_down(code: &str, cands: &[Candidate], height: u16) -> usize {
    let mut used = match code.is_empty() {
        true => 0,
        false => packed(code).len(),
    };
    let mut fits = 0;
    for cand in cands {
        // 一格空行隔開，然後編號，然後字。
        let need = 1 + candidate_slots(cand);
        if used + need > height as usize {
            break;
        }
        used += need;
        fits += 1;
    }
    fits.max(1)
}

/// Draw the strip down the 縱 beside the caret. `area` is the page.
pub fn draw_candidate_strip(
    frame: &mut Frame,
    ime: &ImeSession,
    config: &Config,
    area: Rect,
    cursor_x: u16,
    cursor_y: u16,
    show_code: bool,
) {
    let _ = cursor_y;
    if area.width < SLOT_WIDTH || area.height == 0 {
        return;
    }
    let candidates = ime.page_candidates();
    let code = match show_code {
        true => ime.display_buffer(),
        false => String::new(),
    };
    if candidates.is_empty() && code.is_empty() {
        return;
    }
    let skin = Skin::from(config);
    let ground = Style::default().bg(skin.paper()).fg(skin.text());
    let dim = ground.fg(skin.helper());
    let chosen = Style::default()
        .bg(skin.highlight())
        .fg(skin.on_highlight());
    let highlight = ime.highlight();

    // 左邊那一縱；擺不下就翻到右邊去。
    let x = match cursor_x.checked_sub(SLOT_WIDTH) {
        Some(x) if x >= area.x => x,
        _ => (cursor_x + SLOT_WIDTH).min(area.x + area.width.saturating_sub(SLOT_WIDTH)),
    };

    // 一格一格排下去：編碼打頭，然後每條候選「空一格、編號、字」。
    let mut slots: Vec<(String, Style)> = Vec::new();
    for piece in packed(&code) {
        slots.push((piece, dim));
    }
    for (i, cand) in candidates.iter().enumerate() {
        if !slots.is_empty() {
            slots.push((String::new(), ground));
        }
        // The highlighted candidate is one piece of 金, its number included.
        let (mark, style) = match i == highlight {
            true => (chosen, chosen),
            false => (dim, ground),
        };
        slots.push((index_mark(&config.panel.markers, i), mark));
        for g in graphemes(&cand.text) {
            slots.push((g.to_string(), style));
        }
    }

    let buf = frame.buffer_mut();
    // 整縱先鋪成面板的紙，蓋住底下那一縱稿子——同橫排那一條先把那一行擦乾淨。
    for y in area.y..area.y + area.height {
        for dx in 0..SLOT_WIDTH {
            if let Some(cell) = buf.cell_mut((x + dx, y)) {
                cell.set_symbol(" ").set_style(ground);
            }
        }
    }
    for (slot, (symbol, style)) in slots.iter().enumerate() {
        let y = area.y + slot as u16;
        if y >= area.y + area.height {
            break;
        }
        put_slot_right(buf, x, y, symbol, *style);
    }
}
