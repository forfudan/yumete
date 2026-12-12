//! How much of the markup is shown, and what is drawn in its place (#96 / #104).
//!
//! `:render` levels, the runs a line is drawn as, the folds a cell can be
//! folded into, 注音 and 平仄 above a line, the syntax a file is read with,
//! and the outline the whole document makes.

use super::*;

/// How many tables' answers a page keeps at hand: the regions it walked and
/// the bands it measured. A page shows a few tables at most.
pub(super) const REMEMBERED_TABLES: usize = 8;

/// How many rows of a turned table are measured together — see
/// [`Editor::turned_bands`].
const BAND_CHUNK: usize = 2000;

/// 一行上的若干段，每段是一對字符下標 `(起, 止)`。
///
/// 藏起來的標記、摺掉的格子尾巴、留白——都是這個形狀，而且都排過序。
type Spans = Vec<(usize, usize)>;

impl Editor {
    // ---- How much of the result is shown (Features #96 / #104) -------------

    /// How the markup is being shown.
    pub fn render(&self) -> Render {
        self.render
    }

    /// Show more or less of the result, returning what it settled on.
    ///
    /// One setting with three values rather than two switches, because the
    /// fourth combination does not exist: markers taken off the page *without*
    /// colouring would leave 「年」 with nothing to say it was ever bold —
    /// information thrown away rather than markup put aside. The code always
    /// knew this (`wysiwyg && show_markup`); this is the knowledge moved into
    /// the type, where it cannot be got wrong.
    pub fn set_render(&mut self, how: Render) -> Render {
        self.render = how;
        // **The link is made here, once** (#283). Every other dimension is
        // *assigned* the matching level and then left alone: nothing anywhere
        // else re-derives 「is a table drawn」 from 「is markup shown」, which
        // is what kept growing holes. An override afterwards stands until the
        // next `:render`, and there is nothing to un-pin because there is
        // nothing pinned.
        self.set_ruby_level(how);
        self.table_level = match how {
            Render::Off => TableLevel::Off,
            Render::Basic => TableLevel::Basic,
            Render::Full => TableLevel::Basic,
        };
        if self.table_level == TableLevel::Off {
            self.leave_table_quietly();
        }
        self.markup_memo.forget();
        self.render
    }

    /// Whether Markdown is coloured at all.
    pub fn markup_visible(&self) -> bool {
        self.render != Render::Off
    }

    /// Which block the line at `line` belongs to.
    ///
    /// Walks from the top, because a fence opened above decides what this line
    /// means. Cached, because everything on a page asks.
    pub fn block_of(&self, line: usize) -> crate::markdown::Block {
        // **One line's answer is one lookup.** Not through `blocks_through`,
        // which hands back a copy of every line above it — that way a question
        // the 縱書 page asks per line costs 11 ns near the top of 資治通鑑 and
        // 6.9 µs at line 19,883, and a page anchored down there spends 364 µs
        // a frame copying blocks nobody looked at.
        if !self.markup_visible() {
            return crate::markdown::Block::Prose;
        }
        self.scanned_block(line)
    }

    /// Which block the line at `line` is in **by what the file says**, drawn
    /// or not: [`Editor::block_of`] answers for the page, where `:render off`
    /// draws every line as prose; this one asks whether a fence is there.
    pub(super) fn scanned_block(&self, line: usize) -> crate::markdown::Block {
        self.scan_blocks();
        let key = (self.current_buffer().id(), self.current_buffer().revision());
        match self.block_cache.borrow().as_ref() {
            Some((cached, blocks, _)) if *cached == key => {
                blocks.get(line).copied().unwrap_or_default()
            }
            _ => crate::markdown::Block::default(),
        }
    }

    /// Which block each line from the top of the buffer through `last` belongs
    /// to (Feature #103).
    ///
    /// From the top, because blocks are the part of Markdown that is *not*
    /// line-local: a fence opened three paragraphs ago decides whether this
    /// line is code. The scan looks at the first few characters of each line
    /// and nothing else, so walking down to the page costs a few microseconds
    /// on a novel — unlike the inline runs, which are per character and are
    /// cached per paragraph.
    ///
    /// **For a page, never for a line** (#322). It copies the block of every
    /// line above the one asked about, so `blocks_through(l).get(l)` allocates
    /// sixty-three thousand elements to index one of them — which is what
    /// [`Editor::block_of`] is for, out of the same cache with no copy. The
    /// shape reads so much like what it means that review lets it through, so
    /// `tests/suite/one_line_one_lookup.rs` reads it out of the source rather than
    /// trusting review.
    pub fn blocks_through(&self, last: usize) -> Vec<crate::markdown::Block> {
        let buffer = self.current_buffer();
        let rope = buffer.rope();
        let lines = rope.len_lines();
        let last = last.min(lines.saturating_sub(1));
        if !self.markup_visible() {
            return vec![crate::markdown::Block::Prose; last + 1];
        }
        // Worked out once per edit, not once per frame. Blocks depend on the
        // whole document above a line, so asking per row would be quadratic — and
        // the answer only changes when the text does.
        // By **id**, never by index: closing a buffer shifts every later one
        // down, and a fresh buffer opens at revision 0 — so an index-keyed
        // entry could be handed to a different document that happens to sit
        // where the old one did, and answer for it.
        self.scan_blocks();
        let key = (buffer.id(), buffer.revision());
        if let Some((cached, blocks, _)) = self.block_cache.borrow().as_ref() {
            if *cached == key {
                return blocks[..=last.min(blocks.len() - 1)].to_vec();
            }
        }
        vec![crate::markdown::Block::Prose; last + 1]
    }

    /// Read every line's block, once per edit, into the cache.
    ///
    /// Blocks are the part of Markdown that is *not* line-local — a fence
    /// opened three paragraphs ago decides whether this line is code — so the
    /// scan is from the top, and the answer only changes when the text does.
    ///
    /// By **id**, never by index: closing a buffer shifts every later one down,
    /// and a fresh buffer opens at revision 0 — so an index-keyed entry could
    /// be handed to a different document that happens to sit where the old one
    /// did, and answer for it.
    pub(super) fn scan_blocks(&self) {
        let buffer = self.current_buffer();
        let rope = buffer.rope();
        let lines = rope.len_lines();
        let key = (buffer.id(), buffer.revision());
        if let Some((cached, _, _)) = self.block_cache.borrow().as_ref() {
            if *cached == key {
                return;
            }
        }
        if buffer.syntax() == crate::syntax::Syntax::Typst {
            self.scan_typst(key);
            return;
        }
        // A code file has no blocks: `# 註` in Python is not a heading, and a
        // ``` in a string does not open a fence.
        let code = matches!(buffer.syntax(), crate::syntax::Syntax::Code(_));
        // **A note that runs over lines** (#288): the closer of a `<!--` or
        // `%%` some line above opened and nothing has closed yet. The scanner
        // is not shown those lines — a ``` inside a note must not open a fence
        // — and the opening line is looked at whole only when it holds one of
        // the two marks, so a novel costs this a byte search a line.
        let markdown_syntax = buffer.syntax() == crate::syntax::Syntax::Markdown;
        let mut note: Option<&'static str> = None;
        let mut markdown = crate::markdown::BlockScanner::new();
        let mut blocks = Vec::with_capacity(lines);
        // The four markers are settled by the same opening characters, so a
        // merge conflict costs this walk nothing but the rare line it finds.
        let mut marks = Vec::new();
        // **Walked, not indexed** (#313). Asking the rope where line `i` starts
        // is a descent of its tree, and this asked twice a line — half the cost
        // of the whole scan, to find lines that were about to be handed over in
        // order anyway. One buffer for the openings, too: the allocation behind
        // a fresh `String` a line was the other half.
        let mut prefix = String::with_capacity(crate::markdown::PREFIX * 4);
        for (line, text) in rope.lines().enumerate() {
            // Only the line's opening is read: every decision is about that,
            // and materialising each paragraph copied the whole novel.
            let len = text.len_chars();
            // **A short line that lies in one of the rope's own chunks is read
            // where it lies**, with no copy at all: it is shorter than the
            // opening this reads, so it *is* that opening, character for
            // character. Everything else — a long paragraph, a line that
            // straddles two chunks — is copied into the one buffer.
            let head = line_head(text, len, &mut prefix);
            if let Some(kind) = crate::conflict::marker(head) {
                marks.push((line, kind, crate::conflict::label(head)));
            }
            if let Some(closer) = note.filter(|_| markdown_syntax) {
                let whole = text.to_string();
                let close = crate::markdown::comment_closes(&whole, closer);
                if let Some(at) = close {
                    let rest: String = whole.chars().skip(at + closer.chars().count()).collect();
                    note = crate::markdown::comment_left_open(&rest);
                }
                blocks.push(crate::markdown::Block::Comment { close });
                continue;
            }
            blocks.push(if code {
                crate::markdown::Block::Prose
            } else {
                markdown.feed(head, len)
            });
            // Does this line leave a note open? Only a line that holds a mark
            // is read whole, and never inside a fence or the metadata.
            if markdown_syntax && !blocks[line].is_literal() {
                // A byte search for the marks' first characters, which a
                // mark split across two of the rope's chunks cannot slip past;
                // a paragraph with neither is never copied.
                if text.chunks().any(|c| c.contains('<') || c.contains('%')) {
                    note = crate::markdown::comment_left_open(&text.to_string());
                }
            }
        }
        // **Laid over the answer, not woven into it.** A forward scan cannot
        // know whether a `<<<<<<<` ever closes, and a paragraph *about* merges
        // must not turn the rest of the chapter into somebody's side of an
        // argument. So the conflicts are assembled first — which throws the
        // unclosed ones away — and only then do their lines take the label.
        // **A table written without its outer pipes** (GFM): the scanner reads one line's opening and cannot see the
        // rule row under a bare header, so those tables are found here, after
        // the scan, where both lines are at hand. A bar in a sentence stays
        // prose: only a rule row on the next line makes a table of it.
        if markdown_syntax {
            let text_of = |i: usize| -> Option<String> {
                (i < lines)
                    .then(|| rope.line(i))
                    .filter(|l| l.chunks().any(|c| c.contains('|')))
                    .map(|l| l.to_string())
            };
            let rowish = |i: usize| {
                text_of(i)
                    .is_some_and(|l| crate::mdtable::is_row(&l) || crate::mdtable::has_bar(&l))
            };
            let mut i = 0;
            while i < blocks.len() {
                let bare_header = matches!(blocks[i], crate::markdown::Block::Prose)
                    && rowish(i)
                    && text_of(i + 1).is_some_and(|l| crate::mdtable::rule_of(&l).is_some());
                if !bare_header {
                    i += 1;
                    continue;
                }
                let mut nth = 0;
                while i < blocks.len()
                    && rowish(i)
                    && matches!(
                        blocks[i],
                        crate::markdown::Block::Prose | crate::markdown::Block::Table { .. }
                    )
                {
                    blocks[i] = crate::markdown::Block::Table { nth, inside: None };
                    nth += 1;
                    i += 1;
                }
            }
        }
        // **Display maths over several lines**, found the same
        // way as the bare tables above: after the scan, with both ends at
        // hand. Only a line holding a `$` is copied.
        if markdown_syntax {
            crate::markdown::maths_blocks(
                &mut blocks,
                false,
                |i| rope.line(i).chunks().any(|c| c.contains('$')),
                |i| {
                    rope.line(i)
                        .to_string()
                        .trim_end_matches(['\n', '\r'])
                        .to_string()
                },
            );
        }
        let conflicts = crate::conflict::assemble(marks);
        for found in &conflicts {
            for line in found.lines() {
                blocks[line] = crate::markdown::Block::Conflict(found.side_of(line));
            }
        }
        *self.block_cache.borrow_mut() = Some((key, blocks, conflicts));
        self.typst_frames.borrow_mut().clear();
        *self.typst_cuts.borrow_mut() = std::rc::Rc::new(Vec::new());
    }

    /// **The block scan of a Typst file, from where the text changed.**
    ///
    /// Walking every line on every keystroke costs 16 ms on a 660 kB book,
    /// 24 ms on a megabyte, half of it the walk and half the display-maths
    /// pass after it. So each line's answer is kept with
    /// the scanner's state at the start of every [`SCAN_STEP`]th line, and an
    /// edit is scanned from the last such line above it, on until the
    /// scanner, past the edit, stands where it stood before at the same
    /// line of the unchanged text — from there every line reads as it did,
    /// and the old answers are moved down. The display maths is found from
    /// what each line holds ([`crate::markdown::maths_facts`]), kept the same
    /// way, so that pass does not read the text.
    fn scan_typst(&self, key: (u64, u64)) {
        use crate::markdown::{Block, MATHS_BLANK, MATHS_CLOSES, MATHS_OPENS};
        let buffer = self.current_buffer();
        let rope = buffer.rope();
        let lines = rope.len_lines();
        let was = self
            .typst_scan
            .borrow_mut()
            .take()
            .filter(|s| s.buffer == key.0);
        let mut scan = TypstScan::empty(key.0, rope.clone());
        // Where to start, what was there before, and from which line on the
        // old answers may be taken again.
        let mut state = ScanState::default();
        let mut from = 0;
        let mut old = None;
        if let Some(was) = &was {
            let same = common_prefix(&was.rope, rope);
            let (old_len, new_len) = (was.rope.len_bytes(), rope.len_bytes());
            let suffix = common_suffix(&was.rope, rope, old_len.min(new_len) - same);
            // The first line the edit touched, and the last kept state at or
            // above it: what is above that line reads as it did.
            let first = rope.byte_to_line(same.min(new_len));
            let at = was
                .states
                .partition_point(|(l, _)| *l <= first)
                .saturating_sub(1);
            if let Some((start, start_state)) = was.states.get(at) {
                from = *start;
                state = start_state.clone();
                scan.raw = was.raw[..from].to_vec();
                scan.facts = was.facts[..from].to_vec();
                scan.frames = was
                    .frames
                    .iter()
                    .filter(|(l, _)| *l < from)
                    .cloned()
                    .collect();
                scan.marks = was
                    .marks
                    .iter()
                    .filter(|(l, ..)| *l < from)
                    .cloned()
                    .collect();
                scan.states = was.states[..at].to_vec();
                // From the first line that begins in the unchanged end of
                // the text on, a line is the old text's line `shift` away —
                // its line break before it unchanged too: an edit that ends
                // in one (`>>>>>>> theirs\n` typed inside `#let f2`) starts a
                // line the old text did not.
                let changed_to = new_len - suffix;
                let unchanged = rope.byte_to_line(changed_to) + 1;
                let shift = lines as isize - was.rope.len_lines() as isize;
                old = Some((was, unchanged, shift));
            }
        }
        scan_typst_lines(rope, &mut scan, from, state, old);
        let mut blocks = scan.raw.clone();
        let facts = &scan.facts;
        crate::markdown::maths_blocks_by(
            &mut blocks,
            true,
            |i| facts[i] & MATHS_OPENS != 0,
            |j| facts[j] & MATHS_BLANK != 0,
            |j| facts[j] & MATHS_CLOSES != 0,
        );
        let conflicts = crate::conflict::assemble(scan.marks.iter().cloned());
        for found in &conflicts {
            for line in found.lines() {
                blocks[line] = Block::Conflict(found.side_of(line));
            }
        }
        // Where a piece may begin ([`Self::typst_cut_before`]): after a
        // blank line of prose, on a line of prose or a heading outside any
        // bracket, at the margin and not closing one.
        let mut cuts = Vec::new();
        let mut open = scan.frames.iter().peekable();
        for line in 1..blocks.len() {
            while open.peek().is_some_and(|(l, _)| *l < line) {
                open.next();
            }
            let framed = open
                .peek()
                .is_some_and(|(l, frames)| *l == line && !frames.is_empty());
            if scan.facts[line - 1] & MATHS_BLANK != 0
                && scan.facts[line] & CUT_OPENS != 0
                && scan.facts[line] & IN_MATHS == 0
                && matches!(blocks[line - 1], Block::Prose)
                && matches!(blocks[line], Block::Prose | Block::Heading(_))
                && !framed
            {
                cuts.push(line);
            }
        }
        debug_assert_eq!(blocks.len(), lines);
        *self.block_cache.borrow_mut() = Some((key, blocks, conflicts));
        self.typst_frames.borrow_mut().clone_from(&scan.frames);
        *self.typst_cuts.borrow_mut() = std::rc::Rc::new(cuts);
        *self.typst_scan.borrow_mut() = Some(scan);
    }

    /// What a line of Typst begins inside — the brackets still open above it
    /// — or `None` for a line that begins in plain writing.
    ///
    /// A line's runs are worked out one line at a time, and a line inside
    /// `#let style(body) = { … }` reads as writing on its own: `set page(…)`
    /// says nothing about being code. The block scan has walked every line
    /// above it in order, so it says.
    pub(super) fn typst_frames(
        &self,
        line: usize,
    ) -> Option<std::rc::Rc<[crate::markdown::typst::Frame]>> {
        if self.current_buffer().syntax() != crate::syntax::Syntax::Typst {
            return None;
        }
        self.scan_blocks();
        let frames = self.typst_frames.borrow();
        let at = frames.binary_search_by_key(&line, |(l, _)| *l).ok()?;
        Some(frames[at].1.clone())
    }

    /// Whether the markup is taken off the page (所見即所得).
    pub fn wysiwyg(&self) -> bool {
        self.render == Render::Full
    }

    /// Lay readings out at the level `:render` was just set to (#283).
    ///
    /// A reading is markup like any other — though only the vertical page can
    /// show one, since that is the only layout with a column to put it in.
    ///
    /// **Assigned, not stashed.** Putting the reader's dialects aside on the
    /// way into 所見即所得 and handing them back on the way out would go stale
    /// the moment `:ruby` is typed while 所見即所得 is on: leaving it then
    /// would give back a set the reader had already replaced. With
    /// the level assigned outright there is nothing to go stale, and `:ruby`
    /// afterwards is an override that stands until the next `:render`.
    pub(super) fn set_ruby_level(&mut self, how: Render) {
        // 源碼模式: the tags are text, and nothing reads them — a word count
        // counts what is written, because that is what is on the page.
        self.ruby = match how {
            Render::Off => Dialects::NONE,
            Render::Basic | Render::Full => {
                let mut all = Dialects::NONE;
                for dialect in crate::ruby::Dialect::ALL {
                    all.insert(dialect);
                }
                all
            }
        };
        // **中階 knows the reading and does not draw it.** Laying the reading
        // out beside the base means taking the tags off the page, and taking
        // something off the page is 全's business. So 中階 keeps both: the tags where the writer typed
        // them, and a word count that knows 「錢塘」 is two 字 and `qián táng`
        // is none.
        //
        // Warning: this level must not draw them. A `:render basic` that set
        // every dialect *and* drew them would take the tags off while the
        // status line says 「標記留在畫面上」.
        self.ruby_drawn = how == Render::Full;
        // The level is assigned outright, and the brace form goes back to
        // following the file.
        self.ruby_markdown = None;
    }

    /// Which of the three levels the reading dimension is on (#283).
    ///
    /// **Computed, not stored.** The state is the pair 「is a reading known」
    /// and 「is it drawn」; a fourth field naming the sum of those could only
    /// go stale, and every dimension in #283 exists to stop exactly that.
    pub fn ruby_level(&self) -> Render {
        match (self.ruby.is_empty(), self.ruby_drawn) {
            (true, _) => Render::Off,
            (false, false) => Render::Basic,
            (false, true) => Render::Full,
        }
    }

    /// Which level the readings are on, in words — `:ruby-render` asks it, and
    /// `:ruby-render off|basic|full` answers with it too, because 「which level
    /// is this now」 and 「which level did that just set」 are one fact.
    pub(super) fn ruby_level_report(&self) -> String {
        match self.ruby_level() {
            Render::Off => say!("ruby.level-off"),
            Render::Basic => say!("ruby.level-basic"),
            Render::Full => say!("ruby.level-full"),
        }
    }

    /// `:indent off|basic|full` — how much of a paragraph's opening is drawn.
    ///
    /// **The three words, and not `:render`'s to write.**
    /// The other three dimensions are all one question — how much of the
    /// *markup* is resolved — and a master switch over them is a switch over
    /// one idea. An indent is not markup: it is how a Chinese paragraph opens,
    /// it belongs to 縱書, and Markdown is read across. So `:render` writes
    /// three and this one stands on its own, saying the same three words.
    ///
    /// [`DEFAULT_INDENT`] is what a level that draws comes to when the reader
    /// has not named a width; `:indent <數字>` is the width and leaves the
    /// level alone, because those are two questions.
    pub(super) fn set_indent_level(&mut self, how: Render) {
        self.indent = match how {
            Render::Off => 0,
            _ if self.indent > 0 => self.indent,
            _ => DEFAULT_INDENT,
        };
        self.indent_folds = how == Render::Full;
    }

    /// Which of the three levels the paragraph dimension is on (#283).
    pub fn indent_level(&self) -> Render {
        match (self.indent == 0, self.indent_folds) {
            (true, _) => Render::Off,
            (false, false) => Render::Basic,
            (false, true) => Render::Full,
        }
    }

    /// The markup to take off `line`, as char ranges within it.
    ///
    /// Empty unless 所見即所得 is on. The construct the cursor is in is never
    /// hidden, so the cursor is never inside text that is not on the screen —
    /// which is what makes every motion and every edit act on what can be seen.
    pub fn hidden_on_line(&self, line: usize) -> Spans {
        // A closed fold's first line: its text is off the page and the
        // fold's own line drawn instead.
        if let Some(all) = self.fold_head_hides(line) {
            return all.into_iter().collect();
        }
        self.hidden_unfolded(line)
    }

    /// [`Self::hidden_on_line`] as though no fold were closed on `line` —
    /// what anything worked out for a line's own text is worked out from.
    /// Which lines fold is the window's; a tab's advance or a table's bands
    /// are the text's.
    fn hidden_unfolded(&self, line: usize) -> Spans {
        // **太長的一行也不藏記號**（`:view-long-line`）。
        //
        // 和 [`Self::markup_runs`] 同一條門槛，因為是同一筆賬：這一支走
        // `readings_on_line` 與 `markdown::hidden`，兩個都把整行物化一遍。量過：
        // 一行 150 萬字的 `.txt`，只摔住 `markup_runs` 是 0.35 秒一幀，兩支都摔
        // 住是 0.04。
        //
        // 藏與不藏要**量的和畫的一致**：記號這一頭兩邊問的都是 `markup_runs`，它自
        // 己帶着同一道閘；注音那一頭的閘在 `readings_on_line` 裏（兩頭同一支）。
        //
        // Warning: **表格的襯墊不在這道閘裏面**。它是竪排自己要藏
        // 的那幾格，而頁那一頭（[`Self::markup_hidden_on_line`]）無條件藏——這裏一
        // 早返回就成了「藏了没量」，底下七十行那條規矩說的正是它。
        if self.line_is_too_long(line) {
            let mut off: Spans = self.table_slack_off_the_page(line);
            off.sort_unstable();
            return off;
        }
        // A reading that is being *laid out* is drawn beside the base, so its
        // markup comes off the page whatever `:render` says — leaving the tags
        // on would be showing the same reading twice. The 縱書 page and the
        // horizontal one both do this.
        //
        // Warning: **光標在裏面的那一組要露出源碼**，和 `**粗**` 同一條規矩
        // （[`crate::markdown::hidden`]：選區碰到的構造整個展開，近端含、遠端
        // 不含）。不露的話：一行上只有一個 ruby 詞的時候，從上一行 `j`
        // 走下來，光標落在**第一個看得見的字**上——那是 `<ruby>` 後面的
        // `immerhin`，而不是行首——於是 `i` 打進去的字跑進標籤裏面。Warning: **兩種
        // 情形畫出來一模一樣**（都是 `甲immerhin`），所以看不出來：從 `3gg` 過去
        // 是對的，從 `j` 走下來是錯的。露出源碼，位置就說得清了。
        let caret = self.selected_columns(line);
        let inside = |g: &crate::ruby::Ruby| match caret {
            Some((from, to)) => to.max(from + 1) > g.start && from <= g.end,
            None => false,
        };
        let mut off: Vec<(usize, usize)> = self
            .readings_on_line(line)
            .into_iter()
            .filter(|g| !inside(g))
            .flat_map(|g| [(g.start, g.base.0), (g.base.1, g.end)])
            .filter(|(a, b)| b > a)
            .collect();
        // Warning: **A `:diff` listing hides its markers whatever `:render` says**
        // (#499). Everywhere else the choice is real: `**` is the writer's own
        // text and `:render off` means 「show me what the file holds」. These
        // four characters are not in any file — `crate::diff::marked` wrote them a
        // moment ago to say 「this run changed」, and the colour now says the
        // same thing better. Leaving them on would be showing the report's
        // scaffolding, and the reader would be back to counting brackets.
        let always = self.current_buffer().syntax() == crate::syntax::Syntax::Diff;
        if self.wysiwyg() || always {
            let block = self.block_of(line);
            // **A conflict marker is markup too** (#249): seven brackets and
            // the space after them come off, exactly as a heading's hashes do,
            // and what is left is the one part a reader wants — whose side this
            // is. `=======` has no label, so its row goes empty, which is what
            // a divider between two halves should look like.
            //
            // Warning: **光標站上去就要露出來**。這是整支
            // `hidden_on_line` 裏**唯一**不問光標的一處——它底下那兩支都問
            // （`markdown::hidden(…, self.selected_columns(line))`、註號那一支的
            // `!Self::caret_within(…)`）。不問的後果不是看着怪，是**寫錯地方**：
            // 光標畫在 `ours` 的 `o` 上，按 `i!`，稿子裏出來的是 `!<<<<<<< ours`，
            // 而屏幕上從來没有過那七個尖括號。而且那七格光標進得去出不來——按七下
            // `l` 畫面一格不動，`wrap::position` 把它們都算在同一格上。
            if block == crate::markdown::Block::Conflict(None) {
                let text = self.current_buffer().rope().line(line).to_string();
                let brackets = text.chars().take(7).count();
                let take = brackets + usize::from(text.chars().nth(7) == Some(' '));
                if !Self::caret_within(self.selected_columns(line), 0, take) {
                    off.push((0, take));
                }
            }
            // Inside a fence nothing is markup, so nothing comes off.
            let spans = self.markup_line_in(line, block);
            off.extend(crate::markdown::hidden(&spans, self.selected_columns(line)));
            // **註號整段下頁**，`⁽¹⁾` 在 [`Self::footnote_marks_on_line`] 那頭
            // 原地補上。整段而不是只藏方括號：`[^1]` 去掉括號剩一個 `1`，貼在詞
            // 尾就和正文的數字分不開了。
            off.extend(
                self.footnote_spans(line)
                    .into_iter()
                    .filter(|(start, end, _)| !Self::caret_within(caret, *start, *end))
                    .map(|(start, end, _)| (start, end)),
            );
        }
        // Warning: **The measure and the page must hide the same characters.** This
        // is the measure's list and `markup_hidden_on_line` is the page's, and
        // 竪排's table slack has to be in both: hidden from the page alone, the
        // padding would be worked out for characters nobody draws and every
        // band would come out a few rows deep of nothing.
        off.extend(self.table_slack_off_the_page(line));
        off.sort_unstable();
        off
    }

    /// **Everything drawn on `line` that the file has no bytes for** (#248),
    /// in the order it is drawn.
    ///
    /// The mirror of [`Self::hidden_on_line`], and the general form of #210's
    /// drawn text. Three producers stand behind it and more can: the inline
    /// candidate the writer typed, the padding that squares a table up, and
    /// the notes `:view-punct` puts beside a mark that is wrong. Each run is
    /// anchored *before* one of the file's own characters and none of them is
    /// addressable — see [`crate::drawn`] for the invariant that makes that
    /// safe.
    /// The space each TAB on `line` advances over (#374).
    ///
    /// **A tab is drawn, not measured.** Its width depends on where it stands
    /// — it advances to the next stop — and every width this editor asks for
    /// is asked of a grapheme on its own, with no column in hand. So rather
    /// than teach the width table a question it cannot be asked, the advance
    /// is produced here as *drawn* text: the same door #212's padding comes
    /// through, and the caret, the wrap and the click map already read that
    /// door. They agree about a tab for free.
    ///
    /// Warning: left to the width table a tab is nothing at all:
    /// `UnicodeWidthChar::width('\t')` is `None`, so it would be zero cells
    /// and no glyph, and `dl<TAB>叭` would draw as `dl叭` — a 碼表, which is
    /// what this editor is *for*, would come out with its columns collapsed
    /// and the caret standing on a column the page does not have.
    fn tab_stops_on_line(&self, line: usize) -> Vec<crate::drawn::Run> {
        // Warning: **「這一行有製表符嗎」要先問，而且不造字串**。
        //
        // 不能先 `line_text`（一整行物化成 `String`）再 `contains('\t')`：絕大多數行
        // 一個製表符都没有，而這一支每幀每行要問一次——一行 150 萬字的檔上就是
        // 每幀一次 4.5 MB 的拷貝。rope 自己按塊存著，一塊一塊找字節不配任何內存。
        //
        // ⚠ **這一支不走長行門槛**：製表符的格寬是**量出來的位置**，不是裝飾——
        // 不畫它光標就停在一個那一頁没有的列上。一行很長的 TSV 正是這種檔。
        let stop = self.tab_stop();
        // A closed fold's first line draws the fold and none of this, so the
        // fold is not asked: these runs are the line's, and a turned table is
        // measured from them whatever this window has folded.
        let hidden = self.hidden_unfolded(line);
        // A tab a table has taken over as its separator is not indentation
        // (see [`Self::wall_columns`]) — it keeps its own single cell, exactly
        // as a `|` or a `,` does, and nothing is drawn beside it.
        let walls = self.wall_columns(line);
        // Warning: **算過就記著**。
        //
        // 這一支要把整行走一遍字簇才算得出每一個製表符的列（製表符補到哪一格，
        // 跟它前面所有字的寬度走），而折行每量一行就問一次——一屏十幾行就是十幾遍。
        // 不記的話量得出來：**47 萬字、97 個製表符的稿子 0.43 秒一幀，206 萬字、
        // 一個製表符也没有的 0.16 秒**——小四倍的檔慢兩倍多，差別全在這裏。
        //
        // 答案只跟著「正文、製表位寬、藏起來的那幾段、表格的牆」走，四樣都進指紋；
        // 光標走一步不改其中任何一樣，所以一次改動算一遍就夠。
        let stamp = super::memo::stamp((self.current_buffer().revision(), stop, &hidden, &walls));
        self.tab_memo
            .or_work_out(self.current_buffer().id(), line, stamp, || {
                // 「這一行有製表符嗎」也收進備忘裏：那一遍字节掃描不配內存，
                // 可在一行 1240 萬字的稿子上一幀仍要走好幾遍（折行每量一行就問一次）。
                if !self
                    .current_buffer()
                    .rope()
                    .line(line)
                    .chunks()
                    .any(|c| c.contains('\t'))
                {
                    return Vec::new();
                }
                self.tab_stops_worked_out(line, stop, &hidden, &walls)
            })
    }

    /// [`Self::tab_stops_on_line`] 算那一遍的那一半——只在備忘没命中的時候走。
    fn tab_stops_worked_out(
        &self,
        line: usize,
        stop: usize,
        hidden: &[(usize, usize)],
        walls: &[usize],
    ) -> Vec<crate::drawn::Run> {
        let Some(text) = self.line_text(line) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut at = 0usize;
        let mut column = 0usize;
        for g in yumete_cjk::graphemes(&text) {
            let off = hidden.iter().any(|&(a, b)| (a..b).contains(&at));
            match g {
                "\t" if !off && walls.contains(&at) => column += 1,
                "\t" if !off => {
                    // **The tab keeps its own cell and the drawing makes up
                    // the rest.** Every other width in this editor counts a
                    // tab as one, and the grid *replaces* a separator with a
                    // one-cell glyph, so a tab that measured nought would
                    // leave that glyph nowhere to stand. Drawing `room - 1`
                    // leaves the character where it was and squares the
                    // column up all the same.
                    //
                    // Anchored at the tab, so it is drawn *before* it: a caret
                    // resting on a tab stands at the left edge of the space it
                    // opens, which is where every editor puts it, and a caret
                    // on the character after has the whole advance behind it.
                    let room = yumete_cjk::tab_width_at(column, stop);
                    if room > 1 {
                        out.push(crate::drawn::Run::new(
                            at,
                            " ".repeat(room - 1),
                            crate::drawn::Ink::Tab,
                        ));
                    }
                    column += room;
                }
                _ => {
                    column += if off {
                        0
                    } else {
                        yumete_cjk::grapheme_width(g)
                    }
                }
            }
            at += g.chars().count();
        }
        out
    }

    pub fn drawn_runs_on_line(&self, line: usize) -> Vec<crate::drawn::Run> {
        use crate::drawn::{Ink, Run};
        if let Some(text) = self.fold_line(line) {
            let end = crate::zong::line_chars(self.current_buffer().rope(), line).len();
            return vec![Run::new(end, text, Ink::Fold)];
        }
        self.drawn_runs_unfolded(line)
    }

    /// What is drawn on `line` as though no fold were closed on it — what a
    /// turned table is measured from ([`Self::turned_bands`]), since which
    /// lines fold is this window's and the table's bands are not.
    pub(super) fn drawn_runs_unfolded(&self, line: usize) -> Vec<crate::drawn::Run> {
        use crate::drawn::{Ink, Run};
        let mut runs: Vec<Run> = self
            .typed_on_line(line)
            .into_iter()
            .map(|(at, text)| Run::new(at, text, Ink::Typed))
            .collect();
        runs.extend(
            self.table_padding_on_line(line)
                .into_iter()
                .map(|(at, text)| Run::new(at, text, Ink::Padding)),
        );
        runs.extend(self.tab_stops_on_line(line));
        runs.extend(self.notes_on_line(line));
        runs.extend(self.footnote_marks_on_line(line));
        runs.extend(self.diff_breaks_on_line(line));
        // Last, because it is measured against everything else on its row.
        if let Some(guess) = self.ghost_run(line, &runs) {
            runs.push(guess);
        }
        crate::drawn::compose(runs)
    }

    /// **`[^1]` 畫成 `⁽¹⁾`**。
    ///
    /// 源碼在 [`Self::hidden_on_line`] 那頭藏起來，這裏在原地畫一個印刷體的
    /// 註號——和表格摺疊畫那個 `>` 是同一條路（藏掉一段、原地立一個記號）。
    ///
    /// Warning: **只有純數字的註號換得了。** 上標數字 Unicode 齊全，上標字母不齊
    /// （`ᵠ` 有、`ᵡ` 没有），所以 `[^note]` 這種**原樣留着**——畫不出來就別畫，
    /// 半套字形比源碼更難認。
    fn footnote_marks_on_line(&self, line: usize) -> Vec<crate::drawn::Run> {
        if !self.wysiwyg() {
            return Vec::new();
        }
        let caret = self.selected_columns(line);
        self.footnote_spans(line)
            .into_iter()
            .filter(|(start, end, _)| !Self::caret_within(caret, *start, *end))
            .map(|(start, _, mark)| {
                crate::drawn::Run::new(start, mark, crate::drawn::Ink::Footnote)
            })
            .collect()
    }

    /// 這一行上每個畫得出來的註號：起、訖、以及畫成什麽。
    ///
    /// 一處算，兩處用——[`Self::hidden_on_line`] 拿它決定藏哪一段，
    /// [`Self::footnote_marks_on_line`] 拿它決定原地畫什麽。兩邊要是各算各的，
    /// 就會出現「藏了没畫」或者「畫了没藏」。
    fn footnote_spans(&self, line: usize) -> Vec<(usize, usize, String)> {
        const HIGH: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
        let rope = self.current_buffer().rope();
        if line >= rope.len_lines() {
            return Vec::new();
        }
        let text: Vec<char> = rope.line(line).chars().collect();
        let block = self.block_of(line);
        self.markup_line_in(line, block)
            .into_iter()
            .filter(|s| s.kind == crate::markdown::Kind::Footnote)
            .filter_map(|s| {
                // `[^` … `]`，末尾可能還跟一個 `:`（那是註文自己那一行）。
                let inner: String = text
                    .get(s.start..s.end)?
                    .iter()
                    .skip(2)
                    .take_while(|&&c| c != ']')
                    .collect();
                let mark: Option<String> = inner
                    .chars()
                    .map(|c| c.to_digit(10).map(|d| HIGH[d as usize]))
                    .collect();
                Some((s.start, s.end, format!("⁽{}⁾", mark?)))
            })
            .collect()
    }

    /// 光標（或選區）碰不碰得到 `start..end`——與 [`crate::markdown::hidden`]
    /// 同一條規矩：近端含、遠端不含，所以剛走出去的那一步不會讓它閃一下。
    fn caret_within(caret: Option<(usize, usize)>, start: usize, end: usize) -> bool {
        match caret {
            Some((from, to)) => to.max(from + 1) > start && from <= end,
            None => false,
        }
    }

    /// The same page as one answer per anchor — what the wrap, the caret and
    /// the click map ask.
    ///
    /// Ordered by column, so the renderer, the wrap and the mouse walk it the
    /// same way.
    pub fn drawn_on_line(&self, line: usize) -> Vec<(usize, String)> {
        crate::drawn::flat(&self.drawn_runs_on_line(line))
    }

    /// The part of what is drawn on `line` that the writer **typed**: the
    /// inline candidate, and nothing derived.
    ///
    /// The caret's own page. A run is drawn before the character it is
    /// anchored at, and a caret resting on that character stands after the
    /// candidate — you typed it — but *before* the padding that reaches from
    /// the same anchor to the pipe, and before a note about the mark there.
    /// Told apart here so [`crate::wrap`] can put the caret between them;
    /// everything else wants them as one page and asks [`Self::drawn_on_line`].
    pub fn typed_on_line(&self, line: usize) -> Vec<(usize, String)> {
        if self.fold_head(line) {
            return Vec::new();
        }
        self.candidate
            .iter()
            .filter(|&&(l, _, _)| l == line)
            .map(|(_, at, text)| (*at, text.clone()))
            .collect()
    }

    /// Whether the marks that are wrong are named on the page (#248).
    pub fn notes(&self) -> bool {
        self.notes
    }

    /// The notes drawn on `line`: what each mark there should have been.
    ///
    /// **Only what one line can answer for.** A half-width `,` among 漢字 and
    /// an English `...` are wrong wherever they stand; an unclosed 「 may be
    /// perfectly correct — Chinese typesetting opens it again at the head of
    /// each paragraph of a long quotation — and no line can see that on its
    /// own. Those stay with `:check-punct`, which reads the whole manuscript.
    /// See [`crate::punct::check_line`].
    ///
    /// **Nothing inside a fence**, where a `,` is code and right; and nothing
    /// while `:render off` asks for the file exactly as it is, which is the
    /// same rule #212's padding keeps.
    ///
    /// Kept against a hash of the line's own text, like the 平仄 beside it: a
    /// note is worked out from that line and nothing else, so it can never go
    /// stale the way a finding stored from a walk of the file does.
    ///
    /// Warning: **the long-line gate is tested before the memo, not inside the
    /// work**. `:view-long-line` is a setting, so an answer worked
    /// out under one threshold and kept under the line's own hash *would* be
    /// stale after the threshold moved — and the only thing that stops it is
    /// the order of those two lines below. Every gated producer here keeps that
    /// order; a new one must too.
    fn notes_on_line(&self, line: usize) -> Vec<crate::drawn::Run> {
        use crate::drawn::{Ink, Run};
        if !self.notes || !self.markup_visible() {
            return Vec::new();
        }
        // 標點的提示是裝飾，與標記、語法、分詞同一條門槛（`:view-long-line`）。
        if self.line_is_too_long(line) {
            return Vec::new();
        }
        if self.block_of(line).is_literal() {
            return Vec::new();
        }
        let Some(text) = self.line_text(line) else {
            return Vec::new();
        };
        let stamp = super::memo::stamp(&text);
        self.note_memo
            .or_work_out(self.current_buffer().id(), line, stamp, || {
                // The note stands **after** the mark it is about, so the page
                // reads 「what you wrote, then what it should be」 — `他說,，` —
                // and the mark itself keeps the column the cursor goes to.
                crate::punct::check_line(&text)
                    .into_iter()
                    .map(|slip| {
                        let after = slip.column + slip.written.chars().count();
                        Run::new(after, slip.wanted, Ink::Note)
                    })
                    .collect()
            })
    }

    /// Whether `|` tables are squared up as the page draws them (Feature #212).
    ///
    /// **Horizontal only.** Down a 縱 a row is one column and every character
    /// takes one cell of it, wide or narrow — so padding measured in display
    /// width, which is what squares a table up across a page, aligns nothing
    /// there.
    ///
    /// **One field, asked once** (#283). Not `markup_visible()` — a question
    /// about `:render`, answered by reaching across into another subsystem's
    /// state, where every extension grows a new hole:
    /// the `layout` term dropped, `Reach::Cursor` silently widening to the
    /// file, `PadKey` going stale across a mode switch that moves neither
    /// revision nor render. The link is made where the command runs instead —
    /// `:render off` **assigns** `TableLevel::Off` — so nothing here has to
    /// re-derive it, and nothing here can get it wrong.
    ///
    /// Whether or not `:table` was typed, though: a table in a manuscript is a
    /// table because of what it is, and the writer who most needs to see one
    /// squared up is the one editing their own documentation. That is why the
    /// question is the *level* and not [`Editor::table`] — the level is the
    /// file's, and holds in the paragraph between two tables.
    ///
    /// **竪排 squares tables up too**, by another road: a row is laid out in
    /// its bands (`zong::turned_row`), each as deep as the table's fullest
    /// cell in that column, counted in slots ([`Self::turned_bands`]). This
    /// is the switch for both.
    pub(super) fn table_padding_on(&self) -> bool {
        self.table_level != TableLevel::Off
    }

    /// Whether a table view may **open by itself** under the cursor.
    ///
    /// Not the same question as [`Self::table_padding_on`]: 竪排 squares a
    /// table up, but a table there is **read-only** by design (editing it takes
    /// `t t`) — the view is the thing that takes the keys, and a turned grid
    /// is not a grid the caret edits in place. `t t` still opens one, and
    /// turns the page flat to do it.
    pub(super) fn table_view_opens_itself(&self) -> bool {
        self.layout() == Layout::Horizontal && self.table_padding_on()
    }

    /// `t w` — **one ring of three stops**: 軟折行 → 摺起 → 全文, and round
    /// again. There is no second key over this one axis: one key, one
    /// question, three answers.
    ///
    /// **It is the 全窗表格's key and nobody else's.** In the document (`tb`
    /// mode) `t w` does not change the layout and every cell is drawn at its
    /// full length, because `tb` mode promises that no letter or symbol of the
    /// source is hidden: 基本 may add to the page and never take from it, and
    /// a reader's shortcut does not get to spend that promise. Hiding a cell's tail belongs to the place that
    /// is a table interface rather than a document.
    ///
    /// Two things follow, and both are elsewhere: the key is **not offered**
    /// outside the pane (`Editor::table_keys` — a group that lists a key it
    /// would refuse is the one thing these menus may not do), and
    /// [`Self::cell_width_now`] answers 全文 in prose whatever the switch
    /// holds.
    pub(super) fn cycle_cell_width(&mut self) {
        let want = match self.cell_width_now() {
            CellWidth::Wrap => CellWidth::Fold,
            CellWidth::Fold => CellWidth::Whole,
            CellWidth::Whole => CellWidth::Wrap,
        };
        self.set_cell_width(want);
        let cap = crate::mdtable::MAX_COLUMN.to_string();
        self.status = match want {
            CellWidth::Wrap => say!("table.wrap-on"),
            CellWidth::Fold => say!("table.folds-on", cap, crate::mdtable::FOLD_MARK),
            CellWidth::Whole => say!("table.folds-off", cap),
        };
    }

    /// Write the reader's own answer to 「太寬的格子怎麼辦」 and forget what
    /// was drawn under the old one.
    pub(super) fn set_cell_width(&mut self, want: CellWidth) {
        self.cell_folds = Some(want);
        self.pad_cache.borrow_mut().take();
    }

    /// The answer that holds where the reader is standing (#283).
    ///
    /// **Prose has no switch to read.** 源碼 and 基本 draw every cell whole,
    /// whatever `t w` was last pressed on, because neither of them may take a
    /// character off the page: in `tb` mode no letter or symbol of the source
    /// is hidden. The reader's answer is the
    /// 全窗表格's, and the grid's own answer is **軟折行** — it has the window
    /// to itself, so the tail of a long cell has somewhere to go, and a cell
    /// cut off behind a `>` is the one thing a table interface should not open
    /// with.
    pub(super) fn cell_width_now(&self) -> CellWidth {
        match self.the_pane_is_on() {
            true => self.cell_folds.unwrap_or(CellWidth::Wrap),
            false => CellWidth::Whole,
        }
    }

    /// Whether a table has the window — the only place `t w` means anything.
    ///
    /// Not [`Self::grid_has_the_pane`], which also asks whether the caret is
    /// standing on a row of it: how a cell is *drawn* is a preference about
    /// the view, and a reader who has scrolled off the rows still owns it.
    pub(super) fn the_pane_is_on(&self) -> bool {
        self.table().is_some_and(|view| view.takes_the_pane())
    }

    /// Whether the cap bites where the reader is standing.
    ///
    /// **折行 folds too.** 「Wrap」 is 「fold, and draw the tail underneath」,
    /// and only the grid can draw the second half — so on the prose page, and
    /// everywhere else that asks this question, it is the cap that answers.
    fn folds_now(&self) -> bool {
        self.cell_width_now() != CellWidth::Whole
    }

    /// Whether over-wide cells are folded (#283) — the switch, with no
    /// question about *where* the table is drawn.
    ///
    /// The grid asks this; prose has no answer of its own to give
    /// (`Self::cell_width_now`).
    pub fn cell_folds(&self) -> bool {
        self.folds_now()
    }

    /// Whether an over-wide cell is drawn **wrapped under itself** — the
    /// grid's own answer, and the first stop on `t w`'s ring.
    ///
    /// The grid asks; nothing else can answer it. See `Self::cycle_cell_width`.
    pub fn cell_wrap(&self) -> bool {
        self.cell_width_now() == CellWidth::Wrap
    }

    /// What is off the page on `line` and **will not come back for the
    /// caret** (#379): a motion steps over it rather than through it, one
    /// unseen character at a time. That is #212's own law read from the
    /// other end: if the caret may never stand in a column the page does not
    /// have, then a motion may not leave it there either.
    ///
    /// - **On a turned row, all of it**: the cell's own spaces and the markup
    ///   alike. The row is read-only and nothing on it opens under the caret
    ///   (`Self::selected_columns`), so walking it a character at a time
    ///   would stand on one unseen space or asterisk after another while the
    ///   page did not move.
    /// - **Elsewhere, only a table's slack.** The markup comes back the
    ///   moment the caret is in it — that is what 所見即所得 means — so the
    ///   caret is welcome to walk into it.
    pub fn cell_hidden_on_line(&self, line: usize) -> Vec<(usize, usize)> {
        match self.line_is_table_row(line) {
            true => self.markup_hidden_on_line(line),
            false => self.table_slack_off_the_page(line),
        }
    }

    /// Which punctuation the table on `line` is told apart by, if there is a
    /// table on it at all (#378).
    ///
    /// **The separator is a value, never a kind of file.** A Markdown table is
    /// split by `|`, a TSV by tab, a CSV by comma: all three are separators,
    /// and `tb` / `tf` draw them alike. So this is the only place that asks, and everything past it — the widths, the
    /// padding, the folding — is written once.
    ///
    /// A delimited file is read by a view that says so, and there **every**
    /// line is a row (`Bounds::WholeFile`), which is why the region is asked
    /// for rather than the line inspected. A `|` table lives inside prose, so
    /// there the line has to open with one and must not be inside a fence —
    /// a table quoted in a code block is writing *about* a table.
    pub(super) fn wall_here(&self, line: usize) -> Option<crate::mdtable::Wall> {
        if let Some(crate::editor::Separator::Delimiter(c)) =
            self.table().map(|view| view.separator)
        {
            return self
                .table_lines_at(line)
                .map(|_| crate::mdtable::Wall::Between(c));
        }
        (self.opens_a_row(line) && !self.block_of(line).is_literal())
            .then_some(crate::mdtable::Wall::Pipe)
    }

    /// Which lines the padding on `line` has to agree with.
    ///
    /// A `|` table finds its own ends by reading the rows; a delimited file
    /// has been told where they are (the whole file, usually) and has no rule
    /// row and no alignment markers — Markdown's `|---|` is Markdown's, and
    /// where there is none every column is simply left-aligned, which falls
    /// out of an empty list rather than out of a branch.
    /// Both ends of the `|` table on `line`, remembered until the buffer
    /// changes (#320).
    ///
    /// Every line in a region walks out to the same two ends, so one walk
    /// answers for all of them — and a `None` is never kept, because it says
    /// nothing about any line but the one asked.
    ///
    /// **A few tables, not one**: a 竪排 page asks every row it lays out which
    /// table it is in, and two tables on one page asked in turn would walk
    /// each of them again on every ask.
    pub(super) fn pipe_region(&self, line: usize) -> Option<crate::mdtable::Region> {
        let (id, revision) = {
            let buffer = self.current_buffer();
            (buffer.id(), buffer.revision())
        };
        if let Some((_, _, region)) = self
            .pipe_region
            .find(|(had, was, region)| (*had, *was) == (id, revision) && region.holds(line))
        {
            return Some(region);
        }
        let region = crate::mdtable::region(|i| self.line_text(i), line)?;
        // Another revision of this buffer is stale; another buffer's tables
        // are a split's, still on the screen.
        self.pipe_region
            .keep((id, revision, region.clone()), |(had, was, _)| {
                *had == id && *was != revision
            });
        Some(region)
    }

    /// The region measured for `line`, and the whole table's `(first, last)`
    /// it was cut from.
    fn padded_region(
        &self,
        line: usize,
        wall: crate::mdtable::Wall,
    ) -> Option<(crate::mdtable::Region, (usize, usize))> {
        let mut region = match wall {
            crate::mdtable::Wall::Pipe => self.pipe_region(line)?,
            crate::mdtable::Wall::Between(_) => {
                let (first, last) = self.table_lines_at(line)?;
                crate::mdtable::Region {
                    first,
                    last,
                    rule: None,
                    aligns: Vec::new(),
                    columns: 0,
                }
            }
        };
        let table = (region.first, region.last);
        // **Only what is on screen is measured** (#378) — the same window for
        // either punctuation, because both are only separators. The alignments
        // travel with the region rather than with the rows, so a table scrolled
        // past its own rule row keeps them. Flat pages only, so a screenful
        // is the terminal's height.
        let (first, last) = crate::mdtable::measured_window(
            region.first,
            region.last,
            line,
            self.page_top,
            self.page_lines,
        );
        region.first = first;
        region.last = last;
        Some((region, table))
    }

    /// The padding drawn on `line` so its table lines up (Feature #212).
    ///
    /// Empty unless the line really is a row of a `|` table — a quoted one
    /// inside a fence is writing *about* a table, and the whole editor already
    /// agrees about that.
    ///
    /// **The file is not touched.** [`crate::mdtable::format`] pads the source
    /// by display width, which is right for every other reader of it, and
    /// still leaves the page ragged: 所見即所得 takes `**` off one cell and
    /// `(url)` off another, a different number of columns from every row. So
    /// the padding that squares the *page* up is drawn rather than written,
    /// and an unformatted `|a|b|` lines up too, with the file left as it was
    /// typed.
    ///
    /// **The flat page only.** A turned table is squared up by the 縱 it is
    /// laid out in — its bands are as deep as [`Self::turned_bands`] says, and
    /// `zong::turned_row` fills each one out — so padding drawn here as well
    /// would be counted twice.
    fn table_padding_on_line(&self, line: usize) -> Vec<(usize, String)> {
        if !self.table_padding_on() || self.layout() == Layout::Vertical {
            return Vec::new();
        }
        let Some(wall) = self.wall_here(line) else {
            return Vec::new();
        };
        let buffer = self.current_buffer();
        let key = |first, last| PadKey {
            buffer: buffer.id(),
            revision: buffer.revision(),
            first,
            last,
            caret: self.wysiwyg().then(|| self.selection()),
            render: self.render,
            ruby: self.ruby(),
            syntax: buffer.syntax(),
            wall,
        };
        // **The memo answers before the region is worked out.** Finding where
        // the table starts and ends is a walk to both ends of it, and this is
        // asked of every line the page touches, several times a frame: on the
        // 223-row table in this project's own `development.md` that walk alone
        // was 15 ms a frame. A line inside the remembered region needs no walk
        // — that is what the region *is*.
        // **And only while the page still measures those rows.** The window
        // is cut from where the page stands, so a scroll moves it: a row
        // still inside the old window would otherwise be drawn on the old
        // widths while a row the scroll brought in is measured on new ones,
        // and the columns jump between one frame and the next.
        if let Some((cached, work)) = self.pad_cache.borrow().as_ref() {
            let (top, bottom) = work.table;
            if cached.first <= line
                && line <= cached.last
                && *cached == key(cached.first, cached.last)
                && crate::mdtable::measured_window(
                    top,
                    bottom,
                    line,
                    self.page_top,
                    self.page_lines,
                ) == (cached.first, cached.last)
            {
                return work
                    .runs
                    .get(line - cached.first)
                    .cloned()
                    .unwrap_or_default();
            }
        }
        // **Taken, not borrowed**: the walk below asks the rest of the editor
        // questions, and the answer is written back here at the end.
        let last_time = self.pad_cache.borrow_mut().take();
        let Some((region, table)) = self.padded_region(line, wall) else {
            return Vec::new();
        };
        let key = key(region.first, region.last);
        let typing = self.mode == Mode::Insert;
        // The whole table at once: every row's padding is decided by the
        // widest cell in each column, so there is no such thing as one row's
        // answer on its own.
        // Last time's answers, if the same table is being asked the same
        // question — the rows that did not change are the rows that need no
        // second thought (#316).
        let last_time = last_time
            .filter(|(had, _)| had.same_shape(&key))
            .map(|(_, work)| work);
        let height = region.last + 1 - region.first;
        let mut rows: Vec<(String, Vec<(usize, usize)>)> = Vec::with_capacity(height);
        let mut marks: Vec<Vec<(usize, usize)>> = Vec::with_capacity(height);
        let mut cols: Vec<Option<(usize, usize)>> = Vec::with_capacity(height);
        let mut shown: Vec<Vec<(usize, usize)>> = Vec::with_capacity(match typing {
            true => height,
            false => 0,
        });
        for i in region.first..=region.last {
            let text = self.line_text(i).unwrap_or_default();
            let k = i - region.first;
            // **Where the caret stands on this row**, and only when that can
            // change what comes off it: 所見即所得 puts the markup back under
            // the selection, and nothing else asks.
            let here = self.wysiwyg().then(|| self.selected_columns(i)).flatten();
            let kept = last_time.as_ref().and_then(|was| {
                let same = was.rows.get(k).is_some_and(|(had, _)| *had == text)
                    && was.cols.get(k).is_some_and(|had| *had == here);
                same.then(|| (was.rows[k].1.clone(), was.marks[k].clone()))
            });
            let (measured, mark) = kept.unwrap_or_else(|| {
                let measured = self.hidden_on_line(i);
                // **⁽¹⁾ 畫上去的註號佔三格。** 源碼那四個字 `[^1]` 藏了，算寬
                // 的時候當零；可畫上去的註號佔三格，不算進去的話帶註的那一行
                // 整整頂出去三格，格線歪掉。
                let mut mark: Vec<(usize, usize)> = self
                    .footnote_marks_on_line(i)
                    .into_iter()
                    .map(|run| (run.column, yumete_cjk::str_width(&run.text)))
                    .collect();
                mark.sort_unstable();
                (measured, mark)
            });
            // What the page really hides, which is now the same list on every
            // row — the measure's and the page's answers parted company only
            // over a folded tail.
            if typing {
                shown.push(measured.clone());
            }
            marks.push(mark);
            cols.push(here);
            rows.push((text, measured));
        }
        let runs = crate::mdtable::padding(
            &rows,
            wall,
            // The rule row is only a *row* while it is being measured with the
            // others; its alignments outlive the window.
            region
                .rule
                .filter(|at| (region.first..=region.last).contains(at))
                .map(|at| at - region.first),
            &region.aligns,
            &marks,
            &shown,
        );
        let answer = runs.get(line - region.first).cloned().unwrap_or_default();
        *self.pad_cache.borrow_mut() = Some((
            key,
            PadWork {
                rows,
                marks,
                cols,
                runs,
                table,
            },
        ));
        answer
    }

    /// **How deep each band of the turned table on `line` is**, for 縱 of
    /// `room` slots — what [`crate::zong::Bands`] asks the editor. The
    /// measuring is [`crate::zong::table_bands`]; this keeps the answer and
    /// says which rows it is asked over.
    ///
    /// Warning: **Nothing about the caret, the viewport or the window is in
    /// it**, and nothing in what it reads moves with them: a turned row shows
    /// no markup under the caret ([`Self::selected_columns`]), the room comes
    /// from the grid being laid out, and a row is measured as its text has it
    /// whether or not this window has folded it. So the same table at the same
    /// room has the same bands whatever is asked first and wherever it is
    /// drawn, and moving across it never redraws it.
    ///
    /// **A long table is measured in fixed pieces** of [`BAND_CHUNK`] rows
    /// counted from its first, so the answer for a row is still a function
    /// of the row alone, and a table of fifty thousand rows is not walked
    /// whole on a frame. Two pieces may disagree at their edge.
    pub(super) fn turned_bands(
        &self,
        line: usize,
        room: usize,
    ) -> Option<std::rc::Rc<crate::zong::TableBands>> {
        let region = self.pipe_region(line)?;
        let first = region.first + (line.checked_sub(region.first)? / BAND_CHUNK) * BAND_CHUNK;
        let last = first.saturating_add(BAND_CHUNK - 1).min(region.last);
        let buffer = self.current_buffer();
        let hidden = |l: usize| self.markup_hidden_unfolded(l);
        let folded = |_: usize| false;
        let drawn = |l: usize| self.drawn_runs_unfolded(l);
        let turned = |l: usize| self.line_turns(l);
        let grid = self
            .grid_with(&hidden, &folded, &drawn, &turned)
            .without_bands();
        // **What the rows are laid out from**: the grid's own key — the list
        // the layout's memo keeps too — and what decides what its closures
        // answer, which the grid cannot see.
        let mut hasher = DefaultHasher::new();
        grid.layout_key(&mut hasher);
        (
            (buffer.id(), buffer.revision(), buffer.syntax().tag()),
            (first, last, room),
            (self.render as u8, self.table_padding_on(), self.notes),
            (self.long_line, self.tab_stop()),
        )
            .hash(&mut hasher);
        let key = hasher.finish();
        if let Some((_, bands)) = self.band_cache.find(|(had, _)| *had == key) {
            return Some(bands);
        }
        let rows = (first..=last).filter(|&row| self.line_turns(row));
        let bands = std::rc::Rc::new(crate::zong::table_bands(
            buffer.rope(),
            rows,
            grid,
            room,
            &region.aligns,
        ));
        self.band_cache.keep((key, bands.clone()), |_| false);
        Some(bands)
    }

    /// Whether an inline candidate is standing on the page.
    ///
    /// Only the candidate, not "anything the file does not contain": the
    /// padding that squares a table up is drawn too (#212), and that padding
    /// is **derived**, it is on nearly every page of documentation, and no
    /// caller ever means it.
    #[doc(hidden)]
    pub fn has_candidate(&self) -> bool {
        !self.candidate.is_empty()
    }

    /// Put `runs` on the page in place of whatever was there.
    ///
    /// Wholesale, never appended: the caller says what the page holds now, so
    /// a candidate that has been committed leaves nothing behind.
    pub fn set_candidate(&mut self, runs: Vec<(usize, usize, String)>) {
        self.candidate = runs;
    }

    /// The ruby groups on `line` that are being laid out as readings.
    ///
    /// Empty when no dialect is being rendered, which is also what makes the
    /// markup show as the text it is: nothing is hidden and nothing is drawn
    /// above it.
    pub fn readings_on_line(&self, line: usize) -> Vec<crate::ruby::Ruby> {
        let dialects = self.ruby();
        if dialects.is_empty() {
            return Vec::new();
        }
        // **太長的一行連注音也不排**（`:view-long-line`）。
        //
        // Warning: **這道閘只能擺在這裏。** 注音這一件事有兩頭——標籤由
        // [`Self::hidden_on_line`] 藏起來，讀音由橫排那一行疊在上面畫——而兩頭問的
        // 都是這一支。閘擺在 `hidden_on_line` 裏的話，長行上標籤露着、讀音照樣
        // 畫在它上面：`長段<ruby>甲<rt>jiǎ</rt></ruby>開頭` 的源碼上頭浮着一個錯開
        // 六格的 `jiǎ`。[`Self::footnote_spans`] 那一段說的是同一條規矩（「兩邊要是
        // 各算各的，就會出現『藏了没畫』或者『畫了没藏』」）。
        if self.line_is_too_long(line) {
            return Vec::new();
        }
        let rope = self.current_buffer().rope();
        if line >= rope.len_lines() {
            return Vec::new();
        }
        // **Which version of the document, not what it says** — the same
        // bargain `markup_line` struck, and for the same reason: reading the
        // paragraph to find out whether it had changed cost more than it
        // saved. A revision moves on every edit, so an edit anywhere costs the
        // visible paragraphs one pass, which is what they would have cost
        // anyway. The dialects are in it because `:ruby` is one keystroke away.
        let stamp = super::memo::stamp((self.current_buffer().revision(), dialects.bits()));
        self.ruby_memo
            .or_work_out(self.current_buffer().id(), line, stamp, || {
                let chars = crate::zong::line_chars(rope, line);
                crate::ruby::groups(&chars, dialects)
            })
    }

    /// The 平仄 of `line`, for the margin (Feature #247).
    ///
    /// Empty unless `:view-meter` is on **and** a reader is installed: without the
    /// 拆分表 there are no tones to read, and a margin of guesses beside a poem
    /// is worse than an empty one.
    ///
    /// The segmenter's own ranges, not [`Self::segment_line`]'s: that one hands
    /// back only the words a reader cannot already see the edges of, which is
    /// right for the overlay and wrong here — 「春眠」 on a line of its own is
    /// bounded on both sides and still has two tones. The answers are cached
    /// against a hash of the line, the way the overlay's are: a page is asked
    /// for every visible paragraph every frame, and a reading costs a walk
    /// through the 拆分表 per character.
    pub fn meter_on_line(&self, line: usize) -> Vec<crate::meter::Mark> {
        if !self.meter || !self.reader.available() {
            return Vec::new();
        }
        let rope = self.current_buffer().rope();
        if line >= rope.len_lines() {
            return Vec::new();
        }
        let chars = crate::zong::line_chars(rope, line);
        let text: String = chars.iter().collect();
        let stamp = super::memo::stamp(&text);
        self.meter_memo
            .or_work_out(self.current_buffer().id(), line, stamp, || {
                let words = self.segmenter.segment(&text);
                crate::meter::marks(&chars, &words, &|word| self.reader.read(word))
            })
    }

    /// The part of `line` the selection covers, as columns within it, or `None`
    /// when the selection is elsewhere.
    ///
    /// The selection, not the cursor: the anchor is a place in the text too,
    /// and every construct between the two ends has to be shown or the
    /// highlight would cover fewer characters than `d` takes.
    pub(super) fn selected_columns(&self, line: usize) -> Option<(usize, usize)> {
        // **一份算出來的報告裏沒有「光標站上去就露出來」這回事**：它是畫好的、
        // 只讀的、固定的、乾淨的一份，多出來的都是噪音。
        //
        // 露出來是為了**改得了**：`**` 是稿子自己的字，光標要站進去纔編輯得到
        // 它。報告改不了（`is_readonly`），而它那幾個記號是這一支自己一分鐘前
        // 寫下去說「這一段變了」的——露出來只是把腳手架搬到讀者眼前。
        //
        // 這一格是**整個「藏什麼／露什麼」那一族共用的那一問**，所以堵在這裏，
        // 一處管住折行、註號、衝突記號和 `:diff` 的標記。
        if self.current_buffer().is_computed() {
            return None;
        }
        // **轉過來的表格也一樣**：竪排的表格是只讀的（要改得 `t t` 把頁面轉平），
        // 光標站上去沒有東西要露。露了反而壞事——一格裏露出 `**`，那一條帶就
        // 深兩格，整張表跟着光標一走一動。
        if self.line_turns(line) {
            return None;
        }
        let rope = self.current_buffer().rope();
        if line >= rope.len_lines() {
            return None;
        }
        // Asked once per line of every 縱書 frame, so it does not materialise
        // the line to measure it: a chapter of 資治通鑑 is one paragraph, and
        // copying it out to count its characters cost more than laying it out.
        let start = rope.line_to_char(line);
        let mut end = match line + 1 < rope.len_lines() {
            true => rope.line_to_char(line + 1),
            false => rope.len_chars(),
        };
        while end > start && matches!(rope.char(end - 1), '\n' | '\r') {
            end -= 1;
        }
        let (from, to) = self.selection();
        (to >= start && from <= end).then(|| (from.max(start) - start, to.min(end) - start))
    }

    /// Say what an unnamed file's markup is, for every file opened from now on.
    ///
    /// A per-project setting: a manuscript written in Typst but filed as `.txt`
    /// cannot always be told from prose by reading it — a chapter that is
    /// nothing but writing has no Typst in it to find.
    pub fn set_default_syntax(&mut self, syntax: Option<crate::syntax::Syntax>) {
        self.default_syntax = syntax;
        self.resettle_syntax();
    }

    /// Take the project's word for which markup a file is in, by extension or
    /// by name (Feature #110).
    ///
    /// The reliable answer for a manuscript whose files do not say: a novel in
    /// Typst with its chapters filed as `.txt` is one line of config, and then
    /// every chapter is read right — including one that is nothing but writing
    /// and has no Typst in it to find.
    pub fn set_syntax_by_name(&mut self, by_name: HashMap<String, crate::syntax::Syntax>) {
        self.syntax_by_name = by_name;
        self.resettle_syntax();
    }

    /// Apply what the project says to every file already open that was guessed.
    fn resettle_syntax(&mut self) {
        for i in 0..self.buffers.len() {
            if !self.buffers[i].syntax_was_guessed() {
                continue;
            }
            let name = self.buffers[i].display_name();
            if let Some(syntax) = self.configured_syntax(&name) {
                self.buffers[i].set_syntax(syntax);
            }
        }
        self.markup_memo.forget();
        *self.block_cache.borrow_mut() = None;
    }

    /// **A scratch is guessed again as it is written**: it opens empty, so
    /// the guess made then has nothing to go on, and a scratch of Typst would
    /// stay drawn as Markdown. Asked whenever the text
    /// changed outside Insert mode — on `Esc`, not between two letters of a
    /// word — until `:syntax` or a name settles it. The project's word, when
    /// it has one for a nameless buffer, is not second-guessed.
    pub fn sniff_the_scratch(&mut self) {
        if self.mode == Mode::Insert {
            return;
        }
        let name = self.current_buffer().display_name();
        // The project's word for a nameless buffer is taken, not guessed
        // over: a `:new` made after start-up has it applied only here.
        if let Some(said) = self.configured_syntax(&name) {
            if self.current_buffer().sniffs_as_typed() && self.current_buffer().syntax() != said {
                self.current_buffer_mut().set_syntax(said);
                self.markup_memo.forget();
                *self.block_cache.borrow_mut() = None;
            }
            return;
        }
        if self.current_buffer_mut().sniff_as_typed() {
            self.markup_memo.forget();
            *self.block_cache.borrow_mut() = None;
        }
    }

    /// What the project's config says about a file called `name`.
    ///
    /// The exact name wins over the extension, so a project can say "all my
    /// `.txt` are Typst, except that one".
    pub(super) fn configured_syntax(&self, name: &str) -> Option<crate::syntax::Syntax> {
        if let Some(&syntax) = self.syntax_by_name.get(name) {
            return Some(syntax);
        }
        if let Some(extension) = name.rsplit_once('.').map(|(_, e)| e) {
            if let Some(&syntax) = self.syntax_by_name.get(extension) {
                return Some(syntax);
            }
        }
        self.default_syntax
    }

    /// **Which markup a file called `name` is in, before it is open**, asked
    /// in the order an opened file is: what its name says, then what the
    /// project's config says of that name, then what its first lines say
    /// ([`crate::syntax::sniff`]). So a glance at a file can colour it the way
    /// its page will be coloured.
    pub fn syntax_named(&self, name: &str, head: &[String]) -> crate::syntax::Syntax {
        crate::syntax::from_extension(name)
            .or_else(|| self.configured_syntax(name))
            .unwrap_or_else(|| crate::syntax::sniff(&head.join("\n")))
    }

    /// Which markup the file being written is in.
    pub fn syntax(&self) -> crate::syntax::Syntax {
        self.current_buffer().syntax()
    }

    /// Say which markup it is in, overriding what was guessed on opening.
    pub fn set_syntax(&mut self, syntax: crate::syntax::Syntax) {
        self.current_buffer_mut().set_syntax_by_hand(syntax);
        self.markup_memo.forget();
        *self.block_cache.borrow_mut() = None;
    }

    /// The Markdown runs of `line`, worked out once per revision and kept
    /// per line (#348).
    ///
    /// `block` says what kind of line it is: inside a fence or a page's
    /// metadata there is no markup at all, and colouring `**` there — let alone
    /// taking it off the page — would misreport what the file says. A fence's
    /// lines get the runs of their own grammar instead, which are never hidden
    /// ([`crate::code`]).
    pub fn markup_line_in(
        &self,
        line: usize,
        block: crate::markdown::Block,
    ) -> Vec<crate::markdown::Span> {
        match block {
            // A line of a Typst code body is Typst, read from the brackets it
            // begins inside; a raw block is a listing.
            crate::markdown::Block::Code { .. } if self.typst_frames(line).is_some() => {
                self.markup_line(line)
            }
            // Not markup either — the code's own grammar, in colour (#420).
            crate::markdown::Block::Code { .. } => self.code_line(line),
            // Inside a note that opened lines above (#288): the note up to its
            // closer, and the line's own runs after it.
            crate::markdown::Block::Comment { close } => self.note_line(line, close),
            // A line of display maths over several lines.
            crate::markdown::Block::Math { first, last } => {
                let text = self.current_buffer().rope().line(line).to_string();
                let typst = self.current_buffer().syntax() == crate::syntax::Syntax::Typst;
                crate::markdown::maths_block_spans(
                    text.trim_end_matches(['\n', '\r']),
                    first,
                    last,
                    typst,
                )
            }
            _ if block.is_literal() => Vec::new(),
            _ => self.markup_line(line),
        }
    }

    /// The runs of a line inside a note that opened above it (#288).
    fn note_line(&self, line: usize, close: Option<usize>) -> Vec<crate::markdown::Span> {
        use crate::markdown::{Kind, Span};
        if !self.markup_visible() {
            return Vec::new();
        }
        let mut text = self.current_buffer().rope().line(line).to_string();
        while text.ends_with('\n') || text.ends_with('\r') {
            text.pop();
        }
        let length = text.chars().count();
        let construct = usize::MAX / 2;
        let Some(at) = close else {
            return vec![Span {
                start: 0,
                end: length,
                kind: Kind::Comment,
                construct,
                depth: 0,
            }];
        };
        let typst = self.current_buffer().syntax() == crate::syntax::Syntax::Typst;
        let closer = match text.chars().nth(at) {
            Some('%' | '*') => 2,
            _ => 3,
        };
        let after = (at + closer).min(length);
        let mut out = Vec::new();
        // Typst's `*/` is part of the comment, as its `/*` is.
        if typst {
            out.push(Span {
                start: 0,
                end: after,
                kind: Kind::Comment,
                construct,
                depth: 0,
            });
        } else {
            if at > 0 {
                out.push(Span {
                    start: 0,
                    end: at,
                    kind: Kind::Comment,
                    construct,
                    depth: 0,
                });
            }
            out.push(Span {
                start: at,
                end: after,
                kind: Kind::Marker,
                construct,
                depth: 0,
            });
        }
        let rest: String = text.chars().skip(after).collect();
        let runs = match typst {
            true => crate::markdown::typst::spans(&rest),
            false => crate::markdown::spans(&rest),
        };
        out.extend(runs.into_iter().map(|s| Span {
            start: s.start + after,
            end: s.end + after,
            ..s
        }));
        out
    }

    /// The Markdown runs of `line`, worked out once per revision and kept
    /// per line (#348).
    pub fn markup_line(&self, line: usize) -> Vec<crate::markdown::Span> {
        if !self.markup_visible() {
            return Vec::new();
        }
        self.markup_runs(line)
    }

    /// 同上，**但不問標記畫不畫得出來**。
    ///
    /// Warning: `:markup off` 說的是「別上色」，不是「這份檔没有標記」——後者是
    /// `:syntax text`，而那一條在下面的 `match` 裏本來就交空。取文本物件（`mi k`）問的
    /// 是檔裏有什麼，不是屏幕上畫了什麼，所以走這一支。
    #[cfg(test)]
    pub(crate) fn markup_runs_for_test(&self, line: usize) -> Vec<crate::markdown::Span> {
        self.markup_runs(line)
    }

    pub(super) fn markup_runs(&self, line: usize) -> Vec<crate::markdown::Span> {
        let rope = self.current_buffer().rope();
        if line >= rope.len_lines() {
            return Vec::new();
        }
        // **太長的一行一個記號都不算**（`:view-long-line`）。
        //
        // 這一句摔在最前面是有意的：下面兩條路都按**整行**算——散文那一條把一整行
        // 物化成 `String` 再走 `markdown::spans()`，代碼那一條的 `hold_the_tree` 要把
        // 整份源碼解一遍。正常稿子一行幾十個字，没人撞得到；一行就是全文的時候，
        // 那筆賬每幀付一次。量出來的數在 [`Editor::long_line`] 上。
        //
        // vim 的 `synmaxcol` 說的就是這件事（`options.txt`）：「This helps to avoid
        // very slow redrawing for an XML file that is one long line.」
        if self.line_is_too_long(line) {
            return Vec::new();
        }
        // A code file is one fence with no fence lines, and has its own cache.
        if let crate::syntax::Syntax::Code(language) = self.current_buffer().syntax() {
            return self.code_file_line(line, language);
        }
        // **Which version of the document, not what it says.** Reading the
        // paragraph to find out whether it had changed would make the cache
        // cost more than it saves: a chapter written as one 500,000-character
        // paragraph would be hashed once per 縱 of every frame. A revision moves on every
        // edit, so an edit anywhere costs the visible lines one pass — which is
        // what they would have cost anyway.
        //
        // The syntax is in it too: the same characters mean different things in
        // different syntaxes, and `:syntax text` is one keystroke away.
        let stamp = super::memo::stamp((
            self.current_buffer().revision(),
            self.current_buffer().syntax().tag(),
        ));
        self.markup_memo
            .or_work_out(self.current_buffer().id(), line, stamp, || {
                let mut text = rope.line(line).to_string();
                while text.ends_with('\n') || text.ends_with('\r') {
                    text.pop();
                }
                // A 夾注 written in HTML is one in every file, as `<ruby>` is
                // a reading in every file; Markdown's own scan reads it.
                let noted =
                    |spans: Vec<crate::markdown::Span>| match crate::jiazhu::might_be_in(&text) {
                        true => crate::jiazhu::with_html_notes(
                            &text.chars().collect::<Vec<char>>(),
                            spans,
                        ),
                        false => spans,
                    };
                match self.current_buffer().syntax() {
                    crate::syntax::Syntax::Markdown => crate::markdown::spans(&text),
                    crate::syntax::Syntax::Typst => noted(match self.typst_frames(line) {
                        Some(frames) => crate::markdown::typst::spans_from(&text, &frames),
                        None => crate::markdown::typst::spans(&text),
                    }),
                    // Nothing else in the file means anything but itself.
                    crate::syntax::Syntax::Text => noted(Vec::new()),
                    crate::syntax::Syntax::Diff => crate::diff::spans(&text),
                    crate::syntax::Syntax::Code(_) => Vec::new(),
                }
            })
    }

    /// **代碼檔的大綱：它自己的函數和類**。
    ///
    /// 名字取那一段的**首行**，照它原樣寫着的樣子——不另解析一次簽名。讀者在大綱
    /// 上找的是「那一行長什麼樣」，而簽名本來就寫在第一行；真要漂亮得再問一次語法
    /// 樹，而那是 `documentSymbol` 接上之後自然就有的東西。
    ///
    /// 類比函數淺一級，和 Markdown 的 `##`／`###` 同一個讀法。
    fn code_outline(&self) -> Vec<(usize, usize, String)> {
        let rope = self.current_buffer().rope();
        let mut out: Vec<(usize, usize, String)> = self
            .definitions_here()
            .into_iter()
            .filter_map(|(from, _, kind)| {
                let line = rope.try_char_to_line(from).ok()?;
                let title = rope.line(line).to_string().trim().to_string();
                if title.is_empty() {
                    return None;
                }
                let level = match kind {
                    crate::code::Define::Class => 1,
                    crate::code::Define::Function => 2,
                };
                Some((line, level, title))
            })
            .collect();
        // 一行上可能落下兩個（`impl` 裏的 `fn` 和它自己），按行去重；次序照行。
        out.sort_by_key(|&(line, level, _)| (line, level));
        out.dedup_by_key(|&mut (line, _, _)| line);
        out
    }

    /// The headings of the active buffer, as `(line, depth, title)`.
    ///
    /// Markdown's `#` — no parser, no LSP, no tree-sitter: a heading in a
    /// manuscript is a line that starts with hashes, and that is the whole
    /// rule. A 縱書 draft in Typst uses `=` the same way, so both are read.
    pub fn outline(&self) -> Vec<(usize, usize, String)> {
        // **代碼檔列的是它自己的符號**。helix 的 `空格 s` 在代碼上是
        // `lsp_or_syntax_symbol_picker`；這一格對代碼交空的話，按下去開的是
        // 一扇什麼都没有的面板。tree-sitter 那一半這裏本來就有（`mi f`/`mi t`
        // 用的是同一支 `definitions_here`），所以先走它；LSP 的
        // `textDocument/documentSymbol` 還没接，接上之後它優先、這一支當退路。
        if matches!(
            self.current_buffer().syntax(),
            crate::syntax::Syntax::Code(_)
        ) {
            return self.code_outline();
        }
        let buffer = self.current_buffer();
        outline_of(buffer.rope(), buffer.syntax(), &|line| self.block_of(line))
    }

    /// **The headings above `line`**, the outermost first and the nearest
    /// last: the path a window's top row writes for the line its caret is on
    /// (`:view-heading-path`). Each is the last heading of its level before
    /// the line that no heading of a lesser level comes after. Empty before
    /// the first heading, and in a text that is neither Markdown nor Typst.
    ///
    /// **The headings are read once for a text and kept** by its revision
    /// ([`PathHeadings`]), each with the one it stands under, so a caret
    /// that moves costs one search for its line and a step a level; a text
    /// that has not changed is never read again. The same headings as
    /// [`Self::outline`] lists, read from the text alone: a file the text
    /// `#include`s is not opened, and the line that names it is no heading.
    ///
    /// **A long text's headings wait for the typing to stop**, as its
    /// outline in the sidebar does: when the last reading took longer than
    /// [`Self::OUTLINE_EVERY_KEY`], the path stands on the text as it was
    /// until [`Self::OUTLINE_IDLE`] has gone by without an edit, and
    /// [`Self::lists_due_in`] wakes the loop for it.
    pub fn heading_path_at(&self, line: usize) -> Vec<PathHeading> {
        let buffer = self.current_buffer();
        let syntax = buffer.syntax();
        if !matches!(
            syntax,
            crate::syntax::Syntax::Markdown | crate::syntax::Syntax::Typst
        ) {
            return Vec::new();
        }
        let (id, revision) = (buffer.id(), buffer.revision());
        let mut kept = self.heading_paths.borrow_mut();
        let stands = match kept.get_mut(&id) {
            None => false,
            Some(read) if (read.revision, read.syntax) == (revision, syntax) => true,
            Some(read) => {
                let slow = read.cost > Self::OUTLINE_EVERY_KEY && !self.outline_never_waits;
                if read.changed.0 != revision {
                    read.changed = (revision, std::time::Instant::now());
                }
                let waits = slow && read.changed.1.elapsed() < Self::OUTLINE_IDLE;
                if waits {
                    self.heading_path_owed.set(Some(read.changed.1));
                }
                waits
            }
        };
        if !stands {
            let began = std::time::Instant::now();
            let read = PathHeadings::read(self.outline(), buffer.rope(), syntax, revision, began);
            kept.retain(|id, _| self.buffers.iter().any(|b| b.id() == *id));
            kept.insert(id, read);
            self.heading_path_builds
                .set(self.heading_path_builds.get() + 1);
        }
        kept.get(&id).map_or_else(Vec::new, |read| read.above(line))
    }

    /// How many times a text's headings were read for its path row.
    #[cfg(test)]
    pub(super) fn heading_path_builds(&self) -> u64 {
        self.heading_path_builds.get()
    }

    /// The outline of a file, with the chapters it includes opened out.
    ///
    /// A main file is a table of contents: thirty `#include`s and nothing else
    /// to look at. Reading those files is enough to turn the file names into
    /// chapter names — the titles are written in them, in plain `= 標題`, and
    /// no compiler is needed to see that. Cheaper than asking typst by a whole
    /// compile, and it comes back with the line each title is written on, so
    /// every row jumps.
    ///
    /// A chapter with no heading of its own keeps its file name, since that is
    /// the only name it has.
    pub(super) fn included_headings(&self) -> Vec<crate::sidebar::Heading> {
        let row = |path: PathBuf, level: usize, name: &str, line: usize| crate::sidebar::Heading {
            path,
            line,
            level,
            title: name.to_string(),
        };
        let here = self.current_buffer().rope().to_string();
        let root = self
            .current_buffer()
            .path()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .unwrap_or_default();
        let mut rows = Vec::new();
        for (line, raw) in here.lines().enumerate() {
            if raw.trim_start().starts_with("#include") {
                let Some(name) = quoted_path(raw) else {
                    continue;
                };
                let path = root.join(&name);
                let chapters = std::fs::read_to_string(&path)
                    .map(|text| typst_headings(&text))
                    .unwrap_or_default();
                if chapters.is_empty() {
                    // Nothing to read inside; the file name stands, and it
                    // opens the file rather than sitting on the `#include`.
                    rows.push(row(path, 2, &name, 0));
                    continue;
                }
                for (at, level, title) in chapters {
                    rows.push(row(path.clone(), level, &title, at));
                }
                continue;
            }
            if raw.starts_with('=') {
                let level = raw.chars().take_while(|&c| c == '=').count();
                let title = raw
                    .trim_end_matches(['\n', '\r'])
                    .trim_start_matches('=')
                    .trim();
                if !title.is_empty() {
                    rows.push(row(PathBuf::new(), level, title, line));
                }
            }
        }
        rows
    }
}

/// One level of a heading path: the line the heading is written on, its
/// depth, and what it reads as with its markup gone
/// ([`crate::headings::visible_title`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathHeading {
    pub line: usize,
    pub level: usize,
    pub title: String,
}

/// **A text's headings as they were last read**, for the path row: in the
/// order of the text, each with the heading it stands under, so the path of
/// a line is its nearest heading and then one step a level.
pub(super) struct PathHeadings {
    /// What the headings were read from.
    revision: u64,
    syntax: crate::syntax::Syntax,
    headings: Vec<PathHeading>,
    /// For each heading, the nearest one before it of a lesser level.
    under: Vec<Option<usize>>,
    /// How long the reading took: past [`Editor::OUTLINE_EVERY_KEY`], the
    /// next one waits for the typing to stop.
    cost: std::time::Duration,
    /// The revision last seen while these headings stood for an older one,
    /// and when the text was seen to change to it: the wait is counted from
    /// there.
    changed: (u64, std::time::Instant),
}

impl PathHeadings {
    /// Keep `outline` — a text's `(line, depth, title)` — as its headings.
    fn read(
        outline: Vec<(usize, usize, String)>,
        rope: &ropey::Rope,
        syntax: crate::syntax::Syntax,
        revision: u64,
        began: std::time::Instant,
    ) -> PathHeadings {
        let typst = syntax == crate::syntax::Syntax::Typst;
        let mut headings: Vec<PathHeading> = Vec::with_capacity(outline.len());
        let mut under = Vec::with_capacity(outline.len());
        // The headings still open above the one being read, outermost first.
        let mut open: Vec<usize> = Vec::new();
        for (line, level, title) in outline {
            // A file pulled in is a row of the outline and no heading of
            // this text: what follows the line is not written under it.
            if typst
                && rope
                    .get_line(line)
                    .is_some_and(|l| l.to_string().trim_start().starts_with("#include"))
            {
                continue;
            }
            while open.last().is_some_and(|&i| headings[i].level >= level) {
                open.pop();
            }
            under.push(open.last().copied());
            open.push(headings.len());
            headings.push(PathHeading {
                line,
                level,
                title: crate::headings::visible_title(&title, typst),
            });
        }
        PathHeadings {
            revision,
            syntax,
            headings,
            under,
            cost: began.elapsed(),
            changed: (revision, began),
        }
    }

    /// As if this reading had taken too long to follow every key.
    #[cfg(test)]
    pub(super) fn slow_for_a_test(&mut self) {
        self.cost = Editor::OUTLINE_EVERY_KEY * 4;
    }

    /// The headings `line` stands under, the outermost first; a heading's
    /// own line stands under it.
    fn above(&self, line: usize) -> Vec<PathHeading> {
        let mut path = Vec::new();
        let mut at = self
            .headings
            .partition_point(|h| h.line <= line)
            .checked_sub(1);
        while let Some(i) = at {
            path.push(self.headings[i].clone());
            at = self.under[i];
        }
        path.reverse();
        path
    }
}

/// The headings of a text read as `syntax`, as `(line, depth, title)` —
/// what [`Editor::outline`] lists for a document, with `block_of` saying
/// which block each line is in.
pub(super) fn outline_of(
    rope: &ropey::Rope,
    syntax: crate::syntax::Syntax,
    block_of: &dyn Fn(usize) -> crate::markdown::Block,
) -> Vec<(usize, usize, String)> {
    let mut out = marked_outline(rope, syntax, block_of);
    plain_chapters(rope, &mut out);
    out
}

/// **The headings the markup itself marks**: `#` and setext in Markdown,
/// `=` in Typst, and Typst's `#include` lines. No guessing at chapters in
/// unmarked prose — what `:sort-sections` and `:heading-numbering` move and
/// number is only what the file says is a heading.
pub(super) fn marked_outline(
    rope: &ropey::Rope,
    syntax: crate::syntax::Syntax,
    block_of: &dyn Fn(usize) -> crate::markdown::Block,
) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    for line in 0..rope.len_lines() {
        let text = rope.line(line).to_string();
        let trimmed = text.trim_end_matches(['\n', '\r']);
        // A file that pulls its chapters in is a table of contents, and
        // the chapters are what a reader wants to jump to. `#import` is
        // not one of them — that borrows a template, it does not add a
        // chapter — so only `#include` is listed.
        if trimmed.trim_start().starts_with("#include") {
            if let Some(path) = quoted_path(trimmed) {
                out.push((line, 2, path));
                continue;
            }
        }
        // A heading is spelled `#` in Markdown and `=` in Typst, and only
        // one of those is a heading in any given file: in Typst `#import`
        // opens code, and reading it as a heading turns every library the
        // book borrows into a chapter.
        let want = match syntax {
            crate::syntax::Syntax::Markdown => '#',
            crate::syntax::Syntax::Typst => '=',
            // A file with no markup has its chapters found below instead,
            // and a `:diff` listing has no chapters at all.
            crate::syntax::Syntax::Text
            | crate::syntax::Syntax::Diff
            | crate::syntax::Syntax::Code(_) => continue,
        };
        // A `#` inside a note or a fence is not a chapter (#288).
        if matches!(
            block_of(line),
            crate::markdown::Block::Comment { .. } | crate::markdown::Block::Code { .. }
        ) {
            continue;
        }
        // **`第一章` ＋ 一行 `====` 也是標題**（setext）。CommonMark 認它；
        // 只找行首的 `#` 的話，用下劃線寫章名的稿子大綱是空的，`空格 o` 和
        // `:toc` 一章都跳不到。
        //
        // Warning: **上一行必須是 `Prose`**，這一句就是 CommonMark 那條「上面要是
        // 一個段落」。它一次擋掉四種假陽性：卷首 `---` 元數據（那幾行是
        // `FrontMatter`）、清單項（`Item`）、表格行（`Table`）、引文
        // （`Quote`）。少了它，`---\ntitle: x\n---` 的第二條橫線會把
        // `title: x` 變成一章。
        if want == '#' && line > 0 {
            let bar = trimmed.trim();
            let level = match bar.chars().next() {
                Some('=') if bar.chars().all(|c| c == '=') => Some(1),
                Some('-') if bar.chars().all(|c| c == '-') => Some(2),
                _ => None,
            };
            if let Some(level) = level {
                let above = rope.line(line - 1).to_string();
                let title = above.trim_end_matches(['\n', '\r']).trim();
                if !title.is_empty() && matches!(block_of(line - 1), crate::markdown::Block::Prose)
                {
                    out.push((line - 1, level, title.to_string()));
                    continue;
                }
            }
        }
        // Warning: **判準走 `heading_marks`，三處同一份**，說明寫在那一支上。
        // **七個井號不是標題**：CommonMark 封頂六級。
        let Some(depth) = crate::markdown::heading_marks(trimmed, want) else {
            continue;
        };
        let rest = &trimmed[depth..];
        let title = rest.trim();
        // `##` with nothing after it is a rule, not a heading; and a `=`
        // run on its own is Typst's own heading marker only when titled.
        if title.is_empty() {
            continue;
        }
        out.push((line, depth, title.to_string()));
    }
    out
}

/// The chapters of a file whose markup marks none, added to `out` when it
/// is empty.
fn plain_chapters(rope: &ropey::Rope, out: &mut Vec<(usize, usize, String)>) {
    // **A novel is a text file with chapters in it and no markup at all.**
    // 資治通鑑 is 700 chapters and not one `#` — exactly the file where
    // 「go to chapter 412」 is worth a key, and the one this said had no
    // outline. The chapters are written 第四百一十二卷, which is a heading
    // whether or not anybody marked it up.
    //
    // Only when nothing else was found: a manuscript that *does* use `#`
    // has said how it marks a chapter, and a stray 第三章 line in its prose
    // is not a second opinion.
    if out.is_empty() {
        // Every line that *reads* as a chapter heading…
        let mut found: Vec<(usize, usize, String, String, bool)> = Vec::new();
        for line in 0..rope.len_lines() {
            let text = rope.line(line).to_string();
            // …with the navigation bar a web export wrapped it in taken
            // off first: 三國演義 writes 「◀上一回 第二回　… 下一回▶」 and
            // is otherwise a 120-chapter book with no chapters at all.
            let trimmed = without_navigation(text.trim_end_matches(['\n', '\r']));
            if let Some(head) = chapter_heading(trimmed) {
                found.push((
                    line,
                    head.depth,
                    trimmed.trim().to_string(),
                    head.key,
                    head.numbered,
                ));
            }
        }
        // …minus the **table of contents**. 資治通鑑 opens with 294 lines
        // reading 卷002, 卷003, 卷004 — every chapter named, none of them
        // *at* its chapter, and together they are the whole of the outline
        // panel before a reader can reach the first page of writing.
        //
        // What tells them apart is not how they are written but what is
        // under them: **a chapter has writing under it.** A listing has the
        // next listing — and, in this book, the odd 「秦紀」 label between
        // two of them, which is why the bar is three lines and not one.
        // Measured on the corpora: at three lines 資治通鑑's outline is 295
        // for its 294 卷 and 紅樓夢's is 121 for its 120 回; at one line
        // they are 310 and 122, the extras all listing lines.
        const WRITING_UNDER_A_CHAPTER: usize = 3;
        let writing_under = |line: usize, next: usize| {
            (line + 1..next)
                .filter(|&l| !rope.line(l).to_string().trim().is_empty())
                .take(WRITING_UNDER_A_CHAPTER)
                .count()
                >= WRITING_UNDER_A_CHAPTER
        };
        // **A 目錄 is a run, and its last line has writing under it.**
        // 紅樓夢's listing ends 「第百二十回　甄士隱詳說太虛情」 and then
        // the 校閱參考 notes begin — three lines of writing, so the bar
        // above let the last listing line in, and because it is early in
        // the file it sat *above* 第一回 (#390). What gives it away is the
        // hundred and nineteen lines above it: **a listing comes in a
        // run**, a chapter heading stands alone.
        //
        // Warning: Two in a row is not a run. 資治通鑑 ends every 卷 with
        // 「卷二 ◄ 資治通鑑」 and opens the next with 「第三卷 ► 卷四」 —
        // back to back, every one of its 294 卷. The first try at #390
        // called that a listing and cut the book down to one row.
        const A_LISTING_RUNS: usize = 3;
        let blank_between =
            |a: usize, b: usize| (a + 1..b).all(|l| rope.line(l).to_string().trim().is_empty());
        let mut listed = vec![false; found.len()];
        let mut at = 0;
        while at < found.len() {
            let mut end = at;
            while end + 1 < found.len() && blank_between(found[end].0, found[end + 1].0) {
                end += 1;
            }
            if end + 1 - at >= A_LISTING_RUNS {
                listed[at..=end].fill(true);
            }
            at = end + 1;
        }
        let mut last: Option<String> = None;
        let mut numbered = 0;
        for (n, (line, depth, title, key, is_numbered)) in found.iter().enumerate() {
            let next = found
                .get(n + 1)
                .map(|&(l, ..)| l)
                .unwrap_or(rope.len_lines());
            if listed[n] || !writing_under(*line, next) {
                continue;
            }
            // …and a chapter marked twice running is one chapter.
            if last.as_deref() == Some(key.as_str()) {
                continue;
            }
            last = Some(key.clone());
            numbered += usize::from(*is_numbered);
            out.push((*line, *depth, title.clone()));
        }
        // **A book can number its chapters and write no 章.** 天龍八部's
        // fifty chapters are 「一 青衫磊落險峰行」, and everything above
        // found one heading in it: 「后记」. So when the book turned out to
        // have front matter and no chapters, count instead.
        //
        // One such line proves nothing — a year, a list item and a
        // footnote all look like this. A book proves it: the numbers have
        // to run **1, 2, 3 from the top**, each with writing under it, and
        // there have to be enough of them to be a book. Anything that
        // breaks the count is not a chapter and does not break the run.
        const A_BOOK_HAS_CHAPTERS: u32 = 5;
        if numbered == 0 {
            let mut counted: Vec<(usize, u32, String)> = Vec::new();
            for line in 0..rope.len_lines() {
                let text = rope.line(line).to_string();
                let trimmed = text.trim_end_matches(['\n', '\r']);
                if let Some(number) = bare_numbered_heading(trimmed) {
                    counted.push((line, number, trimmed.trim().to_string()));
                }
            }
            let mut chapters = Vec::new();
            let mut want = 1;
            for (n, (line, number, title)) in counted.iter().enumerate() {
                let next = counted
                    .get(n + 1)
                    .map(|&(l, ..)| l)
                    .unwrap_or(rope.len_lines());
                // A table of contents counts 1, 2, 3 too, and would take
                // the run before the book got to say anything.
                if *number != want || !writing_under(*line, next) {
                    continue;
                }
                chapters.push((*line, 2, title.clone()));
                want += 1;
            }
            if want > A_BOOK_HAS_CHAPTERS {
                out.extend(chapters);
                out.sort_by_key(|&(line, ..)| line);
            }
        }
    }
}

/// How many lines apart the Typst scan keeps the scanner's state
/// ([`Editor::scan_typst`]): an edit is scanned again from at most this many
/// lines above it, and the old answers are taken again at most this many
/// lines below it.
const SCAN_STEP: usize = 64;

/// A line's fact beside [`crate::markdown::maths_facts`]'s: its first
/// character lets a piece begin there — not a space, not a closing bracket.
const CUT_OPENS: u8 = 16;

/// Another: the line begins inside an equation, where no piece may begin.
const IN_MATHS: u8 = 32;

/// What the Typst block scan carries from one line to the next.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct ScanState {
    /// How many `/*` deep a note the writing opened still is: 0 outside one.
    depth: usize,
    typst: crate::markdown::typst::BlockScanner,
}

/// **What the last block scan of a Typst file read**, kept for
/// the next one to start from where the text changed.
pub(super) struct TypstScan {
    buffer: u64,
    /// The text it read — a rope's clone shares its nodes, so this is cheap.
    rope: ropey::Rope,
    /// Each line's block as the walk gave it, before the display maths and
    /// the conflicts are laid over it.
    raw: Vec<crate::markdown::Block>,
    /// Each line's [`crate::markdown::maths_facts`], and [`CUT_OPENS`].
    facts: Vec<u8>,
    frames: Vec<(usize, std::rc::Rc<[crate::markdown::typst::Frame]>)>,
    marks: Vec<(usize, crate::conflict::Marker, String)>,
    /// The state at the start of a line, about every [`SCAN_STEP`] lines.
    states: Vec<(usize, ScanState)>,
}

impl TypstScan {
    fn empty(buffer: u64, rope: ropey::Rope) -> TypstScan {
        TypstScan {
            buffer,
            rope,
            raw: Vec::new(),
            facts: Vec::new(),
            frames: Vec::new(),
            marks: Vec::new(),
            states: Vec::new(),
        }
    }
}

/// **Scan the lines of `rope` from `from`** into `scan`, starting in `state`.
///
/// `old` is the scan before the edit, the first line of this text that
/// lies wholly in the unchanged end of it, and how many lines the edit
/// added there. Once the scan reaches a line at or past that one where the
/// old scan kept a state, and stands in the same state, everything below
/// reads as it did: the old answers are taken, moved by that many lines.
fn scan_typst_lines(
    rope: &ropey::Rope,
    scan: &mut TypstScan,
    from: usize,
    mut state: ScanState,
    old: Option<(&TypstScan, usize, isize)>,
) {
    let mut prefix = String::with_capacity(crate::markdown::PREFIX * 4);
    let mut texts = rope.lines_at(from);
    let mut line = from;
    let mut since = 0;
    let mut met = 0;
    loop {
        if let Some((was, unchanged, shift)) = old {
            let moved = |l: usize| l as isize + shift;
            while met < was.states.len() && moved(was.states[met].0) < line as isize {
                met += 1;
            }
            if line >= unchanged
                && met < was.states.len()
                && moved(was.states[met].0) == line as isize
                && was.states[met].1 == state
            {
                let at = was.states[met].0;
                let to = |l: usize| (l as isize + shift) as usize;
                scan.raw.extend_from_slice(&was.raw[at..]);
                scan.facts.extend_from_slice(&was.facts[at..]);
                scan.frames.extend(
                    was.frames
                        .iter()
                        .filter(|(l, _)| *l >= at)
                        .map(|(l, f)| (to(*l), f.clone())),
                );
                scan.marks.extend(
                    was.marks
                        .iter()
                        .filter(|(l, ..)| *l >= at)
                        .map(|(l, m, s)| (to(*l), *m, s.clone())),
                );
                scan.states
                    .extend(was.states[met..].iter().map(|(l, s)| (to(*l), s.clone())));
                return;
            }
        }
        if since == 0 {
            scan.states.push((line, state.clone()));
            since = SCAN_STEP;
        }
        let Some(text) = texts.next() else { return };
        scan_typst_line(line, text, &mut prefix, &mut state, scan);
        line += 1;
        since -= 1;
    }
}

/// One line of the Typst block scan.
fn scan_typst_line(
    line: usize,
    text: ropey::RopeSlice,
    prefix: &mut String,
    state: &mut ScanState,
    scan: &mut TypstScan,
) {
    use crate::markdown::{typst, Block};
    let len = text.len_chars();
    let head = line_head(text, len, prefix);
    if let Some(kind) = crate::conflict::marker(head) {
        scan.marks.push((line, kind, crate::conflict::label(head)));
    }
    // What the display maths and the cuts need of the line, read now: only a
    // line holding a `$` is copied for it.
    let mut facts = match text.chunks().any(|c| c.contains('$')) {
        true => crate::markdown::maths_facts(text.to_string().trim_end_matches(['\n', '\r']), true),
        false
            if head.chars().all(char::is_whitespace)
                && (len <= crate::markdown::PREFIX || text.chars().all(char::is_whitespace)) =>
        {
            crate::markdown::MATHS_BLANK
        }
        false => 0,
    };
    if head
        .chars()
        .next()
        .is_some_and(|c| !c.is_whitespace() && !matches!(c, ']' | ')' | '}'))
    {
        facts |= CUT_OPENS;
    }
    if state.typst.in_math() {
        facts |= IN_MATHS;
    }
    scan.facts.push(facts);
    // **A note that runs over lines** (#288): the scanner is not shown its
    // lines — a ``` inside a note must not open a fence. Typst's notes nest,
    // so it closes at the `*/` that matches its first `/*`: `/* 舊註 */`
    // inside a note that was opened a line above
    // closes only itself.
    if state.depth > 0 {
        let whole = text.to_string();
        let close = match typst::comment_closes(&whole, state.depth) {
            Ok(at) => Some(at),
            Err(deep) => {
                state.depth = deep;
                None
            }
        };
        if let Some(at) = close {
            let rest: String = whole.chars().skip(at + 2).collect();
            state.depth = typst::comment_depth_left(&rest);
        }
        scan.raw.push(Block::Comment { close });
        return;
    }
    // What the line begins inside, for its runs to start from
    // ([`Editor::typst_frames`]). Consecutive lines inside the same brackets
    // share one copy; a raw block's fence is not code.
    let open = state.typst.frames();
    if !open.is_empty() && !head.trim_start().starts_with("```") {
        let shared = match scan.frames.last() {
            Some((_, last)) if **last == *open => last.clone(),
            _ => open.into(),
        };
        scan.frames.push((line, shared));
    }
    // A line whose opening is not all of it is copied only when the scanner
    // has to walk it: a body's, never a paragraph's.
    // A paragraph is walked for raw texts and equations only when it holds
    // a backtick or a `$`, found without copying it.
    let ticks = text.chunks().any(|c| c.contains(['`', '$']));
    // Typst's `/*`: only a line holding one is read whole (a URL's `/` is
    // not one). A line that begins in code and closes it, `]/*` under a
    // `#figure[`, is code to the scanner, and the note after its code is
    // the writing's all the same; the frames it began in say where that
    // writing starts.
    let note = opens_a_block_comment(text);
    let begun_in = match note && !state.typst.in_raw() && !state.typst.in_math() {
        true => state.typst.frames().to_vec(),
        false => Vec::new(),
    };
    let block = state
        .typst
        .feed_line_ticked(head, len, Some(ticks), || Some(text.to_string()));
    scan.raw.push(block);
    // A line that leaves a raw text open has no note open after it: a `/*`
    // before the raw text would have hidden its backticks.
    if note && !state.typst.in_raw() {
        if !begun_in.is_empty() && state.typst.frames().is_empty() {
            state.depth = typst::comment_left_in_writing(&text.to_string(), &begun_in);
        } else if !block.is_literal() {
            state.depth = typst::comment_depth_left(&text.to_string());
        }
    }
}

/// **A line's opening**, which is all the block scan reads of most lines.
///
/// A short line that lies in one of the rope's own chunks is read where it
/// lies, with no copy at all: it is shorter than the opening, so it *is* the
/// opening, character for character. Everything else — a long paragraph, a
/// line that straddles two chunks — is copied into `prefix`.
fn line_head<'r: 'p, 'p>(
    text: ropey::RopeSlice<'r>,
    len: usize,
    prefix: &'p mut String,
) -> &'p str {
    match text.chunks().next() {
        Some(chunk) if len <= crate::markdown::PREFIX && chunk.len() == text.len_bytes() => chunk,
        _ => {
            prefix.clear();
            prefix.extend(text.chars().take(crate::markdown::PREFIX));
            prefix.as_str()
        }
    }
}

/// How many bytes `a` and `b` begin with alike.
fn common_prefix(a: &ropey::Rope, b: &ropey::Rope) -> usize {
    let (mut chunks_a, mut chunks_b) = (a.chunks(), b.chunks());
    let (mut x, mut y): (&[u8], &[u8]) = (&[], &[]);
    let mut same = 0;
    loop {
        while x.is_empty() {
            match chunks_a.next() {
                Some(c) => x = c.as_bytes(),
                None => return same,
            }
        }
        while y.is_empty() {
            match chunks_b.next() {
                Some(c) => y = c.as_bytes(),
                None => return same,
            }
        }
        let n = x.len().min(y.len());
        if x[..n] != y[..n] {
            return same + x.iter().zip(y).take_while(|(p, q)| p == q).count();
        }
        same += n;
        x = &x[n..];
        y = &y[n..];
    }
}

/// How many bytes `a` and `b` end with alike, at most `most`.
fn common_suffix(a: &ropey::Rope, b: &ropey::Rope, most: usize) -> usize {
    let mut chunks_a = a.chunks_at_byte(a.len_bytes()).0.reversed();
    let mut chunks_b = b.chunks_at_byte(b.len_bytes()).0.reversed();
    let (mut x, mut y): (&[u8], &[u8]) = (&[], &[]);
    let mut same = 0;
    while same < most {
        while x.is_empty() {
            match chunks_a.next() {
                Some(c) => x = c.as_bytes(),
                None => return same,
            }
        }
        while y.is_empty() {
            match chunks_b.next() {
                Some(c) => y = c.as_bytes(),
                None => return same,
            }
        }
        let n = x.len().min(y.len()).min(most - same);
        let (tail_x, tail_y) = (&x[x.len() - n..], &y[y.len() - n..]);
        if tail_x != tail_y {
            return same
                + tail_x
                    .iter()
                    .rev()
                    .zip(tail_y.iter().rev())
                    .take_while(|(p, q)| p == q)
                    .count();
        }
        same += n;
        x = &x[..x.len() - n];
        y = &y[..y.len() - n];
    }
    same
}

/// Whether a line holds Typst's `/*`, also across two of the rope's chunks.
pub(super) fn opens_a_block_comment(text: ropey::RopeSlice) -> bool {
    if !text.chunks().any(|c| c.contains('/')) {
        return false;
    }
    let mut slash = false;
    text.chars().any(|c| {
        let opens = slash && c == '*';
        slash = c == '/';
        opens
    })
}

impl crate::zong::Bands for Editor {
    fn bands(&self, line: usize, room: usize) -> Option<std::rc::Rc<crate::zong::TableBands>> {
        self.turned_bands(line, room)
    }
}
