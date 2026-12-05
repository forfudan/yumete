//! Where the fences are, and their code in colour (#420).
//!
//! The block scan already says which lines are code; what it does not say is
//! where one fence ends and the next begins, or what language each is in. This
//! reads that off the fence lines themselves, once per revision, and parses each
//! fence's body once per *content* — an edit in chapter three does not reparse
//! the snippet in chapter one, only find it again.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use super::*;
use crate::code::Language;
use crate::markdown::{Block, Span};

/// A fence longer than this is drawn in the fence's one colour. A snippet in a
/// manuscript is dozens of lines; a pasted data file is not something anyone
/// reads by its colours, and parsing it on every edit is not free.
const LONGEST: usize = 5_000;

/// **整份是代碼的檔，大過這個就不建樹**（否則一個 3.91 GB 的 JSON 開進來佔 40 GB）。
///
/// 上色那條路的代價量過：`361 MB` 的 JSON，關掉上色峰值 1165 MB，開着 3526 MB——
/// **檔案本身的 6.5 倍**，而且三份都是整份的：逐行切出來的 `Vec<String>`、接回去的
/// `source`，和 tree-sitter 整份解析出來的那棵樹。#423 讓這一類檔不受行數的閘，
/// 理由是「留樹 ＋ 窗口查詢 ＋ 增量解析，多長都染得起」——那三件事省的是**每按一鍵**的時間，不是**一份**的記憶體，而那一份是線性的。
///
/// 16 MiB：這個倉最大的源碼檔是 1.2 MB，所以没有一份真的代碼碰得到它；碰得到的是
/// 貼進來的數據檔，而那一種「没人靠顏色讀」（同 [`LONGEST`] 那一條的理由）。
const BIGGEST: usize = 16 * 1024 * 1024;

/// Enough parsed fences to cover several open chapters without growing for as
/// long as the session runs.
///
/// Warning: **Counted in lines as well as in entries** ([`HELD`]). This cache was
/// designed for *fences* — a snippet in a manuscript, a dozen lines — and 256
/// of those is nothing. Then whole code files started coming through the same
/// door (#420), where one entry can be five thousand lines of spans; 256 of
/// **those** is not a cache, it is a leak with a lid on it.
const KEPT: usize = 256;

/// …and the lines those entries may add up to, whichever fills first.
///
/// A line's runs are a `Vec<Span>` — a handful of spans at 32 bytes each — so
/// fifty thousand lines is some ten megabytes, and it holds ten of the biggest
/// files the cap above ([`LONGEST`]) lets in.
const HELD: usize = 50_000;

/// One fence: the line that opens it, the line that closes it if anything
/// does, and the language its info string names.
#[derive(Debug, Clone, Copy)]
pub(super) struct Fence {
    open: usize,
    close: Option<usize>,
    language: Option<Language>,
}

type Lines = Rc<Vec<Vec<Span>>>;

/// **一份整個是代碼的檔，解析出來的那棵樹**（#423）。
///
/// Warning: **樹要留着，這是整條的前提。** 每叫一次 `code::highlight` 解析一次
/// 的話，滾一屏也付一次全份解析——量過 20,368 行的 `lib.rs` 是 50 毫秒。
/// 留着它，滾屏只剩一次窗口查詢（0.06 毫秒），改一個字只剩一次增量解析
/// （0.7 毫秒）。
struct Held {
    buffer: u64,
    revision: u64,
    language: Language,
    /// 解析用的那一份正文（`lines` 接起來，每行帶一個換行）。
    source: String,
    lines: Vec<String>,
    tree: tree_sitter::Tree,
}

/// **How much of a Typst manuscript is parsed as one**.
///
/// tree-sitter reparses an edit in time that grows with how many nodes sit
/// side by side under the root, wherever the edit is — and a manuscript is
/// thousands of paragraphs side by side: 3.3 ms a keystroke on a 1.6 MB book,
/// the same at its head and at its foot (a flat Rust file of 40,000 functions
/// is 12.6 ms). So the manuscript is cut at paragraph breaks into pieces of
/// about this size, each with a tree of its own, parsed when its lines are
/// first drawn.
const PIECE: usize = 64 * 1024;

/// One stretch of a Typst manuscript with a tree of its own ([`PIECE`]).
struct Piece {
    first: usize,
    lines: usize,
    tree: Option<tree_sitter::Tree>,
    /// The tree was `Tree::edit`ed for the text and wants reparsing.
    stale: bool,
    /// Its first reading has been looked at for something left open.
    checked: bool,
    /// It was joined because the scanner stopped allowing a cut inside it —
    /// a raw block or a comment opened for a moment — and is cut again once
    /// it allows one ([`Editor::recut`]).
    regrown: bool,
}

/// A Typst manuscript as [`Piece`]s, for its colours.
struct Pieces {
    buffer: u64,
    revision: u64,
    /// The whole text, as the rope holds it.
    text: String,
    /// Where each line of `text` begins ([`crate::code::line_starts`]).
    starts: Vec<usize>,
    /// In order, covering lines `0..` as far as anything has been drawn.
    pieces: Vec<Piece>,
}

impl Pieces {
    /// A piece's bytes in `text`.
    fn bytes(&self, piece: &Piece) -> (usize, usize) {
        let from = self.starts[piece.first];
        let to = self
            .starts
            .get(piece.first + piece.lines)
            .copied()
            .unwrap_or(self.text.len());
        (from, to)
    }

    /// **The text was edited** — `edit` in this text's bytes, before `text`
    /// and `starts` are replaced — and now has `lines_now` lines. The piece
    /// it lands in takes it into its tree and reparses when next drawn; an
    /// edit over several pieces joins them, to be read afresh; the pieces
    /// after it move; an edit past the end of what is cut drops what it
    /// reaches, to be cut again.
    fn edited(&mut self, edit: &tree_sitter::InputEdit, lines_now: usize) {
        let delta = lines_now as isize - self.starts.len() as isize;
        let line_of = |byte: usize| {
            self.starts
                .partition_point(|&s| s <= byte)
                .saturating_sub(1)
        };
        let (top, bottom) = (line_of(edit.start_byte), line_of(edit.old_end_byte));
        let covered = self.pieces.last().map_or(0, |p| p.first + p.lines);
        let Some(a) = self.pieces.iter().position(|p| p.first + p.lines > top) else {
            return;
        };
        let b = self
            .pieces
            .iter()
            .rposition(|p| p.first <= bottom)
            .unwrap_or(a)
            .max(a);
        let first = self.pieces[a].first;
        let end = (self.pieces[b].first + self.pieces[b].lines) as isize + delta;
        if bottom >= covered || end <= first as isize {
            self.pieces.truncate(a);
            return;
        }
        let tree = match a == b {
            true => {
                let from = self.starts[first];
                let local = tree_sitter::InputEdit {
                    start_byte: edit.start_byte - from,
                    old_end_byte: edit.old_end_byte - from,
                    new_end_byte: edit.new_end_byte - from,
                    start_position: tree_sitter::Point::new(
                        edit.start_position.row - first,
                        edit.start_position.column,
                    ),
                    old_end_position: tree_sitter::Point::new(
                        edit.old_end_position.row - first,
                        edit.old_end_position.column,
                    ),
                    new_end_position: tree_sitter::Point::new(
                        edit.new_end_position.row - first,
                        edit.new_end_position.column,
                    ),
                };
                self.pieces[a].tree.take().map(|mut tree| {
                    tree.edit(&local);
                    tree
                })
            }
            false => None,
        };
        let stale = tree.is_some();
        let regrown = a != b || self.pieces[a].regrown;
        let joined = Piece {
            first,
            lines: end as usize - first,
            tree,
            stale,
            checked: true,
            regrown,
        };
        self.pieces.splice(a..=b, [joined]);
        for piece in &mut self.pieces[a + 1..] {
            piece.first = (piece.first as isize + delta) as usize;
        }
    }
}

/// 一次畫多少行。
///
/// 一屏撐死幾十行，所以一塊蓋得住一屏；而塊越大，跨過邊界重查的次數越少。量過
/// 五十行一窗是 0.06 毫秒，一百二十八行也還在零點幾毫秒。
const CHUNK: usize = 128;

#[derive(Default)]
pub(super) struct CodeCache {
    /// Buffer, revision and syntax the fences were read for.
    key: Option<(u64, u64, u8)>,
    fences: Rc<Vec<Fence>>,
    /// This revision's answers, by opening line.
    by_open: HashMap<usize, Lines>,
    /// Every revision's answers, by what the fence says.
    by_text: HashMap<u64, Lines>,
    /// How many lines of spans `by_text` is holding.
    held: usize,
    /// 整份代碼檔那棵樹，和它是哪一版的（#423）。
    whole: Option<Held>,
    /// 這一版已經畫過的那幾塊，按塊號（#423）。換一版就清。
    by_chunk: HashMap<usize, Lines>,
    /// A Typst manuscript's pieces and their trees.
    typst: Option<Pieces>,
    /// This revision's Typst colours, by chunk.
    typst_chunks: HashMap<usize, Lines>,
}

impl Editor {
    /// Whether fenced code is coloured by its grammar (`:view-code`).
    pub fn code_colours(&self) -> bool {
        self.code_colours
    }

    /// **一行長過這個就不上色**。
    ///
    /// 不取 vim `synmaxcol` 的 3000：vim 那一道閘管的是**代碼上的語法著色**，而
    /// 這一道還連着記號的藏與不藏、腳註的上標、分詞的著色——正是散文靠的那幾樣。
    /// 3000 字在這個編輯器裏不是壓縮過的 `.js`，是一段寫得長的散文，取它的話一段
    /// 3371 字的中文就靜靜地不再上色、`**粗**` 也不再收起來。
    ///
    /// 這個數是量出來的。扣掉啓動基線，每幀多花的時間：
    ///
    /// | 一行多少字 | 每幀多花 |
    /// | --- | --- |
    /// | 4 千 | 2 ms |
    /// | 2 萬 | 4 ms |
    /// | 5 萬 | 7 ms |
    /// | 10 萬 | 12 ms |
    /// | 50 萬 | 52 ms |
    /// | 150 萬 | 152 ms |
    ///
    /// 五萬字是「幾十頁擠成一段」，[`crate::motion`] 那頭的 `WORD_WINDOW_LINE` 用同
    /// 一句話說過它不是稿子裏有的東西；到這裏為止每幀七毫秒，而這道閘本來要攔的那
    /// 一種（一行一百五十萬字）照舊攔得住。記號擺得很密的行會比這張表貴（量過一行
    /// 每五十字一對 `**` 的，10 萬字 165 ms），那種行調 `:view-long-line` 就是。
    ///
    /// Warning: **數的是字，不是列。** 問這一句不許造字串（見
    /// `Self::line_is_too_long`），而一行的列寬要逐字量，正好是這道閘要省的那筆
    /// 賬。Warning: 界面上那幾則文案說的是「列數」，與這裏對不上。
    pub const LONG_LINE: usize = 50_000;

    /// 那個門槛，`None` ＝没有上限。
    pub fn long_line(&self) -> Option<usize> {
        self.long_line
    }

    pub fn set_long_line(&mut self, upto: Option<usize>) {
        self.long_line = upto;
        // **走這道閘的備忘，四份一起忘**。
        //
        // Warning: 只忘兩份（記號與代碼）、另兩份（分詞與標點）靠「那道閘擺在備忘
        // 查詢**之前**」的話，就成了「兩份靠順序、兩份靠清空」，而讀代碼的人看見
        // 清空這一句，自然以為把閘擺在查詢後面也行。
        // 門槛是一個設置，動一次就這麼一下，四份全忘最便宜也最說得清。
        self.markup_memo.forget();
        self.segment_memo.forget();
        self.note_memo.forget();
        self.code_cache.borrow_mut().by_chunk.clear();
        self.code_cache.borrow_mut().typst_chunks.clear();
    }

    /// **這一行長得超過門槛了嗎**——超了就一個記號都不算。
    ///
    /// Warning: **一個字一個字數，不造字串**：這一句每幀每行要問一次，而它存在的
    /// 理由就是「那一行太長」——為了問這一句把整行拷一份是自己把自己抵消掉。
    /// `rope.line(n)` 是一個切片，`len_chars` 是 O(log n)。
    pub(super) fn line_is_too_long(&self, line: usize) -> bool {
        let Some(upto) = self.long_line else {
            return false;
        };
        let rope = self.current_buffer().rope();
        line < rope.len_lines() && rope.line(line).len_chars() > upto
    }

    /// Colour fenced code by its grammar, or draw it in the fence's one colour.
    pub fn set_code_colours(&mut self, on: bool) {
        self.code_colours = on;
    }

    /// The coloured runs of code on `line`, if it is a line inside a fence
    /// whose language this build can parse. Empty otherwise — including on the
    /// fence lines themselves, which are Markdown's, not the code's.
    pub(super) fn code_line(&self, line: usize) -> Vec<Span> {
        if !self.code_colours || !self.markup_visible() {
            return Vec::new();
        }
        let fences = self.fences();
        let at = fences.partition_point(|f| f.open < line);
        let Some(fence) = at.checked_sub(1).map(|i| fences[i]) else {
            return Vec::new();
        };
        if fence.close.is_some_and(|close| line >= close) {
            return Vec::new();
        }
        let Some(language) = fence.language else {
            return Vec::new();
        };
        let end = fence
            .close
            .unwrap_or(self.current_buffer().rope().len_lines());
        let body = self.parsed(fence.open, fence.open + 1..end, language);
        body.get(line - fence.open - 1).cloned().unwrap_or_default()
    }

    /// The coloured runs of `line` in a file that is code from top to bottom.
    ///
    /// Warning: **這一支走的是另一條路**（#423）。圍欄裏那幾行是幾十行，整份解析
    /// 一次就完了；一份兩萬行的源碼不是——所以這一條**留着樹**、**只查看得見的
    /// 那一塊**、**改一個字走增量**。三件湊起來一次按鍵 0.8 毫秒（整份解析是 75
    /// 毫秒），所以不必按行數設閘。
    pub(super) fn code_file_line(&self, line: usize, language: Language) -> Vec<Span> {
        if !self.code_colours {
            return Vec::new();
        }
        // Warning: **先確認手上那棵樹就是這個檔這一版的**。`by_chunk` 只按
        // 「第幾塊」記，**不記是哪個檔**——所以從 `build.rs` 切到 `sc2tc.py`，
        // 第 0 塊早就在裏頭了，不先確認的話命中的是**上一個檔的顏色**，而
        // `hold_the_tree` 連叫都没叫到，那一格於是永遠不清。
        //
        // 放在前面不貴：同一個檔同一版的時候 `hold_the_tree` 就是三個比較。
        // **一塊裏有一條過長的行，整塊就不上色**。
        //
        // Warning: **按行攔攔不住這筆賬。** `markup_runs` 那頭的閘只丟掉**那一條長行
        // 自己**的跨度，而旁邊一條短行照樣叫整塊的解析與上色，而那一塊的字節範圍蓋
        // 着長行——只按行攔的話一行五萬字的 `.rs` 每幀多花 42 毫秒，20 萬字 165 毫秒，線性，
        // 每千字約 0.8 毫秒。改一個字 `by_chunk` 全清，所以那一筆每次編輯都要再付。
        //
        // Warning: **擺在 `hold_the_tree` 前面，而且不進緩存。** 兩件事各有理由：
        // ① 整塊不上色的時候那棵樹根本用不着，而整檔解析正是剩下那 80 毫秒；
        // ② `by_chunk` 不記是哪個檔（見下面 #423 那一段），往裏塞一個空的就等於替
        //    下一個檔記下「這一塊没有顏色」。所以這一枝一個字都不記，每次重問——問
        //    的是 128 次 `len_chars`（`rope.line(n)` 是切片，不造字串），一幀下來幾
        //    千次 O(log n)，量不出來。
        //
        // 代價寫明：那一塊裏的短行（最多 127 條）跟着没有顏色。另一條路是把長行的
        // 字節從查詢範圍裏摘出去，那要按行拆範圍，而跨行的構造（跨行字串、塊註釋）
        // 會跟着判錯，所以取這一條。
        let chunk = line / CHUNK;
        let gated = self.long_line.is_some()
            && (chunk * CHUNK..(chunk + 1) * CHUNK).any(|row| self.line_is_too_long(row));
        if gated {
            return Vec::new();
        }
        self.hold_the_tree(language);
        if let Some(found) = self.code_cache.borrow().by_chunk.get(&chunk) {
            return found.get(line - chunk * CHUNK).cloned().unwrap_or_default();
        }
        let mut cache = self.code_cache.borrow_mut();
        let Some(held) = cache.whole.as_ref().filter(|h| h.language == language) else {
            return Vec::new();
        };
        let rows = chunk * CHUNK..(chunk + 1) * CHUNK;
        let painted: Lines = Rc::new(crate::code::paint(
            language,
            &held.source,
            &held.tree,
            &held.lines,
            rows,
        ));
        cache.by_chunk.insert(chunk, painted.clone());
        painted
            .get(line - chunk * CHUNK)
            .cloned()
            .unwrap_or_default()
    }

    /// **The colours of a line of a Typst manuscript, from its syntax tree**,
    /// or `None` where the tree does not speak and the block
    /// scanner's runs keep the colour: `:view-code` off, `:markup off`, a
    /// file past `BIGGEST`, a chunk with a line past `:view-long-line`.
    ///
    /// Only the colour comes from here. Which lines are prose and which are
    /// code, what 所見即所得 hides, `:render`, ruby, the wrap and the cursor's
    /// questions stay with [`Editor::markup_line_in`]: a manuscript is still
    /// read as one, and the tree only says what each token is.
    ///
    /// The manuscript is parsed in `Piece`s, each when its lines are first
    /// drawn and again, incrementally, when an edit lands in it.
    pub fn typst_colours(&self, line: usize) -> Option<Vec<Span>> {
        if self.current_buffer().syntax() != crate::syntax::Syntax::Typst
            || !self.code_colours
            || !self.markup_visible()
            || self.current_buffer().rope().len_bytes() > BIGGEST
        {
            return None;
        }
        let chunk = line / CHUNK;
        // A chunk painted this revision passed the gate below when it was.
        self.hold_the_pieces();
        if let Some(found) = self.code_cache.borrow().typst_chunks.get(&chunk) {
            return Some(found.get(line - chunk * CHUNK).cloned().unwrap_or_default());
        }
        let gated = self.long_line.is_some()
            && (chunk * CHUNK..(chunk + 1) * CHUNK).any(|row| self.line_is_too_long(row));
        if gated {
            return None;
        }
        let total = self.current_buffer().rope().len_lines();
        let rows = chunk * CHUNK..((chunk + 1) * CHUNK).min(total);
        let mut painted: Vec<Vec<Span>> = Vec::with_capacity(rows.len());
        let mut row = rows.start;
        while row < rows.end {
            let at = self.ready_piece(row)?;
            let cache = self.code_cache.borrow();
            let pieces = cache.typst.as_ref()?;
            let piece = &pieces.pieces[at];
            let tree = piece.tree.as_ref()?;
            let (from, to) = pieces.bytes(piece);
            let local: Vec<usize> = pieces.starts[piece.first..piece.first + piece.lines]
                .iter()
                .map(|&start| start - from)
                .collect();
            let upto = rows.end.min(piece.first + piece.lines);
            painted.extend(crate::code::paint_typst(
                &pieces.text[from..to],
                tree,
                &local,
                row - piece.first..upto - piece.first,
            ));
            row = upto;
        }
        let painted: Lines = Rc::new(painted);
        self.code_cache
            .borrow_mut()
            .typst_chunks
            .insert(chunk, painted.clone());
        Some(
            painted
                .get(line - chunk * CHUNK)
                .cloned()
                .unwrap_or_default(),
        )
    }

    /// **Bring the pieces up to this revision**: the same buffer edited is the
    /// same pieces, with the one the edit landed in marked for reparsing and
    /// the ones after it moved; another buffer starts over.
    ///
    /// Warning: **the whole text is copied once an edit, the lines never.** The
    /// copy is what finds the edit ([`crate::code::what_changed`]) and what the
    /// pieces are read from; building a `String` per line, as the code files'
    /// tree does, was a millisecond and a half of every keystroke on a 1.6 MB
    /// book.
    fn hold_the_pieces(&self) {
        let buffer = self.current_buffer();
        let (id, revision) = (buffer.id(), buffer.revision());
        {
            let cache = self.code_cache.borrow();
            if cache
                .typst
                .as_ref()
                .is_some_and(|p| p.buffer == id && p.revision == revision)
            {
                return;
            }
        }
        let rope = buffer.rope();
        let mut text = String::with_capacity(rope.len_bytes());
        for chunk in rope.chunks() {
            text.push_str(chunk);
        }
        let starts = crate::code::line_starts(&text);
        let mut cache = self.code_cache.borrow_mut();
        cache.typst_chunks.clear();
        let was = cache.typst.take().filter(|p| p.buffer == id);
        let pieces = match was {
            Some(mut was) => {
                if let Some(edit) = crate::code::what_changed(&was.text, &text) {
                    was.edited(&edit, starts.len());
                }
                was.text = text;
                was.starts = starts;
                was.revision = revision;
                was
            }
            None => Pieces {
                buffer: id,
                revision,
                text,
                starts,
                pieces: Vec::new(),
            },
        };
        cache.typst = Some(pieces);
    }

    /// **The piece `row` is in, cut, checked and parsed** — `None` when the
    /// manuscript has no such row or does not parse at all.
    ///
    /// Cut where [`Self::typst_cut_before`] allows, about [`PIECE`] bytes
    /// apart. A cut the scanner no longer allows, because an edit opened a
    /// raw block or a comment across it, joins the pieces on either side. A
    /// piece whose first reading ends inside something unclosed is read again
    /// joined to the next, where what it opened may close; after an edit it is
    /// not — a `#emph[` half typed is not a reason to reread the chapter.
    fn ready_piece(&self, row: usize) -> Option<usize> {
        let total = self.current_buffer().rope().len_lines();
        if row >= total {
            return None;
        }
        loop {
            self.cut_through(row + 1, total);
            let at = self.piece_index(row)?;
            // Every cut on either side the scanner no longer allows, joined
            // at once: one at a time would reread the growing piece each time.
            let firsts: Vec<usize> = {
                let cache = self.code_cache.borrow();
                cache
                    .typst
                    .as_ref()?
                    .pieces
                    .iter()
                    .map(|p| p.first)
                    .collect()
            };
            let mut lo = at;
            while lo > 0 && !self.typst_cut_before(firsts[lo]) {
                lo -= 1;
            }
            let mut hi = at;
            while hi + 1 < firsts.len() && !self.typst_cut_before(firsts[hi + 1]) {
                hi += 1;
            }
            if lo < hi {
                self.join_pieces(lo, hi, true);
                continue;
            }
            if self.recut(at, total) {
                continue;
            }
            let end = {
                let cache = self.code_cache.borrow();
                let piece = &cache.typst.as_ref()?.pieces[at];
                piece.first + piece.lines
            };
            let open_at_end = {
                let mut cache = self.code_cache.borrow_mut();
                let pieces = cache.typst.as_mut()?;
                let (from, to) = pieces.bytes(&pieces.pieces[at]);
                let source = &pieces.text[from..to];
                let piece = &mut pieces.pieces[at];
                let tree = match (piece.tree.take(), piece.stale) {
                    (Some(edited), true) => {
                        crate::code::parse(Language::Typst, source, Some(&edited))
                    }
                    (Some(tree), false) => Some(tree),
                    (None, _) => crate::code::parse(Language::Typst, source, None),
                };
                piece.stale = false;
                let open = !piece.checked
                    && tree
                        .as_ref()
                        .is_some_and(|t| crate::code::open_at_end(t, source));
                piece.checked = true;
                piece.tree = tree;
                piece.tree.as_ref()?;
                open
            };
            if open_at_end && end < total {
                self.cut_through(end + 1, total);
                self.join_pieces(at, at + 1, false);
                continue;
            }
            return Some(at);
        }
    }

    /// Cut pieces until they cover the first `rows` rows.
    fn cut_through(&self, rows: usize, total: usize) {
        loop {
            let covered = self.covered();
            if covered >= rows.min(total) {
                return;
            }
            let end = self.next_cut(covered, total);
            let mut cache = self.code_cache.borrow_mut();
            let Some(pieces) = cache.typst.as_mut() else {
                return;
            };
            pieces.pieces.push(Piece {
                first: covered,
                lines: end - covered,
                tree: None,
                stale: false,
                checked: false,
                regrown: false,
            });
        }
    }

    /// How many pieces the manuscript is cut into so far.
    #[cfg(test)]
    pub(super) fn typst_pieces(&self) -> usize {
        self.code_cache
            .borrow()
            .typst
            .as_ref()
            .map_or(0, |p| p.pieces.len())
    }

    fn covered(&self) -> usize {
        self.code_cache
            .borrow()
            .typst
            .as_ref()
            .and_then(|p| p.pieces.last().map(|l| l.first + l.lines))
            .unwrap_or(0)
    }

    fn piece_index(&self, row: usize) -> Option<usize> {
        let cache = self.code_cache.borrow();
        let pieces = &cache.typst.as_ref()?.pieces;
        let at = pieces.partition_point(|p| p.first + p.lines <= row);
        (at < pieces.len()).then_some(at)
    }

    /// Pieces `lo..=hi` become one, to be read afresh; a join for something
    /// left open is `checked: false`, so that one is read for it again.
    fn join_pieces(&self, lo: usize, hi: usize, checked: bool) {
        let mut cache = self.code_cache.borrow_mut();
        let Some(pieces) = cache.typst.as_mut() else {
            return;
        };
        if hi >= pieces.pieces.len() || lo >= hi {
            return;
        }
        let end = pieces.pieces[hi].first + pieces.pieces[hi].lines;
        pieces.pieces.drain(lo + 1..=hi);
        let piece = &mut pieces.pieces[lo];
        piece.lines = end - piece.first;
        piece.tree = None;
        piece.stale = false;
        piece.checked = checked;
        piece.regrown = checked;
        cache.typst_chunks.clear();
    }

    /// **Cut a regrown piece again**. A fence or a `/*` typed and closed a
    /// moment later joins every piece it reached, and a join that lasted until
    /// the buffer was left would take a 1 MB book from 17 pieces to one, every
    /// keystroke reparsing all of it. So a piece
    /// joined for the scanner, once it is more than twice [`PIECE`] and the
    /// scanner allows a cut inside it again, is cut where [`Self::next_cut`]
    /// would have cut it, each part to be read when its lines are drawn.
    /// Whether it was cut.
    fn recut(&self, at: usize, total: usize) -> bool {
        let (first, end) = {
            let cache = self.code_cache.borrow();
            let Some(pieces) = cache.typst.as_ref() else {
                return false;
            };
            let piece = &pieces.pieces[at];
            let (from, to) = pieces.bytes(piece);
            if !piece.regrown || to - from <= 2 * PIECE {
                return false;
            }
            (piece.first, piece.first + piece.lines)
        };
        let mut parts = Vec::new();
        let mut from = first;
        loop {
            let next = self.next_cut(from, total);
            if next >= end {
                break;
            }
            parts.push(from..next);
            from = next;
        }
        if parts.is_empty() {
            return false;
        }
        parts.push(from..end);
        let mut cache = self.code_cache.borrow_mut();
        let Some(pieces) = cache.typst.as_mut() else {
            return false;
        };
        let parts = parts.into_iter().map(|lines| Piece {
            first: lines.start,
            lines: lines.len(),
            tree: None,
            stale: false,
            checked: false,
            regrown: false,
        });
        pieces.pieces.splice(at..=at, parts);
        cache.typst_chunks.clear();
        true
    }

    /// Where the piece that starts at `from` ends: the first line at least
    /// [`PIECE`] bytes on that may begin a piece, or the end of the file.
    /// The lines that may are the block scan's ([`Self::typst_cut_before`]).
    fn next_cut(&self, from: usize, total: usize) -> usize {
        let rope = self.current_buffer().rope();
        let target = rope.line_to_byte(from) + PIECE;
        let line = match target >= rope.len_bytes() {
            true => total,
            false => {
                let line = rope.byte_to_line(target);
                line + usize::from(rope.line_to_byte(line) < target)
            }
        };
        let line = line.max(from + 1);
        if line >= total {
            return total;
        }
        self.scan_blocks();
        let cuts = self.typst_cuts.borrow();
        cuts.get(cuts.partition_point(|&cut| cut < line))
            .copied()
            .unwrap_or(total)
            .min(total)
    }

    /// **Whether a piece may begin at `line`**: after a blank line of prose,
    /// on a line the block scanner calls prose or a heading, outside any code
    /// body, at the margin, and not closing a bracket. Typst reads what comes
    /// after such a break as it reads the top of a file, so a piece parsed on
    /// its own is the document's own reading of those lines.
    ///
    /// The block scan works the lines out as it walks them, so
    /// asking is a search: the pieces ask for every line of a joined piece.
    pub(super) fn typst_cut_before(&self, line: usize) -> bool {
        if line == 0 || line >= self.current_buffer().rope().len_lines() {
            return line == 0;
        }
        self.scan_blocks();
        self.typst_cuts.borrow().binary_search(&line).is_ok()
    }

    /// **這一份裏每一個定義**，位置是**字符**（`]f`/`]c`/`mi f`）。
    ///
    /// 只在「整份是代碼」的檔上回得出東西：markdown 裏的圍欄各有各的樹，而一段
    /// 稿子裏的 `def` 不是這本書的結構。空的回空——按鍵那一頭照這個說「這裏没有」。
    ///
    /// **…and in the code fence the caret is in**: a Markdown file
    /// has code in its fences, and `mi f` inside a ```` ```rust ```` block means
    /// that function. Only the fence under the caret is read.
    pub(super) fn definitions_here(&self) -> Vec<(usize, usize, crate::code::Define)> {
        let crate::syntax::Syntax::Code(language) = self.current_buffer().syntax() else {
            let Some(fence) = self.fence_under_caret() else {
                return Vec::new();
            };
            let Some(tree) = crate::code::parse(fence.language, &fence.source, None) else {
                return Vec::new();
            };
            return crate::code::definitions(fence.language, &fence.source, &tree)
                .into_iter()
                .map(|(from, to, kind)| (fence.char_at(from), fence.char_at(to), kind))
                .collect();
        };
        if !self.code_colours {
            return Vec::new();
        }
        self.hold_the_tree(language);
        let cache = self.code_cache.borrow();
        let Some(held) = cache.whole.as_ref().filter(|h| h.language == language) else {
            return Vec::new();
        };
        let found = crate::code::definitions(language, &held.source, &held.tree);
        // 字節 → 字符。`source` 就是解析用的那一份，所以兩邊數的是同一串。
        let at = |byte: usize| held.source[..byte.min(held.source.len())].chars().count();
        found
            .into_iter()
            .map(|(from, to, kind)| (at(from), at(to), kind))
            .collect()
    }

    /// **這一份裏每一個參數/註釋**，位置是**字符**（`mi a`/`mi c`）。
    ///
    /// In a fence too, as [`Self::definitions_here`] is.
    pub(super) fn objects_here(&self, want: crate::code::Object) -> Vec<(usize, usize)> {
        let crate::syntax::Syntax::Code(language) = self.current_buffer().syntax() else {
            let Some(fence) = self.fence_under_caret() else {
                return Vec::new();
            };
            let Some(tree) = crate::code::parse(fence.language, &fence.source, None) else {
                return Vec::new();
            };
            return crate::code::objects(fence.language, &fence.source, &tree, want)
                .into_iter()
                .map(|(from, to)| (fence.char_at(from), fence.char_at(to)))
                .collect();
        };
        if !self.code_colours {
            return Vec::new();
        }
        self.hold_the_tree(language);
        let cache = self.code_cache.borrow();
        let Some(held) = cache.whole.as_ref().filter(|h| h.language == language) else {
            return Vec::new();
        };
        let found = crate::code::objects(language, &held.source, &held.tree, want);
        let at = |byte: usize| held.source[..byte.min(held.source.len())].chars().count();
        found
            .into_iter()
            .map(|(from, to)| (at(from), at(to)))
            .collect()
    }

    /// **新開的那一行，比這一行多縮幾級**（tree-sitter 縮進）。
    ///
    /// 回 `0` ＝ 和這一行一樣（照抄空白）。`closing` 是新那一行開頭已
    /// 經打出來的那個字——`}` 之類會把這個數減一。
    ///
    /// **照 helix 的 `Hybrid`**：樹只說「差幾級」，**基準是上一行真實的縮進**。它
    /// 自己的註釋寫着理由——「incomplete queries, incomplete source code &
    /// differing indentation styles」——而這三樣每一樣這裏都有。所以源碼打到一半
    /// 解析不出來的時候（實測：`fn f() {` 自己一份檔，tree-sitter 給的是
    /// `(source_file (ERROR …))`，一個 `block` 都没有），兩頭都答 0，差也是 0，
    /// 於是照抄上一行——和 `autoindent` 一字不差。
    pub(super) fn levels_to_open_at(&self, pos: usize, closing: Option<char>) -> isize {
        let crate::syntax::Syntax::Code(language) = self.current_buffer().syntax() else {
            return 0;
        };
        self.hold_the_tree(language);
        let cache = self.code_cache.borrow();
        let Some(held) = cache
            .whole
            .as_ref()
            .filter(|h| h.buffer == self.current_buffer().id() && h.language == language)
        else {
            return 0;
        };
        // 樹是按**字節**數的，而這一頭數字符。
        let rope = self.current_buffer().rope();
        let at = pos.min(rope.len_chars());
        let byte = rope.char_to_byte(at).min(held.source.len());
        let line = rope.char_to_line(at);
        // 算的是**新開的那一行**，所以門檻是光標這一行 ＋ 1。
        let here =
            crate::code::open_levels(language, &held.source, &held.tree, byte, line + 1, closing);
        // 上一行的第一個非空白——基準那一行自己開着幾級（門檻是它自己）。
        let start = rope.line_to_char(line);
        let text = crate::motion::line_text(rope, line);
        let first = text.chars().take_while(|c| c.is_whitespace()).count();
        let base_byte = rope
            .char_to_byte((start + first).min(rope.len_chars()))
            .min(held.source.len());
        let base =
            crate::code::open_levels(language, &held.source, &held.tree, base_byte, line, None);
        here as isize - base as isize
    }

    /// **vim's `=`** over lines `first` to `last`: each line's leading blanks
    /// become the levels the syntax tree opens before it, in the file's
    /// indent unit, a closing bracket a level back, as Enter works them
    /// out; empty lines stay empty. Where the tree says nothing about
    /// indents (prose, Python, a language with no rules) nothing changes and
    /// the status line says so.
    pub(super) fn reindent_lines(&mut self, first: usize, last: usize) {
        let language = match self.current_buffer().syntax() {
            crate::syntax::Syntax::Code(language) if language.reindents() => language,
            _ => {
                self.status = say!("keys.reindent-no-rules");
                return;
            }
        };
        if self.refuse_readonly() {
            return;
        }
        self.hold_the_tree(language);
        let unit = self.indent_unit("");
        let rope = self.current_buffer().rope().clone();
        let last = last.min(motion::last_line(&rope));
        let levels: Option<Vec<Option<usize>>> = {
            let cache = self.code_cache.borrow();
            cache
                .whole
                .as_ref()
                .filter(|h| h.buffer == self.current_buffer().id() && h.language == language)
                .map(|held| {
                    (first..=last)
                        .map(|line| {
                            let text = motion::line_text(&rope, line);
                            let lead = text
                                .chars()
                                .take_while(|c| matches!(c, ' ' | '\t' | '\u{3000}'))
                                .count();
                            let closing = text.chars().nth(lead)?;
                            let byte = rope
                                .char_to_byte(rope.line_to_char(line) + lead)
                                .min(held.source.len());
                            Some(crate::code::open_levels(
                                language,
                                &held.source,
                                &held.tree,
                                byte,
                                line,
                                Some(closing),
                            ))
                        })
                        .collect()
                })
        };
        let Some(levels) = levels else {
            self.status = say!("keys.reindent-no-rules");
            return;
        };
        let ending = self.current_buffer().ending().to_string();
        let lines: Vec<String> = (first..=last)
            .zip(&levels)
            .map(|(line, level)| {
                let text = motion::line_text(&rope, line);
                match level {
                    Some(level) => format!(
                        "{}{}",
                        unit.repeat(*level),
                        text.trim_start_matches([' ', '\t', '\u{3000}'])
                    ),
                    None => String::new(),
                }
            })
            .collect();
        let start = rope.line_to_char(first);
        let end = rope.line_to_char(last) + motion::line_text(&rope, last).chars().count();
        let new = lines.join(&ending);
        if rope.slice(start..end) != new.as_str() {
            self.overwrite(start, end, &new);
        }
        if last - first + 1 > 2 {
            self.status = say!("keys.reindented", last - first + 1);
        }
    }

    /// **把這一版的樹備好**——已經是這一版就什麽都不做。
    ///
    /// Warning: **改過就走增量。** 上一版的正文還在手上，掐頭去尾就看得出改了
    /// 哪一段（`code::what_changed`），`Tree::edit` 吃下去再解析一遍是 0.7 毫
    /// 秒；從頭解析要 50 毫秒，而那是**每按一個鍵**付一次。
    fn hold_the_tree(&self, language: Language) {
        let buffer = self.current_buffer();
        // **太大就一棵樹都不建**（[`BIGGEST`]）。擺在最前面，因為底下每一句都是
        // 整份的：`lines`、`source`、那棵樹，三份都按檔案大小走。
        if buffer.rope().len_bytes() > BIGGEST {
            let mut cache = self.code_cache.borrow_mut();
            // 手上那一棵也放掉：檔案是會長大的（`:e!` 重讀、貼一大塊進來），而留着
            // 一棵舊樹就是留着一張對不上號的顏色表。
            cache.whole = None;
            cache.by_chunk.clear();
            return;
        }
        let (id, revision) = (buffer.id(), buffer.revision());
        {
            let cache = self.code_cache.borrow();
            if cache
                .whole
                .as_ref()
                .is_some_and(|h| h.buffer == id && h.revision == revision && h.language == language)
            {
                return;
            }
        }
        let rope = buffer.rope();
        let lines: Vec<String> = (0..rope.len_lines())
            .map(|l| {
                let mut text = rope.line(l).to_string();
                while text.ends_with('\n') || text.ends_with('\r') {
                    text.pop();
                }
                text
            })
            .collect();
        let source = crate::code::joined(&lines);
        let mut cache = self.code_cache.borrow_mut();
        // 同一個檔、同一種語言，只是版本新了：拿上一棵樹走增量。
        let was = cache
            .whole
            .take()
            .filter(|h| h.buffer == id && h.language == language);
        // **手上那一棵已經不算數了，畫過的那幾塊也就不算數**——擺在這裏而不是
        // 擺在最後，因為下面那一句解析失敗會直接 `return`，而那時候
        // `cache.whole` 已經被 `take` 走了：留着舊的 `by_chunk` 就是一張没有樹
        // 的顏色表，下一次查還會命中它。
        cache.by_chunk.clear();
        let tree = match was {
            Some(held) => match crate::code::what_changed(&held.source, &source) {
                Some(edit) => {
                    let mut edited = held.tree;
                    edited.edit(&edit);
                    crate::code::parse(language, &source, Some(&edited))
                }
                // 一個字都没改（換了 revision 卻同一份正文——撤銷回原處就是）。
                None => Some(held.tree),
            },
            None => crate::code::parse(language, &source, None),
        };
        let Some(tree) = tree else { return };
        cache.whole = Some(Held {
            buffer: id,
            revision,
            language,
            source,
            lines,
            tree,
        });
    }

    /// **How long the code under the cursor is, when that is why it has no
    /// colours** — `(lines, the cap)`, and `None` when nothing is wrong.
    ///
    /// Warning: The cap exists (parsing runs on every edit, so a pasted data file
    /// would be re-parsed per keystroke), but a cap that says nothing reads as
    /// a broken feature: 「顏色到這裏就没了」. `:view-code` asks this, so the
    /// question 「why is this not coloured」 has an answer where a reader would
    /// look for it.
    pub(super) fn code_too_long_here(&self) -> Option<(usize, usize)> {
        if !self.code_colours {
            return None;
        }
        let line = self.cursor_line();
        let rope = self.current_buffer().rope();
        let long = |n: usize| (n > LONGEST).then_some((n, LONGEST));
        // Warning: **整份是代碼的檔没有這個閘**（#423）：它走留樹
        // ＋窗口查詢＋增量解析那一條，多長都染得起。閘只剩給稿子裏貼的那一段
        // ——那一種是整份解析的，而一份貼進來的數據檔没人靠顏色讀。
        if matches!(
            self.current_buffer().syntax(),
            crate::syntax::Syntax::Code(_)
        ) {
            return None;
        }
        let fences = self.fences();
        let at = fences.partition_point(|f| f.open < line);
        let fence = at.checked_sub(1).map(|i| fences[i])?;
        if fence.close.is_some_and(|close| line >= close) || fence.language.is_none() {
            return None;
        }
        let end = fence.close.unwrap_or(rope.len_lines());
        long(end.saturating_sub(fence.open + 1))
    }

    /// The parsed runs of `range`, from this revision's cache (under `key`),
    /// the content cache, or the parser — in that order.
    fn parsed(&self, key: usize, range: std::ops::Range<usize>, language: Language) -> Lines {
        if let Some(found) = self.code_cache.borrow().by_open.get(&key) {
            return found.clone();
        }
        let rope = self.current_buffer().rope();
        let lines: Vec<String> = range
            .map(|l| {
                let mut text = rope.line(l).to_string();
                while text.ends_with('\n') || text.ends_with('\r') {
                    text.pop();
                }
                text
            })
            .collect();
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (language, &lines).hash(&mut hasher);
        let text = hasher.finish();

        let mut cache = self.code_cache.borrow_mut();
        let body = match cache.by_text.get(&text) {
            Some(found) => found.clone(),
            None => {
                let body: Lines = Rc::new(match lines.len() > LONGEST {
                    true => vec![Vec::new(); lines.len()],
                    false => crate::code::highlight(language, &lines),
                });
                if cache.by_text.len() >= KEPT || cache.held >= HELD {
                    cache.by_text.clear();
                    cache.held = 0;
                }
                cache.held += body.len();
                cache.by_text.insert(text, body.clone());
                body
            }
        };
        cache.by_open.insert(key, body.clone());
        body
    }

    /// **Whether the caret is in the body of a code fence that names a language
    /// this editor can parse** — where `mi f`/`mi a`/`mi c`/`mi t` reach.
    pub(super) fn in_a_code_fence(&self) -> bool {
        self.fence_body_under_caret().is_some()
    }

    /// The fence whose body the caret is in, if it names a language.
    fn fence_body_under_caret(&self) -> Option<(Fence, usize)> {
        if !self.code_colours || self.writes_code() {
            return None;
        }
        let line = self.cursor_line();
        let fences = self.fences();
        let at = fences.partition_point(|f| f.open < line);
        let fence = at.checked_sub(1).map(|i| fences[i])?;
        let end = fence
            .close
            .unwrap_or(self.current_buffer().rope().len_lines());
        (fence.language.is_some() && line < end).then_some((fence, end))
    }

    /// That fence's body as one source, with a way back from its byte offsets
    /// to the document's characters.
    fn fence_under_caret(&self) -> Option<FenceSource> {
        let (fence, end) = self.fence_body_under_caret()?;
        let rope = self.current_buffer().rope();
        let lines: Vec<String> = (fence.open + 1..end)
            .map(|l| {
                let mut text = rope.line(l).to_string();
                while text.ends_with('\n') || text.ends_with('\r') {
                    text.pop();
                }
                text
            })
            .collect();
        // Warning: **Back through lines, not by counting characters** — the source
        // joins lines with `\n`, the document may end them with `\r\n`, and a
        // count from the top would drift a character a line.
        let starts = (fence.open + 1..end)
            .map(|l| rope.line_to_char(l))
            .collect();
        Some(FenceSource {
            language: fence.language?,
            source: crate::code::joined(&lines),
            starts,
        })
    }

    /// **The syntax tree the caret stands in** (helix's tree keys): a code file's, held as for its colours, or the fenced
    /// block's, parsed for the asking. `None` in prose.
    pub(super) fn tree_here(&self) -> Option<TreeHere> {
        if let crate::syntax::Syntax::Code(language) = self.current_buffer().syntax() {
            self.hold_the_tree(language);
            let cache = self.code_cache.borrow();
            let held = cache.whole.as_ref().filter(|h| h.language == language)?;
            let rope = self.current_buffer().rope();
            let starts = (0..held.lines.len())
                .map(|l| rope.line_to_char(l))
                .collect();
            return Some(TreeHere::new(
                held.tree.clone(),
                held.source.clone(),
                starts,
            ));
        }
        let fence = self.fence_under_caret()?;
        let tree = crate::code::parse(fence.language, &fence.source, None)?;
        Some(TreeHere::new(tree, fence.source, fence.starts))
    }

    /// The language of the fenced block the caret stands in, if it names one.
    pub(super) fn fence_language_here(&self) -> Option<Language> {
        self.fence_under_caret().map(|fence| fence.language)
    }

    /// Every fence in the buffer, in order — read once per revision.
    fn fences(&self) -> Rc<Vec<Fence>> {
        let buffer = self.current_buffer();
        let key = (buffer.id(), buffer.revision(), buffer.syntax().tag());
        if self.code_cache.borrow().key == Some(key) {
            return self.code_cache.borrow().fences.clone();
        }
        let rope = buffer.rope();
        let mut fences: Vec<Fence> = Vec::new();
        // The character that opened the fence being walked, if one is.
        let mut open: Option<char> = None;
        for line in 0..rope.len_lines() {
            if !matches!(self.block_of(line), Block::Code { .. }) {
                // A fence the scan says ended — at a conflict, say — ended.
                open = None;
                continue;
            }
            let head: String = rope
                .line(line)
                .chars()
                .take(crate::markdown::PREFIX)
                .collect();
            let trimmed = head.trim_start();
            let mark = ['`', '~']
                .into_iter()
                .find(|&c| trimmed.starts_with(&c.to_string().repeat(3)));
            match (open, mark) {
                // Warning: **Only a fence opens a fence.** Typst's scan calls a
                // `#show` body code too, and reading its first line as an info
                // string would parse `json("a.json")` as JSON.
                (None, Some(mark)) => {
                    let info = trimmed.trim_start_matches(mark);
                    fences.push(Fence {
                        open: line,
                        close: None,
                        language: Language::from_info(info),
                    });
                    open = Some(mark);
                }
                (Some(opened), Some(closing)) if opened == closing => {
                    if let Some(last) = fences.last_mut() {
                        last.close = Some(line);
                    }
                    open = None;
                }
                _ => {}
            }
        }
        let mut cache = self.code_cache.borrow_mut();
        cache.key = Some(key);
        cache.fences = Rc::new(fences);
        cache.by_open.clear();
        cache.fences.clone()
    }
}

/// One fence's body as a parser reads it, and the way back to the page.
/// **A syntax tree, and how its bytes meet the buffer's characters**: the
/// source it was parsed from joins lines with `\n`, and each line starts at
/// a known character of the buffer.
pub(super) struct TreeHere {
    pub tree: tree_sitter::Tree,
    source: String,
    /// Where each source line starts in the buffer, in characters.
    starts: Vec<usize>,
    /// Where each source line starts in `source`, in bytes.
    line_bytes: Vec<usize>,
}

impl TreeHere {
    fn new(tree: tree_sitter::Tree, source: String, starts: Vec<usize>) -> TreeHere {
        let mut line_bytes = vec![0];
        line_bytes.extend(source.match_indices('\n').map(|(at, _)| at + 1));
        TreeHere {
            tree,
            source,
            starts,
            line_bytes,
        }
    }

    /// The buffer's character at a byte of the source.
    pub fn char_at(&self, byte: usize) -> usize {
        let byte = byte.min(self.source.len());
        let line = self
            .line_bytes
            .partition_point(|&b| b <= byte)
            .saturating_sub(1);
        let column = self.source[self.line_bytes[line]..byte].chars().count();
        self.starts.get(line).copied().unwrap_or(0) + column
    }

    /// The source's byte at a character of the buffer, clamped to the line.
    pub fn byte_at(&self, at: usize) -> usize {
        let line = self
            .starts
            .partition_point(|&s| s <= at)
            .saturating_sub(1)
            .min(self.line_bytes.len() - 1);
        let from = self.line_bytes[line];
        let to = self
            .line_bytes
            .get(line + 1)
            .map_or(self.source.len(), |next| next - 1);
        let column = at.saturating_sub(self.starts.get(line).copied().unwrap_or(0));
        let text = &self.source[from..to];
        from + text
            .char_indices()
            .nth(column)
            .map_or(text.len(), |(b, _)| b)
    }
}

struct FenceSource {
    language: Language,
    source: String,
    /// Where each body line starts in the document, in characters.
    starts: Vec<usize>,
}

impl FenceSource {
    /// A byte offset in `source`, as a character offset in the document.
    fn char_at(&self, byte: usize) -> usize {
        let before = &self.source[..byte.min(self.source.len())];
        let line = before.matches('\n').count();
        let column = before.rsplit('\n').next().unwrap_or("").chars().count();
        self.starts.get(line).copied().unwrap_or(0) + column
    }
}
