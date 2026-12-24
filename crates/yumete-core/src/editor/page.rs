//! The page: 橫 or 縱, folds, panes, and scrolling (#61).
//!
//! Everything about how much of the document is on screen and in which
//! direction it runs, including the second pane and what the front end is
//! asked to draw around it.

use super::*;

/// **一塊改動裏逐行的字節區間**——[`Editor::change_marks`] 的兩半各是一份。
#[cfg(test)]
pub type ChangeMarks = Vec<Vec<std::ops::Range<usize>>>;

/// How long the caret must be still before the signature is asked for again:
/// helix's `TIMEOUT` in `handlers/signature_help.rs`, which it took from VS Code.
const SIGNATURE_AGAIN: std::time::Duration = std::time::Duration::from_millis(120);

/// **What the signature float holds**: every overload the server gave, the
/// one drawn, and how it reads ([`crate::lsp::SignatureShown`]), worked out
/// when the answer came or the overload changed.
#[derive(Debug, Clone)]
pub(crate) struct SignatureFloat {
    help: crate::lsp::SignatureHelp,
    chosen: usize,
    shown: crate::lsp::SignatureShown,
    /// The opening bracket of the call it is about ([`Editor::call_bracket`]).
    call: Option<usize>,
}

impl Editor {
    // ---- Layout (Feature #61) ---------------------------------------------

    /// **Which way the text on the screen actually runs.**
    ///
    /// Not always what was asked for: **a program file is always drawn
    /// across**. Indentation and alignment are part of that language's
    /// grammar, the gutter and the diagnostics column are built on 「one line,
    /// one row」, and no writing tradition anywhere sets a program in 縱書 —
    /// a program file never opens 竪排.
    ///
    /// Warning: **The refusal is per buffer, not a setting that gets switched off.**
    /// 竪排 is 「I want to write this way」; a `.rs` is 「this one cannot be read
    /// that way」, and the second must not quietly answer the first. Open a
    /// program file in the middle of a novel and the novel is still 竪排 when
    /// you come back to it — [`Self::layout_wanted`] is what was asked for.
    ///
    /// **A side-by-side diff is across too** (#518): its two columns stand
    /// row beside row, which 縱書 has no form for. The page turns while the
    /// view is open and is back when it closes, with nothing to restore.
    pub fn layout(&self) -> Layout {
        match self.writes_code() || self.diff_is_open() {
            true => Layout::Horizontal,
            false => self.layout_wanted,
        }
    }

    /// **光標在第幾行的第幾個字**——`wrap::Measure` 拿它問一件事：這一行的行末
    /// 要不要一格給它站（[`crate::wrap::line_rows_for_caret`]）。
    pub fn caret_in_line(&self) -> (usize, usize) {
        let rope = self.current_buffer().rope();
        let at = self.sel.head().min(rope.len_chars());
        let line = rope.char_to_line(at);
        (line, at - rope.line_to_char(line))
    }

    /// Which way the reader asked for. See [`Self::layout`].
    pub fn layout_wanted(&self) -> Layout {
        self.layout_wanted
    }

    /// **The layout the reader chose**, under a table's turn as well as a
    /// program file's: what a session keeps. A drawn grid turns
    /// [`Self::layout_wanted`] horizontal and remembers what it was; this is
    /// that.
    pub fn layout_chosen(&self) -> Layout {
        self.turned_for_table.unwrap_or(self.layout_wanted)
    }

    /// **Run a view line from a session or a reload**: without
    /// asking for its prerequisites and without satisfying them. `:view-sentence
    /// off` under a horizontal config is refused by `execute` (it needs 竪排),
    /// and `!` would turn the page 竪排 to allow it; a session or a reload only
    /// wants the setting to hold its value. A program file's refusal of
    /// `:vertical` is skipped for the same reason: the layout is the reader's,
    /// and the next file may be a chapter.
    pub fn execute_quietly(&mut self, line: &str) {
        self.quiet_view = true;
        let _ = self.execute(line);
        self.quiet_view = false;
    }

    /// Whether the buffer on the screen is a program rather than a manuscript.
    pub fn writes_code(&self) -> bool {
        matches!(
            self.current_buffer().syntax(),
            crate::syntax::Syntax::Code(_)
        )
    }

    /// Whether the buffer on the screen is written in Markdown or Typst,
    /// where a line's marker and indent are structure.
    pub(super) fn writes_markup(&self) -> bool {
        use crate::syntax::Syntax;
        matches!(self.syntax(), Syntax::Markdown | Syntax::Typst)
    }

    /// **Whether a language server is there to ask about this file**: a code
    /// file, or a text file one serves (tinymist for Typst).
    pub(super) fn serves_this_file(&self) -> bool {
        self.writes_code()
            || self
                .current_buffer()
                .path()
                .is_some_and(|p| self.served.contains(p))
    }

    /// **Whether the spot `at` is code**: all of a code file,
    /// and in Typst a `#…` expression, maths, a `@reference` or `<label>`,
    /// or a code block's body. There the server answers, as in a program:
    /// `Space k` is its documentation, and completion and signature help ask
    /// it. Everywhere else is writing, where the wiki and the words answer.
    /// Markdown has no such spot: its fences hold other languages.
    ///
    /// Decided on the spot rather than the file because Typst is both: by the
    /// file, `Space k` on `#footnotes` would show the wiki, and completion
    /// would never offer a function.
    pub(super) fn server_spot(&self, at: usize) -> bool {
        match self.current_buffer().syntax() {
            crate::syntax::Syntax::Code(_) => true,
            crate::syntax::Syntax::Typst => self.typst_code_at(at),
            _ => false,
        }
    }

    /// A server is asked about the caret: the file is served and the caret
    /// is on code.
    pub(super) fn server_answers_here(&self) -> bool {
        self.serves_this_file() && self.server_spot(self.sel.head())
    }

    pub(super) fn typst_code_at(&self, at: usize) -> bool {
        use crate::markdown::{Block, Kind};
        let rope = self.current_buffer().rope();
        let at = at.min(rope.len_chars());
        let line = rope.char_to_line(at);
        let column = at - rope.line_to_char(line);
        // In Insert the caret stands after what was typed, at the end of a
        // run; in Normal it stands on a character.
        let typing = self.mode == Mode::Insert;
        // A `#` or `@` just typed opens code or a reference before there is
        // anything after it for the parser to see.
        let escaped = at > 1 && rope.char(at - 2) == '\\';
        if typing && at > 0 && matches!(rope.char(at - 1), '#' | '@') && !escaped {
            return true;
        }
        let on = |s: &crate::markdown::Span| {
            s.start <= column && (column < s.end || typing && column == s.end)
        };
        let code = |k: Kind| matches!(k, Kind::Code2 | Kind::Math | Kind::Ref | Kind::Label);
        if self.markup_runs(line).iter().any(|s| code(s.kind) && on(s)) {
            return true;
        }
        match self.block_scanned(line) {
            Block::Math { .. } => true,
            // A code body over several lines, but for the writing in its
            // `[…]`, which the runs above have marked plain.
            Block::Code { .. } if self.typst_frames(line).is_some() => {
                let plain = Kind::Token(crate::code::Token::Plain);
                !self
                    .markup_runs(line)
                    .iter()
                    .any(|s| s.kind == plain && on(s))
            }
            // Not a raw ``` block, which is a listing in whatever language it
            // names.
            Block::Code { .. } => !self.in_a_raw_block(line),
            _ => false,
        }
    }

    /// The block `line` is in, whatever is being rendered: [`Self::block_of`]
    /// says prose for everything when markup is not shown.
    fn block_scanned(&self, line: usize) -> crate::markdown::Block {
        self.scan_blocks();
        let key = (self.current_buffer().id(), self.current_buffer().revision());
        match self.block_cache.borrow().as_ref() {
            Some((cached, blocks, _)) if *cached == key => {
                blocks.get(line).copied().unwrap_or_default()
            }
            _ => crate::markdown::Block::default(),
        }
    }

    /// Whether the code block `line` is in opened with ```.
    fn in_a_raw_block(&self, line: usize) -> bool {
        let rope = self.current_buffer().rope();
        let mut first = line;
        while first > 0
            && matches!(
                self.block_scanned(first - 1),
                crate::markdown::Block::Code { .. }
            )
        {
            first -= 1;
        }
        rope.line(first)
            .chars()
            .skip_while(|c| c.is_whitespace())
            .take(3)
            .eq("```".chars())
    }

    /// **竪排時 `hjkl` 走行文還是走版面**，此刻是哪一種。
    pub fn vertical_keys(&self) -> yumete_cjk::VerticalKeys {
        self.vertical_keys
    }

    /// 撥那一格。
    pub fn set_vertical_keys(&mut self, way: yumete_cjk::VerticalKeys) {
        self.vertical_keys = way;
    }

    /// **竪排，而且 `hjkl` 跟着行文走**（出廠那一種）。
    ///
    /// 問得這麼細，是因為繪製那一層和按鍵那一層對「竪排的 `hjkl`」各有一套默認
    /// 想法：鍵那一層的代碼寫的是**視覺**那一套（`h` 往左 ＝ 下一縱），所以行文
    /// 那一套是**在門口把四個字母對調**換出來的，見 `keys.rs`。
    pub(crate) fn vertical_letters_follow_the_text(&self) -> bool {
        self.layout() == Layout::Vertical && self.vertical_keys == yumete_cjk::VerticalKeys::Logical
    }

    /// Switch the layout.
    pub fn set_layout(&mut self, layout: Layout) {
        // One choke point for a rule with three ways in — the config, `-v`, and
        // `:vertical`: a grid is read across, so table mode is horizontal. The
        // command explains the refusal; this is what makes it true.
        //
        // **Whichever surface it is drawn on** (#275): 真表格顯示 turns the
        // page for a table in the middle of a chapter too — 「照舊把整頁轉橫」
        // — so while a grid is on the screen, vertical is refused wherever the
        // grid sits. 表格操作 (`t n`) leaves the pipes on the page and does not
        // ask for the turn, so it is not this case; `t n` and `t q` are what
        // give the manuscript back, and both restore the layout the grid took.
        if layout == Layout::Vertical && self.grid_is_drawn() {
            return;
        }
        self.layout_wanted = layout;
        self.zong_motion = false;
    }

    /// How many graphemes fit in one 縱.
    pub fn zong_length(&self) -> usize {
        self.zong_length
    }

    /// How `:export` sets a page: the `[export]` settings.
    pub fn export_settings(&self) -> &crate::export::Settings {
        &self.export
    }

    /// Set how `:export` sets a page, from the `[export]` settings.
    ///
    /// A degenerate trim is refused rather than clamped: it can only come from
    /// a configuration line, and silently printing a book on paper the writer
    /// did not ask for is worse than printing it on A5.
    pub fn set_export_settings(&mut self, mut settings: crate::export::Settings) {
        if settings.paper.width == 0 || settings.paper.height == 0 {
            settings.paper = self.export.paper;
        }
        self.export = settings;
    }

    /// **One `ye --export` word** — `vertical`, `page=A5` —
    /// over the `[export]` settings for the rest of the run; `None` when it is
    /// not one of [`crate::export::WORDS`]. The same reading `:export` gives
    /// its words.
    pub fn take_export_word(&mut self, word: &str) -> Option<Result<(), String>> {
        self.export.take(word)
    }

    /// Set the 縱 wrap length. The renderer calls this once the terminal size is
    /// known, so motion and drawing agree on where the 縱 break.
    pub fn set_zong_length(&mut self, length: usize) {
        self.zong_length = length.max(1);
    }

    /// How this buffer is gridded into 縱 — the wrap length plus whether ruby is
    /// laid out. Every 縱 question takes this, so the cursor and the page can
    /// never disagree about where a row begins.
    /// The 縱 grid, **handed the same page the horizontal side is handed**.
    ///
    /// The two closures are the whole point of the shape: `hidden` is
    /// [`Self::markup_hidden_on_line`] — which knows the file's syntax, which
    /// block each line is in, and what the selection is holding open — and
    /// `folded` is [`Self::line_is_folded`], the one fold rule. They are
    /// passed in by the caller exactly as [`crate::wrap::Measure`]'s are,
    /// because a borrow cannot outlive the call that made it.
    pub fn grid_with<'a>(
        &'a self,
        hidden: &'a dyn Fn(usize) -> Vec<(usize, usize)>,
        folded: &'a dyn Fn(usize) -> bool,
        drawn: &'a dyn Fn(usize) -> Vec<crate::drawn::Run>,
        turned: &'a dyn Fn(usize) -> bool,
    ) -> Grid<'a> {
        // Through `ruby()` and `hanging_punctuation()`, not the fields: a page
        // packed tight lays out neither, and a grid that disagreed with what is
        // drawn would put the cursor somewhere the writer cannot see.
        // The stamp is what lets a page of forty 縱 lay a paragraph out once:
        // which document, and which version of it. Two numbers, hashed —
        // never the paragraph's own text, which on a chapter written as one
        // paragraph costs more to hash than to lay out.
        let mut stamp = DefaultHasher::new();
        (
            self.current_buffer().id(),
            self.current_buffer().revision(),
            // A revision does not move when the *selection* does, and a
            // selection holds a construct open — which changes the page.
            self.selection(),
            self.render as u8,
            // …and the syntax, which decides what counts as markup and does
            // not move the revision when `:syntax text` changes it.
            self.current_buffer().syntax().tag(),
        )
            .hash(&mut stamp);
        Grid::plain(self.zong_length, self.ruby())
            .with_stamp(stamp.finish().max(1))
            .with_tatechuyoko(self.tatechuyoko)
            .with_indent(self.paragraph_indent())
            .with_hidden(hidden)
            .with_folds(folded)
            .with_open_line(self.open_line())
            .with_hanging(self.hanging_punctuation())
            .with_readings(self.margin.shown())
            .with_forms(match self.render {
                Render::Off => crate::zong::Forms::Source,
                Render::Basic => crate::zong::Forms::Marks,
                Render::Full => crate::zong::Forms::Quotes,
            })
            .with_sentences(self.sentences)
            .with_drawn(drawn)
            .with_turned_tables(turned)
            // How deep a turned table's bands are is the editor's answer
            // too, for every grid built here — the page, the caret, the
            // mouse and the scroll all lay a table out alike.
            .with_bands(self)
    }

    /// The markup that is off the page on `line`, as columns within it.
    ///
    /// **Markup only** — the ruby markup is not in it, because the 縱書 page
    /// lays a reading out itself and hides the tags as part of doing so. The
    /// horizontal page, which draws the reading above the row, asks
    /// [`Self::hidden_on_line`], which is this plus the ruby tags.
    pub fn markup_hidden_on_line(&self, line: usize) -> Vec<(usize, usize)> {
        if let Some(all) = self.fold_head_hides(line) {
            return all;
        }
        self.markup_hidden_unfolded(line)
    }

    /// The markup off the page on `line` as though no fold were closed on it
    /// — what a turned table is measured from (`Editor::turned_bands`).
    pub(super) fn markup_hidden_unfolded(&self, line: usize) -> Vec<(usize, usize)> {
        let mut hidden = match self.wysiwyg() {
            false => Vec::new(),
            true => {
                let spans = self.markup_line_in(line, self.block_of(line));
                crate::markdown::hidden(&spans, self.selected_columns(line))
            }
        };
        hidden.extend(self.table_slack_off_the_page(line));
        hidden.sort_by_key(|&(from, _)| from);
        hidden
    }

    /// **A table cell's own padding, off a 竪排 page**: the cells stay
    /// compact and the header lines up.
    ///
    /// Two kinds of space live between a wall and the writing, and 竪排 can
    /// afford neither:
    ///
    /// - **The cushions** a cell is written with (`| 級別 |`). 橫排 they cost
    ///   one 漢字 of width and keep the text off the wall; stood on end they
    ///   cost a **row each**, and a four-column table spends eight rows of the
    ///   page on nothing.
    /// - **The padding the file itself carries.** A table squared up in the
    ///   file — which is what this editor writes — has runs of spaces inside
    ///   its cells, and those are measured in **cells**. A 縱 counts 字: six
    ///   spaces after 「級別」 are six rows, while the 「總監察」 under it has
    ///   four, so the bands drift apart and the header ends up beside the
    ///   wrong one. It only shows on a file that has been squared up — a
    ///   hand-typed table looks fine.
    ///
    /// What replaces both is the padding the row's own bands lay out, in
    /// slots (`zong::turned_row`). The `|` stays: it is the character the band
    /// rule is drawn from.
    ///
    /// The rule row keeps **one** dash (and its `:` markers) for the same
    /// reason: its dashes are counted in cells too, and the wall is re-filled
    /// to the band's depth by the same padding as everything else.
    pub(super) fn table_slack_off_the_page(&self, line: usize) -> Vec<(usize, usize)> {
        // Folded or not: a turned table is measured from its rows as their
        // text has them (`Editor::turned_bands`).
        if !self.line_turns(line) {
            return Vec::new();
        }
        let Some(text) = self.line_text(line) else {
            return Vec::new();
        };
        let chars: Vec<char> = text.trim_end_matches(['\n', '\r']).chars().collect();
        let ruled = crate::mdtable::rule_of(&text).is_some();
        let mut off = Vec::new();
        for ((start, end), (from, to)) in crate::mdtable::boxes(&text)
            .into_iter()
            .zip(crate::mdtable::cells(&text))
        {
            let end = end.min(chars.len());
            let (from, to) = (from.min(end), to.min(end));
            if start < from {
                off.push((start, from));
            }
            if to < end {
                off.push((to, end));
            }
            if ruled && to > from {
                // **One dash, and nothing else** — the alignment markers go
                // with the rest. They say something the file says, but turned
                // they do not: the rule row *is* the wall running down the 縱,
                // and `:` has no wall glyph, so a `:-:` would come out as two
                // stray colons with the wall between them — and because that
                // cell would keep three characters where `---` keeps one,
                // **every band in the table would go three slots deep**.
                // The alignment itself still holds — a band sets its cells at
                // its head, middle or foot as the column says
                // (`zong::turned_row`) — only its markers have nowhere to go.
                let keep = (from..to)
                    .find(|&i| chars.get(i) == Some(&'-'))
                    .unwrap_or(from);
                if from < keep {
                    off.push((from, keep));
                }
                if keep + 1 < to {
                    off.push((keep + 1, to));
                }
            }
        }
        off.sort_unstable();
        off
    }

    /// Whether `line` is left off the page altogether (Feature #159).
    ///
    /// **The blank line between two indented paragraphs.** A Chinese paragraph
    /// is marked one way or the other — a blank line, or an indent — and never
    /// both; but the *file* is Markdown, where the blank line is what makes it
    /// a paragraph at all. So the file keeps it and the page leaves it out,
    /// which is the same bargain 所見即所得 makes with `**`.
    ///
    /// Three things are never folded: the line the cursor is on (or you could
    /// not see what you were typing into), a run of two or more blank lines (a
    /// writer who typed two meant something by the second — it is a scene
    /// break), and anything inside a fence or a page's metadata, where a blank
    /// line is content.
    pub fn line_is_folded(&self, line: usize) -> bool {
        // **Inside a closed fold**, whatever the rest says.
        if self.fold_hides(line) {
            return true;
        }
        // A side-by-side diff keeps every line but the closed runs above.
        if self.diff_in_view() {
            return false;
        }
        // 中階 draws the indent and keeps the blank line: adding two squares
        // takes nothing away, folding a line does (#283).
        if self.indent == 0 || !self.indent_folds {
            return false;
        }
        if line == self.cursor_line() {
            return false;
        }
        // The blank line above the paragraph the cursor is in comes back with
        // it: that paragraph is shown as the file has it.
        if self.open_line() == Some(line + 1) {
            return false;
        }
        self.remember_folds();
        let cache = self.fold_cache.borrow();
        cache
            .as_ref()
            .and_then(|(_, map, _)| map.get(line).copied())
            .unwrap_or(false)
    }

    /// **The blank lines the paragraph indent takes off the page**, one flag
    /// per line, **wherever the cursor is**: what [`Self::line_is_folded`]
    /// asks less the two lines it gives back around the cursor, so the answer
    /// stays the same for as long as the text does. `None` when the indent
    /// folds nothing. A scrollbar estimating the page's rows reads this.
    pub fn blank_lines_off_the_page(&self) -> Option<std::cell::Ref<'_, [bool]>> {
        if self.indent == 0 || !self.indent_folds || self.diff_in_view() {
            return None;
        }
        self.remember_folds();
        std::cell::Ref::filter_map(self.fold_cache.borrow(), |cache| {
            cache.as_ref().map(|(_, map, _)| map.as_slice())
        })
        .ok()
    }

    /// The span of lines a fold must not touch, because what is written there
    /// is not prose: a fence, a page's metadata, a table.
    ///
    /// One span rather than a set, because it travels in the [`Grid`], which
    /// is a `Copy` value every 縱 question is handed. A manuscript has none of
    /// these at all and the span is empty; a file with one fence loses folding
    /// only around it.
    #[cfg(test)]
    pub fn fold_free_span(&self) -> (usize, usize) {
        self.remember_folds();
        self.fold_cache
            .borrow()
            .as_ref()
            .map(|(_, _, span)| *span)
            .unwrap_or((usize::MAX, 0))
    }

    /// The paragraph shown **as the file has it**: no indent, and its blank
    /// line back (Feature #159).
    ///
    /// **Wherever the cursor is**, not only in Insert. The paragraph you are
    /// standing in is shown as the file has it — no opening squares, and the
    /// blank line above it back — so there is never a question about what is
    /// really there. It costs almost no movement: exactly one blank line is
    /// open at a time, so crossing from one paragraph to the next closes one
    /// and opens another and the page below does not shift.
    pub fn open_line(&self) -> Option<usize> {
        match self.indent > 0 && self.indent_folds {
            true => Some(self.cursor_line()),
            false => None,
        }
    }

    /// Work out the fold map for the buffer as it stands, once per edit.
    fn remember_folds(&self) {
        let buffer = self.current_buffer();
        let key = (buffer.id(), buffer.revision());
        if let Some((cached, _, _)) = self.fold_cache.borrow().as_ref() {
            if *cached == key {
                return;
            }
        }
        let rope = buffer.rope();
        let lines = rope.len_lines();
        let blank = |l: usize| l < lines && rope.line(l).chars().all(char::is_whitespace);
        let blocks = self.blocks_through(lines.saturating_sub(1));
        let prose = |l: usize| {
            matches!(
                blocks.get(l).copied().unwrap_or_default(),
                crate::markdown::Block::Prose | crate::markdown::Block::Quote { .. }
            )
        };
        let map: Vec<bool> = (0..lines)
            .map(|l| {
                l > 0 && l + 1 < lines && blank(l) && !blank(l - 1) && !blank(l + 1) && prose(l)
            })
            .collect();
        // …and where the vertical page, which cannot carry the map, must not
        // fold: the span holding the two blocks where a **blank line is
        // content**, which is a fence and a page's metadata. Not every block
        // that is not prose — a novel's chapter headings are not prose either,
        // and taking the span from the first heading to the last would be the
        // whole book, which is how 縱書 came to fold nothing at all.
        let span = (0..lines)
            .filter(|&l| {
                matches!(
                    blocks.get(l).copied().unwrap_or_default(),
                    crate::markdown::Block::Code { .. } | crate::markdown::Block::FrontMatter
                )
            })
            .fold((usize::MAX, 0usize), |(first, last), l| {
                (first.min(l), last.max(l))
            });
        *self.fold_cache.borrow_mut() = Some((key, map, span));
    }

    /// How many squares open a paragraph, as the page is drawn.
    ///
    /// **Not** masked by `:view-margin never`, unlike the readings, the hung 句讀
    /// and the ticks. Those each cost a *column* beside the 縱 — the lane that
    /// setting is about. The indent costs two squares at the head of a
    /// paragraph, and it is the one thing on a packed page that says where a
    /// paragraph begins: it is what replaces the blank line, which costs a
    /// whole 縱.
    pub fn paragraph_indent(&self) -> usize {
        self.indent
    }

    /// How many pages the horizontal page is cut into, side by side.
    pub fn pages_horizontal(&self) -> usize {
        self.pages_horizontal.max(1)
    }

    /// Cut the horizontal page into `n` pages.
    pub fn set_pages_horizontal(&mut self, n: usize) {
        self.pages_horizontal = n.clamp(1, 4);
        self.status = self.pages_horizontal_report();
    }

    /// What a bare `:view-pages-horizontal` answers.
    pub(super) fn pages_horizontal_report(&self) -> String {
        match self.pages_horizontal {
            1 => say!("layout.pages-horizontal-one"),
            n => say!("layout.pages-horizontal", n),
        }
    }

    /// How many pages the vertical page is cut into, one above the other (段組).
    pub fn pages_vertical(&self) -> usize {
        self.pages_vertical.max(1)
    }

    /// Cut the vertical page into `n` pages.
    pub fn set_pages_vertical(&mut self, n: usize) {
        self.pages_vertical = n.clamp(1, 4);
        self.status = self.pages_vertical_report();
    }

    /// Cut the page in use into `n` pages: the vertical one on a vertical
    /// page, the horizontal one otherwise (`空格 , 1`–`4`).
    pub(super) fn set_pages_here(&mut self, n: usize) {
        match self.layout() == Layout::Vertical {
            true => self.set_pages_vertical(n),
            false => self.set_pages_horizontal(n),
        }
    }

    /// How many pages the page in use is cut into.
    pub(super) fn pages_here(&self) -> usize {
        match self.layout() == Layout::Vertical {
            true => self.pages_vertical(),
            false => self.pages_horizontal(),
        }
    }

    /// What a bare `:view-pages-vertical` answers.
    pub(super) fn pages_vertical_report(&self) -> String {
        match self.pages_vertical {
            1 => say!("layout.pages-vertical-one"),
            n => say!("layout.pages-vertical", n),
        }
    }

    /// Set the first-line indent, in squares.
    pub fn set_indent(&mut self, n: usize) {
        self.indent = n.min(8);
        self.status = self.indent_report();
    }

    /// What the reader is told about the indent — the width **and** whether the
    /// blank line between paragraphs is folded, because those are two questions
    /// (#283) and a report that answers one of them leaves the other to guess.
    pub(super) fn indent_report(&self) -> String {
        match self.indent_level() {
            Render::Off => say!("layout.first-line-indent-off"),
            Render::Basic => say!("layout.first-line-indent-kept", self.indent),
            Render::Full => say!("layout.first-line-indent-folded", self.indent),
        }
    }

    /// Whether 句讀 hang in the margin beside the character they follow.
    pub fn hanging_punctuation(&self) -> bool {
        self.hanging && self.margin.shown()
    }

    /// Set whether 句讀 hang in the margin, returning the new state.
    pub fn set_hanging_punctuation(&mut self, on: bool) -> bool {
        self.hanging = on;
        self.hanging
    }

    /// How many half-width characters share a slot (緃中横); `0` for none.
    /// `[editor] heading_folds`.
    pub fn set_heading_folds(&mut self, on: bool) {
        if self.heading_folds != on {
            self.heading_folds = on;
            self.fold_generation += 1;
        }
    }

    /// `[editor] block_comment_lines`.
    pub fn set_block_comment_lines(&mut self, on: bool) {
        self.block_comment_lines = on;
    }

    pub fn set_tatechuyoko(&mut self, at_most: usize) {
        self.tatechuyoko = at_most.min(crate::zong::TATECHUYOKO_MAX);
    }

    /// Which ruby dialects are being laid out **on the page as it is drawn**.
    ///
    /// **Not** masked by `:view-margin never`. The dialects decide whether the
    /// markup is *read* — tags off the page, base where it belongs — and a page
    /// with no margin still reads it; what it does not do is lay the reading
    /// out, which is [`crate::zong::Grid::readings`] down the page and the row
    /// above not being bought across it. Masking the dialects instead, which is
    /// what `:view-dense` did, left the `<ruby>…<rt>…</rt></ruby>` source on the
    /// page for anybody to read.
    ///
    /// The configured set, whatever `:ruby-html` and friends say about drawing
    /// them, is [`Self::ruby_configured`].
    pub fn ruby(&self) -> Dialects {
        if !self.ruby_drawn {
            return Dialects::NONE;
        }
        self.ruby_configured()
    }

    /// The dialects the writer asked for, whatever the page is doing with them.
    ///
    /// The brace form ([`crate::ruby::Dialect::Markdown`]) is in it where
    /// `:ruby-markdown` put it, and otherwise in a Markdown file only.
    pub fn ruby_configured(&self) -> Dialects {
        let mut set = self.ruby;
        if !self.reads_braces() {
            set.remove(crate::ruby::Dialect::Markdown);
        }
        set
    }

    /// Whether the brace form is a reading in this buffer: as `:ruby-markdown`
    /// said, or else in a Markdown file.
    pub(crate) fn reads_braces(&self) -> bool {
        self.ruby_markdown
            .unwrap_or(self.current_buffer().syntax() == crate::syntax::Syntax::Markdown)
    }

    /// Replace the set of dialects being laid out.
    pub fn set_ruby(&mut self, dialects: Dialects) {
        self.ruby = dialects;
    }

    /// Start laying out one more dialect, keeping the others.
    pub fn render_ruby(&mut self, dialect: crate::ruby::Dialect, on: bool) {
        if dialect == crate::ruby::Dialect::Markdown {
            self.ruby_markdown = Some(on);
        }
        if on {
            self.ruby.insert(dialect);
            // Naming a spelling is asking to see it. `:ruby-typst` on a page
            // at 中階 that then drew nothing would be a command with no effect
            // and no complaint — the shape of bug #283 is about.
            self.ruby_drawn = true;
        } else {
            self.ruby.remove(dialect);
            self.ruby_drawn &= !self.ruby.is_empty();
        }
    }

    /// Where the cursor sits in the 縱 grid (for the status line).
    pub fn zong_position(&self) -> zong::Position {
        let hidden = |line: usize| self.markup_hidden_on_line(line);
        let folded = |line: usize| self.line_is_folded(line);
        let drawn = |line: usize| self.drawn_runs_on_line(line);
        let turned = |line: usize| self.line_is_table_row(line);
        let grid = self.grid_with(&hidden, &folded, &drawn, &turned);
        zong::position(self.current_buffer().rope(), self.caret(), grid)
    }
}

/// A flavour level as the report and `:keymap` say it.
pub(crate) fn flavor_level_word(level: yumete_cjk::FlavorLevel) -> String {
    match level {
        yumete_cjk::FlavorLevel::Off => say!("keys.flavor.off"),
        yumete_cjk::FlavorLevel::Basic => say!("keys.flavor.basic"),
        yumete_cjk::FlavorLevel::Full => say!("keys.flavor.full"),
    }
}

impl Editor {
    /// The yumete flavour in force (`:keymap-yumete-flavor`, `[keys] flavor`).
    pub fn flavor(&self) -> &yumete_cjk::Flavor {
        &self.flavor
    }

    /// Lay a flavour: the config's level and its items.
    pub fn set_flavor(&mut self, flavor: yumete_cjk::Flavor) {
        self.flavor = flavor;
        // The flavour moves which keys open a group (vim's Space).
        self.lay_aliases();
    }

    /// Move the level and keep the items written by name.
    pub fn set_flavor_level(&mut self, level: yumete_cjk::FlavorLevel) {
        self.flavor.level = level;
        self.lay_aliases();
    }

    /// **Whether one item of the flavour is on** under the keymap in force.
    /// Every place an item changes asks this, never the level: which levels
    /// and keymaps an item belongs to is the item's own data.
    pub fn flavor_on(&self, item: yumete_cjk::FlavorItem) -> bool {
        self.flavor.on(item, self.key_preset)
    }

    /// **`d`/`c` 進不進寄存器** —— 風味裏 `delete_keeps_register` 那一項問出來的
    /// 樣子，正文和格子一起問它。
    pub fn yank_on_delete(&self) -> bool {
        !self.flavor_on(yumete_cjk::FlavorItem::DeleteKeepsRegister)
    }

    /// **What the flavour is now** — the level, how many of this keymap's
    /// items are on, and then only the items worth a word: one written by
    /// name in `[keys.flavor_items]`, and one whose keys `[keys.normal]` or
    /// `[keys.insert]` has taken. Every item is on the settings panel's
    /// flavour page and in the generated reference; a status line of 28
    /// cannot be read.
    ///
    /// Warning: **a taken item has to say so**, or the line reads 「`d`/`c` do
    /// not fill the register」 while `d` does something else — the alias
    /// layer rewrites the key before the flavour is read.
    pub(super) fn flavor_report(&self) -> String {
        let here: Vec<yumete_cjk::FlavorItem> = yumete_cjk::FlavorItem::ALL
            .iter()
            .copied()
            .filter(|item| item.info().keymaps.contains(&self.key_preset))
            .collect();
        let on = here.iter().filter(|item| self.flavor_on(**item)).count();
        let mut parts = vec![
            flavor_level_word(self.flavor.level),
            say!("keys.flavor.count", on, here.len()),
        ];
        for item in here {
            let info = item.info();
            let normal = self.normal_lines_in_force();
            let aliases = match info.insert {
                true => &self.insert_aliases,
                false => &normal,
            };
            let written = |k: &str| yumete_cjk::actions::written(k);
            // The keys under this keymap (`g\`` under vim, not `` ` ``).
            let taken: Vec<&str> = item
                .keys_under(self.key_preset)
                .iter()
                .copied()
                .filter(|key| aliases.keys().any(|k| written(k) == written(key)))
                .collect();
            if taken.is_empty() && !self.flavor.set_by_name(item) {
                continue;
            }
            let state = match self.flavor_on(item) {
                true => say!("keys.flavor.on"),
                false => say!("keys.flavor.off"),
            };
            let label = crate::messages::say(info.label, &[]);
            parts.push(match taken.is_empty() {
                true => say!("keys.flavor.item-is", label, state),
                false => say!(
                    "keys.flavor.item-taken",
                    label,
                    state,
                    taken.join(" "),
                    match info.insert {
                        true => "[keys.insert]",
                        false => "[keys.normal]",
                    }
                ),
            });
        }
        say!("keys.flavor-is", parts.join(" · "))
    }

    /// Install the reader's own Normal-mode aliases (`[keys.normal]`).
    pub fn set_key_aliases<C: crate::editor::BindingCommands>(
        &mut self,
        aliases: HashMap<String, C>,
    ) {
        self.user_aliases = aliases
            .into_iter()
            .map(|(k, v)| (k, v.into_commands()))
            .collect();
        self.lay_aliases();
    }

    /// Install select mode's own lines (`[keys.select]`), laid over the
    /// Normal-mode ones while a selection is being extended.
    pub fn set_select_aliases<C: crate::editor::BindingCommands>(
        &mut self,
        aliases: HashMap<String, C>,
    ) {
        self.user_select = aliases
            .into_iter()
            .map(|(k, v)| (k, v.into_commands()))
            .collect();
        self.lay_aliases();
    }

    /// Install one keymap's own lines (`[keys.helix.*]`, `[keys.vim.*]`),
    /// laid after the shared ones while that keymap is in force.
    pub fn set_keymap_aliases<C: crate::editor::BindingCommands>(
        &mut self,
        keymap: yumete_cjk::KeyPreset,
        normal: HashMap<String, C>,
        select: HashMap<String, C>,
        insert: HashMap<String, C>,
    ) {
        let lines = |m: HashMap<String, C>| -> HashMap<String, Vec<String>> {
            m.into_iter().map(|(k, v)| (k, v.into_commands())).collect()
        };
        let labels = std::mem::take(&mut self.keymap_user[keymap_index(keymap)].labels);
        let shapes = std::mem::take(&mut self.keymap_user[keymap_index(keymap)].shapes);
        self.keymap_user[keymap_index(keymap)] = crate::editor::KeymapLines {
            normal: lines(normal),
            select: lines(select),
            insert: lines(insert),
            labels,
            shapes,
        };
        self.lay_aliases();
    }

    /// **The reader's own Normal-mode lines in force**:
    /// the shared ones, then this keymap's own over them, by the internal
    /// spelling of their keys. What the which-key menu, the sidebar, the
    /// flavour report and `:keymap-actions` read, so a line in
    /// `[keys.vim.normal]` counts wherever one in `[keys.normal]` does.
    pub(super) fn normal_lines_in_force(&self) -> HashMap<String, Vec<String>> {
        self.normal_lines_of(self.key_preset)
    }

    /// The same under `keymap`, in force or not.
    pub(super) fn normal_lines_of(
        &self,
        keymap: yumete_cjk::KeyPreset,
    ) -> HashMap<String, Vec<String>> {
        let own = &self.keymap_user[keymap_index(keymap)];
        self.user_aliases
            .iter()
            .chain(own.normal.iter())
            .map(|(k, v)| (yumete_cjk::actions::written(k), v.clone()))
            .collect()
    }

    /// The names the reader gave groups (`label`), this keymap's own over
    /// the shared ones.
    #[cfg(test)]
    pub(super) fn key_label_for(&self, keys: &str) -> Option<&String> {
        self.keymap_user[keymap_index(self.key_preset)]
            .labels
            .get(keys)
            .or_else(|| self.key_labels.get(keys))
    }

    /// One keymap's own group names (`label` in `[keys.helix.normal.…]`).
    pub fn set_keymap_labels(
        &mut self,
        keymap: yumete_cjk::KeyPreset,
        labels: HashMap<String, String>,
    ) {
        self.keymap_user[keymap_index(keymap)].labels = labels
            .into_iter()
            .map(|(k, v)| (yumete_cjk::actions::written(&k), v))
            .collect();
        self.lay_aliases();
    }

    /// **How the reader's tables were written**: which keys
    /// are groups, the order of the lines, a command row's own text.
    pub fn set_key_shapes(&mut self, shapes: yumete_cjk::KeyShapes) {
        self.key_shapes = shapes;
        self.lay_aliases();
    }

    /// The same for one keymap's own tables (`[keys.helix.*]`, `[keys.vim.*]`).
    pub fn set_keymap_shapes(
        &mut self,
        keymap: yumete_cjk::KeyPreset,
        shapes: yumete_cjk::KeyShapes,
    ) {
        self.keymap_user[keymap_index(keymap)].shapes = shapes;
        self.lay_aliases();
    }

    /// The names of the reader's own groups (`label` in `[keys.normal.…]`),
    /// by the keys that open them as written in the config.
    pub fn set_key_labels(&mut self, labels: HashMap<String, String>) {
        self.key_labels = labels
            .into_iter()
            .map(|(k, v)| (yumete_cjk::actions::written(&k), v))
            .collect();
        self.lay_aliases();
    }

    /// **Set the keys with the setters in `set`, and lay the trees once**
    /// after them: a config's fifteen setters each laid all four.
    pub fn lay_keys_once(&mut self, set: impl FnOnce(&mut Editor)) {
        let was = std::mem::replace(&mut self.keys_on_hold, true);
        set(self);
        self.keys_on_hold = was;
        self.lay_aliases();
    }

    /// Lay a shipped keymap under the reader's aliases (`:keymap`, #428).
    pub fn set_key_preset(&mut self, preset: yumete_cjk::KeyPreset) {
        self.key_preset = preset;
        self.lay_aliases();
    }

    /// **哪些鍵走得出一行的兩頭**（vim 的 `whichwrap`，vim 鍵位專用）。
    /// 存檔時缺的那個行尾補不補——`[editor] insert_final_newline`。
    pub fn set_insert_final_newline(&mut self, on: bool) {
        self.insert_final_newline = on;
    }

    /// 同上，存檔那幾支問它：**這個檔的 `.editorconfig` 說了就照它**，没說纔是這一格。
    /// 說 `false` 只是不補，已有的那個行尾從不拿掉。
    pub fn insert_final_newline(&self) -> bool {
        self.current_buffer()
            .editorconfig()
            .final_newline
            .unwrap_or(self.insert_final_newline)
    }

    pub fn set_which_wrap(&mut self, flags: String) {
        self.which_wrap = flags;
    }

    /// 此刻那幾個字母。
    pub fn which_wrap(&self) -> &str {
        &self.which_wrap
    }

    /// Which shipped keymap is laid under the reader's aliases.
    pub fn key_preset(&self) -> yumete_cjk::KeyPreset {
        self.key_preset
    }

    /// The preset's lines, then the reader's own over them.
    ///
    /// **左邊那一串在這裏翻成內部拼法**：`A-d` 存成
    /// [`yumete_cjk::actions::ALT`] ＋ `d`，`C-o` 存成那個控制字節。不翻的話
    /// 配置裏寫 `"A-d" = …` 綁的是 `A`、`-`、`d` 三個鍵連按——那個鍵永遠按不出來，
    /// 而配置照收、一聲不吭。一處翻，兩層（預設表和使用者那一層）都算。
    pub(super) fn lay_aliases(&mut self) {
        if self.keys_on_hold {
            return;
        }
        let preset = preset_lines(self.key_preset);
        // The shared lines, then this keymap's own over them; none of the
        // reader's while `:normal!` runs.
        let own = match self.plain_keys {
            true => KeymapLines::default(),
            false => self.keymap_user[keymap_index(self.key_preset)].clone(),
        };
        let written = |lines: &HashMap<String, Vec<String>>| -> Vec<(String, Vec<String>)> {
            lines
                .iter()
                .map(|(k, v)| (yumete_cjk::actions::written(k), v.clone()))
                .collect()
        };
        let user: Vec<(String, Vec<String>)> = match self.plain_keys {
            true => Vec::new(),
            false => written(&self.user_aliases)
                .into_iter()
                .chain(written(&own.normal))
                .collect(),
        };
        self.insert_aliases = match self.plain_keys {
            true => HashMap::new(),
            false => written(&self.user_insert)
                .into_iter()
                .chain(written(&own.insert))
                .collect(),
        };
        self.insert_held.clear();
        let mut all = preset.clone();
        all.extend(user);
        // vim's `x`, `s`, `S`, `D`, `C` and `Y` are written for Normal mode
        // (`;{n}D`, `@cc`, `@d$`); in Visual mode they are its own delete,
        // change and yank, the capitals of whole lines, and vim-surround's
        // `S` (`vim_*` and `surround_add` in the table).
        // The reader's own lines come after, so an `x` of theirs holds in
        // Visual mode too.
        let mut select_preset = preset.clone();
        for key in self.key_preset.normal_only() {
            select_preset.remove(&yumete_cjk::actions::written(key));
        }
        let lines = |select: bool, grid: bool| self.layers(&own, select, grid);
        let (normal, select, table, table_select) = (
            lines(false, false),
            lines(true, false),
            lines(false, true),
            lines(true, true),
        );
        self.normal_tree = self.lay_tree(&preset, &normal, false);
        self.select_tree = self.lay_tree(&select_preset, &select, true);
        self.table_tree = self.lay_tree(&preset, &table, false);
        self.table_select_tree = self.lay_tree(&select_preset, &table_select, true);
        self.key_aliases = all;
        self.alias_held.clear();
        self.node_held = None;
    }

    /// Each tree's layers: the shared tables, then the keymap's own over
    /// them; select mode's and a grid's over Normal mode's.
    fn layers(&self, own: &KeymapLines, select: bool, grid: bool) -> super::keymap::Lines {
        let shared = &self.key_shapes;
        let mut lines = super::keymap::Lines::default();
        if self.plain_keys {
            return lines;
        }
        lines.add(&self.user_aliases, &shared.normal);
        lines.add(&own.normal, &own.shapes.normal);
        if select {
            lines.add(&self.user_select, &shared.select);
            lines.add(&own.select, &own.shapes.select);
        }
        if grid {
            lines.add(&self.user_table, &shared.table);
        }
        lines.name(&self.key_labels);
        lines.name(&own.labels);
        lines
    }

    /// **Normal mode's tree under `keymap`**, the reader's lines laid over
    /// its preset as [`Self::lay_aliases`] lays the one in force. For
    /// `:keymap-actions`, whose column for the keymap not in force must
    /// leave out a key the reader made a group under it too.
    pub(super) fn normal_tree_of(
        &mut self,
        keymap: yumete_cjk::KeyPreset,
    ) -> super::keymap::KeyTree {
        if keymap == self.key_preset {
            return self.normal_tree.clone();
        }
        let own = self.keymap_user[keymap_index(keymap)].clone();
        let lines = self.layers(&own, false, false);
        self.lay_tree(&preset_lines(keymap), &lines, false)
    }

    /// **The runs at the top level in force now** (`keymap.rs`): the
    /// preset's and the reader's that do not walk into a group.
    pub(super) fn aliases(&self) -> &HashMap<String, Vec<String>> {
        &self.tree().runs
    }

    /// Install a table grid's own lines (`[keys.table]`).
    pub fn set_table_aliases<C: crate::editor::BindingCommands>(
        &mut self,
        aliases: HashMap<String, C>,
    ) {
        self.user_table = aliases
            .into_iter()
            .map(|(k, v)| (k, v.into_commands()))
            .collect();
        self.lay_aliases();
    }

    /// Take a pending `:scheme` request, if one is waiting for the IME.
    ///
    /// The core cannot reach the IME — it does not know one exists — so a
    /// scheme change is left here and the front end answers with
    /// [`Self::set_status`].
    pub fn take_scheme_request(&mut self) -> Option<String> {
        self.scheme_request.take()
    }

    /// **Hand one back**: this front end could not answer it, and something
    /// later might.
    ///
    /// The offscreen path (`--shot`) takes the request after every key so it
    /// can honour the ones that only change a setting, and leaves the rest
    /// where it found them — those are reported at the end as 「nobody acted
    /// on this」, which is a line a reviewer needs to see.
    pub fn defer_scheme_request(&mut self, tag: String) {
        self.scheme_request = Some(tag);
    }

    /// The other work area, if the page is split.
    pub fn other_pane(&self) -> Option<&Pane> {
        self.panes.get(&self.other_window()?)
    }

    /// The first window in screen order that is not the live one.
    pub fn other_window(&self) -> Option<crate::window::WindowId> {
        self.windows.leaves().into_iter().find(|&w| w != self.live)
    }

    /// The tree of windows, for the front end to lay out.
    pub fn windows(&self) -> &crate::window::Windows {
        &self.windows
    }

    /// The window holding the keys.
    /// **Give the keys to `window`** (a click on it): from another window,
    /// or from a sidebar that had them.
    pub fn focus_window(&mut self, window: crate::window::WindowId) {
        if self.windows.has(window) && (window != self.live || self.panel_focus().is_some()) {
            self.go_to_region(super::sidebar::Region::Window(window));
        }
    }

    /// **The wheel over a window**: that window's page scrolls, and the keys
    /// stay where they are, in a window or a sidebar — what helix does
    /// (`ui/editor.rs`, the view under the pointer scrolled and the focus
    /// left alone) and what vim does with `mouse=a`. The window with the
    /// keys scrolls as [`Self::scroll`] moves it; a preview with the keys
    /// takes the rows as its own scroll keys give them; any other window
    /// scrolls in place (`Self::scroll_in_place`), measured as `drawn`
    /// says its last frame was (`None`: at the live window's width, with
    /// no frame to scroll, so its caret walks the steps instead). A preview without the keys does not
    /// scroll: its page is moved by the keys in it.
    ///
    /// The answer is the span of text a window without the keys is left
    /// showing, a guess for the front end to keep as that window's last
    /// frame until the next one is drawn, so a flick faster than the
    /// frames still adds up. The live window keeps its own guess.
    pub fn scroll_window(
        &mut self,
        window: crate::window::WindowId,
        amount: usize,
        back: bool,
        drawn: Option<DrawnWindow>,
    ) -> Option<(usize, usize)> {
        if !self.windows.has(window) {
            return None;
        }
        if self.is_page_window(window) {
            if window == self.live && self.page_window_has_the_keys() {
                let rows = i32::try_from(amount).unwrap_or(i32::MAX);
                self.page_steps
                    .push(PageStep::Rows(if back { -rows } else { rows }));
            }
            return None;
        }
        match window == self.live {
            true => {
                self.scroll(amount, back);
                None
            }
            false => self.scroll_in_place(window, amount, back, drawn),
        }
    }

    /// **Scroll a window without the keys where it stands**: its own place,
    /// file, folds, grid and last frame stood in for the live window's for
    /// the length of [`Self::scroll`], and the live window's put back after,
    /// so all the scroll leaves behind is that window's caret, pushed in as
    /// far as its scrolloff, and the row the caret sits on in its page
    /// ([`Self::pane_aims`]), which the page is drawn around.
    ///
    /// Nothing else about the window changes — the mark a preview was
    /// opened to show, its caption and the `Esc` that puts it away stay —
    /// and nothing about the live window does either: the keys never
    /// move, so the sidebars, the language server's questions and what is
    /// remembered about the live file are not touched, as a step into the
    /// window and back would touch them.
    fn scroll_in_place(
        &mut self,
        window: crate::window::WindowId,
        amount: usize,
        back: bool,
        drawn: Option<DrawnWindow>,
    ) -> Option<(usize, usize)> {
        let pane = self.panes.get(&window)?;
        let index = self.buffer_with(pane.buffer)?;
        let len = self.buffers[index].rope().len_chars();
        let (cursor, anchor) = (pane.cursor.min(len), pane.anchor.min(len));
        let (goal, slot, extend) = (pane.goal_column, pane.goal_slot, pane.extend);
        let grid = pane.table.view().cloned();
        let (live, current, sel, was_extending) =
            (self.live, self.current, self.sel.clone(), self.extend);
        let (status, wrap) = (self.status.clone(), self.viewing_wrap.get());
        let (span, lines, aim) = (self.page_span, self.page_lines, self.aim.take());
        let top_row = self.page_top_row.take();
        let table = std::mem::replace(&mut self.table, grid);
        self.live = window;
        self.current = index;
        self.sel.keep_primary();
        self.sel.set_head(cursor);
        self.sel.set_anchor(anchor);
        self.sel.set_goal(goal);
        self.sel.set_goal_slot(slot);
        self.extend = extend;
        if let Some(drawn) = drawn {
            self.viewing_wrap.set(Some(self.wrap_for(drawn.width)));
            if self.layout() == Layout::Horizontal {
                self.page_lines = drawn.rows.max(1);
            }
        }
        let given = drawn.and_then(|d| d.span).unwrap_or_default();
        self.page_span = given;
        self.scroll(amount, back);
        let (head, anchor, goal, slot) = (
            self.sel.head(),
            self.sel.anchor(),
            self.sel.goal(),
            self.sel.goal_slot(),
        );
        let left = (self.page_span != given).then_some(self.page_span);
        match std::mem::replace(&mut self.aim, aim) {
            Some(aimed) => self.pane_aims.insert(window, aimed),
            None => self.pane_aims.remove(&window),
        };
        let grid = std::mem::replace(&mut self.table, table);
        self.live = live;
        self.current = current;
        self.sel = sel;
        self.extend = was_extending;
        self.status = status;
        self.viewing_wrap.set(wrap);
        self.page_span = span;
        self.page_top_row = top_row;
        self.page_lines = lines;
        if let Some(pane) = self.panes.get_mut(&window) {
            pane.cursor = head;
            pane.anchor = anchor;
            pane.goal_column = goal;
            pane.goal_slot = slot;
            if let super::PaneTable::Kept { view, .. } = &mut pane.table {
                *view = grid;
            }
        }
        left
    }

    pub fn live_window(&self) -> crate::window::WindowId {
        self.live
    }

    /// What a window other than the live one shows.
    pub fn pane_of(&self, window: crate::window::WindowId) -> Option<&Pane> {
        (window != self.live)
            .then(|| self.panes.get(&window))
            .flatten()
    }

    /// How a new split lies by default: below on a horizontal page, beside
    /// on a 縱書 page (where a column is the unit, so the cut goes between
    /// columns).
    pub(super) fn default_split(&self) -> crate::window::Split {
        match self.layout() {
            Layout::Vertical if !self.grid_has_the_pane() => crate::window::Split::Beside,
            _ => crate::window::Split::Below,
        }
    }

    /// Which half of the screen holds the keys (0 = the first drawn).
    pub fn live_pane(&self) -> usize {
        self.windows.index_of(self.live).unwrap_or(0)
    }

    /// Open the other work area, showing `at` in the current buffer.
    ///
    /// It opens **where you are standing**: nothing moves, which is the whole
    /// point — the second area is for reading a place without leaving the one
    /// you are in.
    pub fn open_split(&mut self, at: usize, highlight: Option<(usize, usize)>, caption: String) {
        self.split_live(self.default_split(), at, highlight, caption);
    }

    /// Split the live window `how`, the new window showing `at` in the
    /// current buffer. With another window already open it is re-aimed
    /// instead, which is what every caller of the old two-slot model meant.
    pub(super) fn split_live(
        &mut self,
        how: crate::window::Split,
        at: usize,
        highlight: Option<(usize, usize)>,
        caption: String,
    ) {
        // What is shown beside is to be seen.
        self.windows.unzoom();
        let buffer = self.current_buffer().id();
        let at = at.min(self.current_buffer().rope().len_chars());
        let pane = Pane {
            buffer,
            cursor: at,
            anchor: at,
            goal_column: None,
            goal_slot: None,
            extend: false,
            highlight,
            caption,
            jumps: self.jumps.clone(),
            jump_at: self.jump_at,
            seen: self.seen_here.clone(),
            preview: true,
            half_page: None,
            // The same file at another place: read the same way.
            table: self.kept_table(),
        };
        match self.other_window() {
            Some(window) => {
                self.panes.insert(window, pane);
            }
            None => {
                if let Some(fresh) = self.windows.split_on(self.live, how, false, false) {
                    self.panes.insert(fresh, pane);
                }
            }
        }
    }

    /// Show something else in the other work area, opening it if need be.
    pub fn show_in_split(&mut self, at: usize, highlight: Option<(usize, usize)>, caption: String) {
        // **Which buffer, every time.** A pane that kept the id it was opened
        // with while being handed another file's offsets is a pane that names
        // one document and shows another — and `空格 w` then goes to the one it
        // names.
        self.windows.unzoom();
        let buffer = self.current_buffer().id();
        let table = self.kept_table();
        match self.other_window().and_then(|w| self.panes.get_mut(&w)) {
            Some(pane) => {
                pane.buffer = buffer;
                pane.cursor = at;
                pane.anchor = at;
                pane.highlight = highlight;
                pane.caption = caption;
                pane.table = table;
            }
            None => self.open_split(at, highlight, caption),
        }
    }

    /// `C-w s` / `C-w v` / `:hsplit` / `:vsplit`: a new window `how` from the
    /// live one, on the same buffer at the same place, and the keys go to it.
    /// `false` when the tree would not split.
    pub(super) fn split_window(&mut self, how: crate::window::Split) -> bool {
        // Below or to the right, under every keymap.
        self.split_window_on(how, false)
    }

    /// Split, the new window `before` (above or to the left) or after.
    ///
    /// A text a side-by-side view made is shown in the view's window and
    /// nowhere else: split from inside one, the view closes and the window
    /// split is the file's.
    pub(super) fn split_window_on(&mut self, how: crate::window::Split, before: bool) -> bool {
        self.leave_a_copy();
        // **As many as fit**: a split that
        // would leave a window under a line of text or a few columns is
        // refused, so the keys never go into a window that is not drawn.
        // One refused changes nothing: a zoom stays on.
        let rtl = false;
        let mut tried = self.windows.clone();
        let room = tried
            .split_on(self.live, how, before, rtl)
            .is_some_and(|fresh| self.keeps_the_floors(&tried, fresh));
        if !room {
            self.status = say!("pane.no-room");
            return false;
        }
        let here = Pane {
            buffer: self.current_buffer().id(),
            cursor: self.sel.head(),
            anchor: self.sel.anchor(),
            goal_column: self.sel.goal(),
            goal_slot: self.sel.goal_slot(),
            extend: self.extend,
            highlight: None,
            caption: self.current_buffer().display_name(),
            // A new window starts with the list of the one it was split
            // from, as vim's does.
            jumps: self.jumps.clone(),
            jump_at: self.jump_at,
            seen: self.seen_here.clone(),
            preview: false,
            half_page: None,
            // …and its grid, as it keeps its folds.
            table: self.kept_table(),
        };
        let Some(fresh) = self.windows.split_on(self.live, how, before, rtl) else {
            return false;
        };
        self.panes.insert(fresh, here);
        self.panel_focus = None;
        // …and its folds, as vim's `:split` copies them.
        let from = self.live;
        self.fold_copy_to(from, fresh);
        self.switch_to(fresh)
    }

    /// **helix's `C-w f` / `C-w F` (`goto_file_hsplit` / `_vsplit`)**: what
    /// `gf` opens, in a new window below or beside. When `gf` finds nothing
    /// the new window goes again, its answer stays on the status line, and
    /// every window has the size it had, a zoomed one its zoom.
    pub(super) fn goto_file_in_split(&mut self, how: crate::window::Split, before: bool) {
        self.leave_a_copy();
        let kept = self.windows.clone();
        if !self.split_window_on(how, before) {
            return;
        }
        let (fresh, buffer, head) = (self.live, self.current_buffer().id(), self.sel.head());
        self.goto_file_under_cursor();
        if self.live == fresh && self.current_buffer().id() == buffer && self.sel.head() == head {
            let said = std::mem::take(&mut self.status);
            self.close_this_region(false);
            self.windows.put_back(kept);
            self.status = said;
        }
    }

    /// Whether `tried`, the windows after a split that made `fresh`, gives
    /// `fresh` its floors in the text area and takes them from no window
    /// that has them now. Before the first frame has said how large the
    /// text area is, any split does.
    pub(super) fn keeps_the_floors(
        &self,
        tried: &crate::window::Windows,
        fresh: crate::window::WindowId,
    ) -> bool {
        let Some(area) = self.text_area.get() else {
            return true;
        };
        let fits = |p: &crate::window::Placed| {
            p.area.height >= Self::WINDOW_MIN_ROWS && p.area.width >= Self::WINDOW_MIN_COLUMNS
        };
        let mut now = self.windows.clone();
        now.unzoom();
        let (now, _) = now.place(area);
        let (then, _) = tried.place(area);
        then.iter().all(|p| {
            fits(p)
                || (p.id != fresh
                    && p.id != self.live
                    && now.iter().any(|was| was.id == p.id && !fits(was)))
        })
    }

    /// **vim's `C-w ^`**: the file before this one, in a new window below.
    /// No window when there is no such file (vim's E23).
    pub(super) fn goto_last_file_in_split(&mut self) {
        if self.last_file.and_then(|id| self.buffer_with(id)).is_none() {
            return self.goto_last_file();
        }
        let showing = self.current_buffer().id();
        if self.split_window_on(crate::window::Split::Below, false) {
            self.goto_last_file();
            self.last_file = Some(showing);
        }
    }

    /// **helix's `C-w t` (`transpose_view`)**: the split this window is a
    /// half of turns, beside to below and back, when the halves still fit.
    pub(super) fn transpose_window(&mut self) {
        let mut tried = self.windows.clone();
        if tried.transpose(self.live) {
            self.lay_out_if_it_fits(tried);
        }
    }

    /// Take `tried` as the windows when every one of them is still big
    /// enough to draw; otherwise say there is no room, and change nothing.
    fn lay_out_if_it_fits(&mut self, tried: crate::window::Windows) {
        if let Some(area) = self.text_area.get() {
            let (placed, _) = tried.place(area);
            if placed.iter().any(|p| {
                p.area.height < Self::WINDOW_MIN_ROWS || p.area.width < Self::WINDOW_MIN_COLUMNS
            }) {
                self.status = say!("pane.no-room");
                return;
            }
        }
        self.windows = tried;
    }

    /// **vim's `C-w H` `J` `K` `L`**: this window takes the whole of that
    /// edge of the screen; the others share the rest as they were.
    pub(super) fn move_window_to_edge(&mut self, edge: crate::window::Direction) {
        if self.panel_focus().is_some() {
            return;
        }
        let mut tried = self.windows.clone();
        if tried.to_edge(self.live, edge, false) {
            self.lay_out_if_it_fits(tried);
        }
    }

    /// **vim's `C-w x`**: this window trades places with the next one of
    /// its row or column, or with the `nth`. The keys stay where they were
    /// on the screen, so they are in the other window then (measured in
    /// nvim).
    pub(super) fn exchange_window(&mut self, nth: Option<usize>) {
        if self.panel_focus().is_some() {
            return;
        }
        if let Some(other) = self.windows.exchange(self.live, nth) {
            self.switch_to(other);
        }
    }

    /// **vim's `C-w r` and `C-w R`**: the windows of this row or column
    /// move one place on, the keys staying with this one. Not when one of
    /// them is split the other way (vim's E443).
    /// A count turns them that many times.
    pub(super) fn rotate_windows(&mut self, forward: bool, times: usize) {
        if self.panel_focus().is_some() || self.windows.len() < 2 {
            return;
        }
        if !self.windows.rotate_by(self.live, forward, times.max(1)) {
            self.status = say!("pane.cannot-rotate");
        }
    }

    /// **helix's `C-w H` `J` `K` `L` (`swap_view_*`)**: this window and the
    /// one that way trade places; the keys stay with this one.
    pub(super) fn swap_window(&mut self, direction: crate::window::Direction) {
        if self.panel_focus().is_some() {
            return;
        }
        if let Some(other) = self.window_neighbour_for_swap(direction) {
            self.windows.swap(self.live, other);
        }
    }

    /// The smallest window a split may make, and a resize leaves.
    pub(super) const WINDOW_MIN_ROWS: u16 = crate::window::FLOORS.rows;
    pub(super) const WINDOW_MIN_COLUMNS: u16 = crate::window::FLOORS.columns;

    /// **`:window-width`, `:window-height` and the `C-w` keys behind
    /// them**: this window's width or height set or changed, in cells
    /// ([`crate::window::Windows::resize`]). The same under every keymap.
    /// Nothing before the first frame has said how large the text area is,
    /// and nothing from a sidebar, which has a border of its own to drag.
    ///
    /// **A height asked for is the rows over the window's status line**,
    /// as vim's `:resize N` and `N C-w _` are (measured in vim and nvim):
    /// the rows of text, and the heading path's row where a window keeps
    /// one, which vim counts its `winbar` among the same way.
    pub(super) fn resize_window(&mut self, along: crate::window::Split, size: crate::window::Size) {
        use crate::window::{Size, Split};
        if self.panel_focus().is_some() {
            return;
        }
        let size = match (along, size) {
            (Split::Below, Size::To(rows)) => Size::To(rows.saturating_add(self.status_rows.get())),
            _ => size,
        };
        if let Some(area) = self.text_area.get() {
            self.windows.resize(self.live, along, size, area);
        }
    }

    /// `C-w +` `-` `>` `<`: `count` cells more, or fewer.
    pub(super) fn resize_window_by(
        &mut self,
        along: crate::window::Split,
        count: usize,
        more: bool,
    ) {
        let cells = count.min(0xffff) as i32;
        let cells = if more { cells } else { -cells };
        self.resize_window(along, crate::window::Size::By(cells));
    }

    /// `C-w _` and `C-w |`: the count's cells, or with none as many as the
    /// other windows of the row can spare (vim's, measured in nvim).
    pub(super) fn resize_window_to(&mut self, along: crate::window::Split, count: Option<usize>) {
        let size = match count {
            Some(cells) => crate::window::Size::To(cells.min(0xffff) as u16),
            None => crate::window::Size::Most,
        };
        self.resize_window(along, size);
    }

    /// The bare `:window-width` or `:window-height`: how many cells this
    /// window has that way, its height being the rows over its status
    /// line, as the height asked for is.
    pub(super) fn say_the_window_size(&mut self, along: crate::window::Split) {
        let Some(area) = self.text_area.get() else {
            return;
        };
        let (placed, _) = self.windows.place(area);
        let Some(mine) = placed.iter().find(|p| p.id == self.live) else {
            return;
        };
        self.status = match along {
            crate::window::Split::Beside => say!("pane.width", mine.area.width),
            crate::window::Split::Below => say!(
                "pane.height",
                mine.area.height.saturating_sub(self.status_rows.get())
            ),
        };
    }

    /// `:window-equal`, `C-w =`: every row and column shared equally again.
    pub(super) fn equalise_windows(&mut self) {
        self.windows.equalise();
    }

    /// **A drag of the edge between two windows**, to the cell the pointer
    /// is on: the rule's column, or the row of the upper window's status
    /// line. `edge` is how the edge lies and the windows either side of it,
    /// as [`crate::window::Rule`] names them. `false` when it does not move.
    pub fn drag_window_edge(
        &mut self,
        edge: (
            crate::window::Split,
            crate::window::WindowId,
            crate::window::WindowId,
        ),
        to: u16,
    ) -> bool {
        match self.text_area.get() {
            Some(area) => self.windows.drag(edge, to, area),
            None => false,
        }
    }

    /// A double click on an edge: its row shared equally again.
    pub fn equalise_window_row(
        &mut self,
        edge: (
            crate::window::Split,
            crate::window::WindowId,
            crate::window::WindowId,
        ),
    ) -> bool {
        self.windows.equalise_row(edge)
    }

    /// **`:window-zoom`, `C-w m`**: the window with the keys over the
    /// whole text area, the others not drawn and the layout kept for when
    /// it is switched off. Not kept in a session. Going to another window,
    /// and whatever moves, sizes, opens or closes one, switches it off
    /// first.
    pub(super) fn zoom_window(&mut self, on: crate::command::Switch) {
        let want = on.over(self.zoomed());
        if want && self.windows.len() < 2 {
            self.status = say!("pane.zoom-one-window");
            return;
        }
        self.status = match want {
            true => {
                self.windows.zoom(self.live);
                say!("pane.zoom-on")
            }
            false => {
                self.windows.unzoom();
                say!("pane.zoom-off")
            }
        };
    }

    /// Whether a window is zoomed.
    pub fn zoomed(&self) -> bool {
        self.windows.zoomed().is_some()
    }

    /// **What a zoomed window's status line says**: which window of how
    /// many it is, counted in the order `C-w w` walks. `None` unzoomed.
    pub fn zoom_place(&self) -> Option<(usize, usize)> {
        let zoomed = self.windows.zoomed()?;
        Some((self.windows.index_of(zoomed)? + 1, self.windows.len()))
    }

    /// The text area the front end laid the windows out in this frame.
    pub fn note_text_area(&self, area: crate::window::Area) {
        self.text_area.set(Some(area));
    }

    /// How many rows at the foot of each window the front end keeps for
    /// its status line: one, or none while the lines are not drawn.
    pub fn note_status_rows(&self, rows: u16) {
        self.status_rows.set(rows);
    }

    /// A new window holding a new empty buffer, the keys in it: `C-w n`,
    /// `:hsplit-new`, `:vsplit-new`. The window it was split from keeps what it showed,
    /// even when that is the empty buffer yumete starts with.
    pub(super) fn new_window(&mut self, how: crate::window::Split) -> bool {
        if !self.split_window(how) {
            return false;
        }
        self.add_buffer_kept(crate::buffer::Buffer::scratch(), false);
        true
    }

    /// vim's `C-w s` and `C-w v` with a count: the new window that many
    /// rows high (over its status line) or columns wide.
    pub(super) fn split_window_sized(&mut self, how: crate::window::Split, count: Option<usize>) {
        if self.split_window_on(how, false) && count.is_some() {
            self.resize_window_to(how, count);
        }
    }

    /// **A blank window on one side** (`C-w n h/j/k/l`), and with `pick` the
    /// buffer picker open in it (`H/J/K/L`), to choose what goes there.
    pub(super) fn new_window_on(&mut self, how: crate::window::Split, before: bool, pick: bool) {
        if !self.split_window_on(how, before) {
            return;
        }
        self.add_buffer_kept(crate::buffer::Buffer::scratch(), false);
        if pick {
            self.open_buffer_picker();
        }
    }

    /// Close the other work area, keeping the one the keys are in.
    ///
    /// Which is the same act as「關掉另一個」 when there are two of them, and
    /// it means the half you are standing in can never vanish under you.
    pub fn close_split(&mut self) -> bool {
        let others: Vec<_> = self
            .windows
            .leaves()
            .into_iter()
            .filter(|&w| w != self.live)
            .collect();
        for window in &others {
            self.windows.close(*window);
            self.panes.remove(window);
        }
        !others.is_empty()
    }

    /// Close one window that is not the live one.
    pub(super) fn close_window(&mut self, window: crate::window::WindowId) -> bool {
        if window == self.live || !self.windows.close(window) {
            return false;
        }
        self.panes.remove(&window);
        // Its folds go with it, rather than being kept in every buffer and
        // every undo point and shifted on every edit.
        for buffer in &mut self.buffers {
            buffer.forget_folds(window);
        }
        self.forget_a_closed_diff();
        true
    }

    /// Hand the keys to the other work area, and take back the place it held.
    #[cfg(test)]
    pub fn switch_pane(&mut self) -> bool {
        match self.other_window() {
            Some(window) => self.switch_to(window),
            None => false,
        }
    }

    /// Hand the keys to `window`: the live window's place is written into
    /// its pane, and `window`'s pane is installed.
    ///
    /// The one place where the editor's single cursor moves between panes.
    /// Nothing else in the editor learns that panes exist.
    pub(super) fn switch_to(&mut self, window: crate::window::WindowId) -> bool {
        if window == self.live || !self.windows.has(window) {
            return false;
        }
        let Some(mut pane) = self.panes.remove(&window) else {
            return false;
        };
        let here = Pane {
            buffer: self.current_buffer().id(),
            cursor: self.sel.head(),
            anchor: self.sel.anchor(),
            goal_column: self.sel.goal(),
            goal_slot: self.sel.goal_slot(),
            extend: self.extend,
            highlight: None,
            // **離開的那一半帶着自己的名字走**。分隔線上寫的是**正在讀**的那一半
            // 叫什麼（站着的那一半由狀態行說），所以一換過去，剛纔那一半就成了要
            // 具名的那一個；空字串的話 `空格 2` 換過去之後分隔線上什麼都没有。
            caption: self.current_buffer().display_name(),
            jumps: Vec::new(),
            jump_at: 0,
            seen: Vec::new(),
            preview: false,
            half_page: None,
            table: self.kept_table(),
        };
        // The place is clamped rather than trusted: the other pane may have
        // been edited while this one was not looking — and the file it names
        // may have been closed, in which case there is nowhere to go and
        // saying so is the whole of the right answer.
        let moves = match self.buffer_with(pane.buffer) {
            Some(index) if index != self.current => {
                let at = self.sel.head();
                self.buffers[self.current].save_cursor(at);
                self.current = index;
                true
            }
            Some(_) => false,
            None => {
                self.windows.close(window);
                for buffer in &mut self.buffers {
                    buffer.forget_folds(window);
                }
                self.status = say!("pane.file-was-closed");
                return false;
            }
        };
        // **The pane's place goes in before anything asks about the file.**
        // The selection still holds offsets into the file being left until
        // this, and the questions below (is this file a grid, which rows are
        // its table) read the caret: a place deep in a long chapter asked of
        // a short `.csv` is past its end, and the rope panics. A pane keeps
        // one range, so the other selections stay with the window left.
        let len = self.current_buffer().rope().len_chars();
        pane.cursor = pane.cursor.min(len);
        pane.anchor = pane.anchor.min(len);
        self.sel.keep_primary();
        self.sel.set_head(pane.cursor);
        self.sel.set_anchor(pane.anchor);
        self.sel.set_goal(pane.goal_column);
        self.sel.set_goal_slot(pane.goal_slot);
        self.extend = pane.extend;
        // **The grid goes with the window it is drawn in**: the one being
        // left keeps its table, layer and goal cell in its pane, and the one
        // entered takes back its own — never the live one's, or the schema
        // of a 拆分表 followed you into a chapter and `o` wrote 「,,」 into
        // your novel. Only a window that never had the keys asks its file
        // what it is, through the same door `gn` uses.
        self.leave_table_quietly();
        if moves {
            self.forget_the_document_but_its_grid();
        }
        match std::mem::take(&mut pane.table) {
            super::PaneTable::Kept { view, turned } => self.take_up_the_table(view, turned),
            super::PaneTable::Unasked => self.table_on_open(),
        }
        if moves {
            // The buffer list and the outline are about this file now.
            self.refresh_sidebar();
        }
        // Each window walks its own jump list.
        let mut here = here;
        here.jumps = std::mem::replace(&mut self.jumps, std::mem::take(&mut pane.jumps));
        here.jump_at = std::mem::replace(&mut self.jump_at, pane.jump_at);
        here.seen = std::mem::replace(&mut self.seen_here, std::mem::take(&mut pane.seen));
        here.half_page = std::mem::replace(&mut self.half_page, pane.half_page);
        self.panes.insert(self.live, here);
        let leaving = self.live;
        self.window_history
            .retain(|&w| w != window && w != leaving && self.windows.has(w));
        self.window_history.insert(0, leaving);
        self.live = window;
        // A zoom is of the window the keys were in.
        self.windows.unzoom();
        self.refresh_goal_column();
        true
    }

    /// Where the keys go when the live window closes: the window they were
    /// in last, or, when none of those is left, the one that takes the room
    /// (chosen over vim's room rule and helix's tree order).
    /// **A preview is a window**: a text window is preferred, and with only
    /// previews left the keys go to one of them, so this is the last window
    /// only when it is the last of any kind.
    pub(super) fn window_after_closing(&self) -> Option<crate::window::WindowId> {
        let open = |w: crate::window::WindowId| w != self.live && self.windows.has(w);
        let pick = |usable: &dyn Fn(crate::window::WindowId) -> bool| {
            self.window_history
                .iter()
                .copied()
                .find(|&w| usable(w))
                .or_else(|| self.windows.heir(self.live).filter(|&w| usable(w)))
                .or_else(|| self.windows.leaves().into_iter().find(|&w| usable(w)))
        };
        pick(&|w| open(w) && !self.is_page_window(w)).or_else(|| pick(&open))
    }

    /// Drop every window whose buffer is `gone` — a window naming a buffer
    /// that is not there is not a window. The live window is the editor's
    /// own business (`current` has already moved).
    /// **A window whose tab was closed goes back to the tab it showed
    /// before** (helix's `close_document`): the newest tab in
    /// its own history that is still open, its cursor where that file was
    /// left. A window with none to go back to closes. The layout stays: a
    /// tab and a window are closed by different commands.
    pub(super) fn drop_windows_showing(&mut self, gone: impl Fn(u64) -> bool) {
        let showing: Vec<_> = self
            .windows
            .leaves()
            .into_iter()
            .filter(|&w| w != self.live && self.panes.get(&w).is_some_and(|p| gone(p.buffer)))
            .collect();
        for window in showing {
            let back = self.panes.get(&window).and_then(|pane| {
                pane.seen
                    .iter()
                    .rev()
                    .copied()
                    .find(|&id| !gone(id) && self.buffer_with(id).is_some())
            });
            let Some(id) = back else {
                self.close_window(window);
                continue;
            };
            let Some(index) = self.buffer_with(id) else {
                continue;
            };
            let at = self.buffers[index]
                .saved_cursor()
                .min(self.buffers[index].rope().len_chars());
            let caption = self.buffers[index].display_name();
            if let Some(pane) = self.panes.get_mut(&window) {
                pane.buffer = id;
                pane.cursor = at;
                pane.anchor = at;
                pane.goal_column = None;
                pane.goal_slot = None;
                pane.highlight = None;
                pane.caption = caption;
                pane.table = super::PaneTable::Unasked;
            }
        }
    }

    /// Whether the line-number band carries a ground of its own.
    /// **哪幾欄鋪着底紋**（`[editor] rulers`，`:rulers`，#424）。
    pub fn rulers(&self) -> &[usize] {
        &self.rulers
    }

    /// The columns to stripe, empty for none: the config's, or `:rulers`
    /// over them for the session. In order, each once; says nothing — the
    /// command says what it set.
    ///
    /// Warning: **出廠一道都不鋪。** 這主要是一個寫稿子的編輯器，而「第 80 欄」
    /// 對一頁散文没有意思；要它的人寫進配置，或者打一次 `:rulers`（不帶數字＝ 80 和 100）。
    pub fn set_rulers(&mut self, mut columns: Vec<usize>) {
        columns.retain(|&n| n > 0);
        columns.sort_unstable();
        columns.dedup();
        self.rulers = columns;
    }

    pub fn number_fill(&self) -> bool {
        self.number_fill
    }

    /// Give the numbers a band, or leave them on the page.
    pub fn set_number_fill(&mut self, on: bool) {
        self.number_fill = on;
    }

    /// Whether a quiet mark stands after every line that ends in a line break.
    pub fn line_breaks(&self) -> bool {
        self.line_breaks
    }

    /// Draw the line-break mark, or leave the line ends bare.
    pub fn set_line_breaks(&mut self, on: bool) {
        self.line_breaks = on;
    }

    /// Whether a page written to a measure (`:view-wrap-width`) stands in the
    /// middle of its window, the spare width split into two equal margins
    /// (`:view-centre`). Only the switch: whether there is anything to centre
    /// is the front end's question, since only it knows the window.
    pub fn centre(&self) -> bool {
        self.centre || self.zen
    }

    /// **Whether the page is alone** (`:view-zen`): the front end draws no
    /// status line, tab bar, sidebar or line numbers.
    pub fn zen(&self) -> bool {
        self.zen
    }

    /// Centre a page written to a measure, or keep it against the left edge.
    pub fn set_centre(&mut self, on: bool) {
        self.centre = on;
    }

    /// Whether each text window keeps its rightmost column for a scrollbar
    /// (`:view-scrollbar`).
    pub fn scrollbar(&self) -> bool {
        self.scrollbar
    }

    /// Keep the scrollbar's column, or give it back to the text.
    pub fn set_scrollbar(&mut self, on: bool) {
        self.scrollbar = on;
    }

    /// Whether each Markdown or Typst window keeps its top row for the path
    /// of the heading its caret is under (`:view-heading-path`).
    pub fn heading_path(&self) -> bool {
        self.heading_path
    }

    /// Keep the path row, or give it back to the text.
    pub fn set_heading_path(&mut self, on: bool) {
        self.heading_path = on;
    }

    /// **Go to the heading written on `line`**, as a click on its name in a
    /// path row does: a jump, so `C-o` comes back.
    pub fn go_to_heading(&mut self, line: usize) {
        self.goto_line(line + 1);
    }

    /// Which kinds of mark the scrollbar carries (`:view-scrollbar-marks`).
    pub fn scrollbar_marks(&self) -> ScrollbarMarks {
        self.scrollbar_marks
    }

    /// Choose the kinds of mark the scrollbar carries.
    pub fn set_scrollbar_marks(&mut self, marks: ScrollbarMarks) {
        self.scrollbar_marks = marks;
    }

    /// **The file's changes against `HEAD`, for the scrollbar**: the runs
    /// `:view-diff` draws in the gutter, while it is on and has them.
    pub fn vcs_runs(&self) -> &[crate::vcs::Run] {
        match self.diff_gutter {
            true => self
                .vcs
                .get(&self.current_buffer().id())
                .map(|(_, c)| c.runs())
                .unwrap_or(&[]),
            false => &[],
        }
    }

    /// **What the language servers said about the file on screen**, every
    /// severity, for the scrollbar to pick from.
    pub fn problems_here(&self) -> &[crate::problem::Problem] {
        match self.current_buffer().path() {
            Some(path) => self.problems.of(path),
            None => &[],
        }
    }

    /// Whether the window with the keys has a cell past the end of a full
    /// row for the caret to stand in. Noted by the front end as it lays the
    /// windows out, before the keys that move by rows run.
    pub fn note_cell_past_the_row(&self, there: bool) {
        self.cell_past_the_row.set(there);
    }

    /// **Where the caret is, for the wrap's one question about it**: whether
    /// the last row of its line owes it a cell ([`crate::wrap::Measure::with_caret`]).
    /// `None` when the window has a cell past the row anyway, so a caret after
    /// a row that fills the width stands in that cell and no empty row opens
    /// for it.
    pub fn caret_for_the_wrap(&self) -> Option<(usize, usize)> {
        (!self.cell_past_the_row.get()).then(|| self.caret_in_line())
    }

    // ---- 改動條（#55/#298）------------------------------------------------

    /// 行號旁邊那一格說不說 git 的改動。
    pub fn diff_gutter(&self) -> bool {
        self.diff_gutter
    }

    /// 開關改動條。**開的那一下順手算一次**——不然要等到下一次存檔纔看得見，
    /// 而使用者剛剛按的就是「我現在要看」。
    pub fn set_diff_gutter(&mut self, on: bool) {
        self.diff_gutter = on;
        match on {
            true => self.refresh_vcs(true),
            // 關了就丟掉：留着一份誰也不看的答案，只會在下次開的時候答出舊事。
            false => self.vcs.clear(),
        }
    }

    /// 把一份算好的逐行差直接安進來，不去問 git。
    ///
    /// 渲染的測試走這一扇門——它們要的是「這一行是新添的」，不是一個真的 git
    /// 倉。跟**存盤那一份**比（#298 ②）走的是 [`Editor::refresh_vcs`]。
    #[doc(hidden)]
    pub fn set_vcs(&mut self, changes: crate::vcs::Changes) {
        let buffer = self.current_buffer();
        let (id, revision) = (buffer.id(), buffer.revision());
        self.vcs.insert(id, (revision, changes));
    }

    /// 第 `line` 行（0 起算）跟 git 那一份（不在 git 裏就是存盤那一份）比起來
    /// 是什麼來歷。
    ///
    /// Warning: **這一句只查快取，一個子進程都不會生**——它一幀要被問幾十次。真正去
    /// 喊 `git` 的是 [`Editor::refresh_vcs`]，而它只在開檔、存檔、`:view-diff` (on)
    /// 那三個時刻跑。
    pub fn vcs_mark(&self, line: usize) -> Option<crate::vcs::Change> {
        if !self.diff_gutter {
            return None;
        }
        let (_, changes) = self.vcs.get(&self.current_buffer().id())?;
        changes.at(line)
    }

    /// **光標這一行屬於哪一段改動**，連它改之前寫的是什麼（`空格 x`）。
    ///
    /// Warning: **不問 `diff_gutter`。** 那一格管的是「行號槽畫不畫」，而按鍵問的
    /// 是「這裏改了什麼」——關掉行號槽的人照樣問得出這一句。
    pub fn change_here(&self) -> Option<&crate::vcs::Run> {
        self.change_on(self.cursor_line())
    }

    /// **The change line `line` (from 0) belongs to**, with what it said
    /// before: [`Self::change_here`] for any line, which a pointer resting
    /// on a change bar asks of the line it is on.
    pub fn change_on(&self, line: usize) -> Option<&crate::vcs::Run> {
        let (_, changes) = self.vcs.get(&self.current_buffer().id())?;
        changes.run_at(line)
    }

    /// **這一塊裏真正改掉的是哪幾個字**——帶子逐字上色用的。
    ///
    /// 回兩組，各按行：舊的那幾行裏哪幾段**走了**，新的那幾行裏哪幾段**來了**，
    /// 區間是那一行自己的字節偏移。走的是 `:git-diff` 那一套逐詞比對，所以兩處
    /// 指的是同一批字。
    ///
    /// Warning: **純添與剪口回空的。** 它們只有一側，「哪幾個字改了」没有意義——
    /// 整行淡底已經說完了那件事，再逐字指一遍是把整行重說一次。相差太遠
    /// （`diff::script` 回 `None`）也回空：那時逐詞比出來的東西讀不成話。
    /// **這一塊改動的兩稿，一行一列**——三處共用的那一份。
    ///
    /// `空格 x` 的浮窗、`空格 X` 的邊欄、`:git-diff` 的報告都問這一支，差別只剩
    /// 「怎麼畫」——各算各的話，行號、記號、底色的響度與折不折行四樣都會不一樣。
    ///
    /// 號碼照它自己那一稿算：舊的是 `HEAD` 裏的號（`Run::was_at`），新的是現在
    /// 這份檔裏的號。
    pub fn change_drafts(&self) -> Vec<crate::diff::DraftRow> {
        let Some(run) = self.change_here() else {
            return Vec::new();
        };
        let now = self.change_now();
        let (was, new): (Vec<&str>, Vec<&str>) = (
            run.was.iter().map(String::as_str).collect(),
            now.iter().map(String::as_str).collect(),
        );
        let segment = |line: &str| self.segmenter.segment(line);
        crate::diff::drafts(&was, run.was_at, &new, run.at.start + 1, &segment).unwrap_or_default()
    }

    #[cfg(test)]
    pub fn change_marks(&self) -> (ChangeMarks, ChangeMarks) {
        let none = (Vec::new(), Vec::new());
        let Some(run) = self.change_here() else {
            return none;
        };
        let (old, new) = (run.was.join("\n"), self.change_now().join("\n"));
        if old.is_empty() || new.is_empty() {
            return none;
        }
        let segment = |line: &str| self.segmenter.segment(line);
        let (a, b) = (
            crate::diff::tokens(&old, &segment),
            crate::diff::tokens(&new, &segment),
        );
        let Some(ops) = crate::diff::script(&a, &b) else {
            return none;
        };

        let mut gone: Vec<Vec<std::ops::Range<usize>>> = vec![Vec::new(); run.was.len()];
        let mut came: Vec<Vec<std::ops::Range<usize>>> = vec![Vec::new(); new.split('\n').count()];
        // 一行裏連着的同命 token 併成一段——`[-很早-][-很早-]` 讀起來是兩處改動。
        let mark = |rows: &mut Vec<Vec<std::ops::Range<usize>>>,
                    line: usize,
                    span: std::ops::Range<usize>| {
            let Some(row) = rows.get_mut(line) else {
                return;
            };
            match row.last_mut() {
                Some(last) if last.end == span.start => last.end = span.end,
                _ => row.push(span),
            }
        };
        let (mut old_line, mut old_at, mut new_line, mut new_at) = (0usize, 0usize, 0usize, 0usize);
        for op in &ops {
            match *op {
                crate::diff::Op::Same("\n") => {
                    old_line += 1;
                    new_line += 1;
                    old_at = 0;
                    new_at = 0;
                }
                crate::diff::Op::Same(t) => {
                    old_at += t.len();
                    new_at += t.len();
                }
                crate::diff::Op::Gone("\n") => {
                    old_line += 1;
                    old_at = 0;
                }
                crate::diff::Op::Gone(t) => {
                    mark(&mut gone, old_line, old_at..old_at + t.len());
                    old_at += t.len();
                }
                crate::diff::Op::New("\n") => {
                    new_line += 1;
                    new_at = 0;
                }
                crate::diff::Op::New(t) => {
                    mark(&mut came, new_line, new_at..new_at + t.len());
                    new_at += t.len();
                }
            }
        }
        (gone, came)
    }

    /// **問的時候光標在那一塊裏，現在還在不在。**
    ///
    /// `at` ＝ 按 `空格 x` 那一刻光標在哪（字偏移）。兩頭各問一次「這一行屬於哪一
    /// 塊」，比的是塊的行範圍——塊彼此不重疊，所以「同一塊」就等於「没走出去」。
    pub(super) fn still_the_same_change(&self, at: usize) -> bool {
        let Some((_, changes)) = self.vcs.get(&self.current_buffer().id()) else {
            return false;
        };
        let rope = self.current_buffer().rope();
        if at > rope.len_chars() {
            return false;
        }
        match (
            changes.run_at(rope.char_to_line(at)),
            changes.run_at(self.cursor_line()),
        ) {
            (Some(asked), Some(here)) => asked.at == here.at,
            _ => false,
        }
    }

    /// 這一段改動現在寫的是什麼——新檔那一側的那幾行。
    ///
    /// 剪口那兩種在新檔裏不佔內容（它只是一個記號），所以回的是空的。
    pub fn change_now(&self) -> Vec<String> {
        let Some(run) = self.change_here() else {
            return Vec::new();
        };
        if run.how.is_cut() {
            return Vec::new();
        }
        let rope = self.current_buffer().rope();
        (run.at.start..run.at.end.min(rope.len_lines()))
            .map(|n| rope.line(n).to_string().trim_end_matches('\n').to_string())
            .collect()
    }

    /// **跳到下一處/上一處改動**（`]g`/`[g`，helix 的
    /// `goto_next_change`/`goto_prev_change`）。
    ///
    /// git diff 層就是行號右側那一格底色：`crate::vcs` 算，`diff_cell` 畫。
    pub(super) fn go_to_change(&mut self, forward: bool) {
        // In a side-by-side view, its own changes: its left text need not be
        // `HEAD`.
        if self.diff_in_view() {
            return self.diff_go(forward);
        }
        let here = self.cursor_line();
        self.go_to_a_change(|changes| changes.hunk_from(here, forward));
    }

    /// helix's `]G` and `[G`: the last change in the file, or the first.
    pub(super) fn go_to_change_at_the_end(&mut self, last: bool) {
        if self.diff_in_view() {
            return self.diff_go_to_the_end(last);
        }
        self.go_to_a_change(|changes| changes.hunk_at_the_end(last));
    }

    fn go_to_a_change(&mut self, pick: impl Fn(&crate::vcs::Changes) -> Option<usize>) {
        let found = match self.diff_gutter {
            false => None,
            true => self
                .vcs
                .get(&self.current_buffer().id())
                .and_then(|(_, changes)| pick(changes)),
        };
        let Some(line) = found else {
            self.status = say!("vcs.nothing-changed");
            return;
        };
        self.remember_jump();
        self.goto_line(line + 1);
    }

    /// **停手多久纔去重算改動條**：300 毫秒。
    ///
    /// 按鍵一來就重新等——循環是 `recv_timeout(這個時長)`，所以它實際上是「停手
    /// 300 毫秒」，打字的時候一個子進程都不生。
    pub const VCS_IDLE: std::time::Duration = std::time::Duration::from_millis(300);

    /// 還欠一次重算嗎？欠就回「等這麽久」，循環拿它當這一輪的期限。
    ///
    /// The blame is owed once a buffer, for the one the switch finds without
    /// an answer (a buffer switched to since it was turned on).
    pub fn vcs_due_in(&self) -> Option<std::time::Duration> {
        let buffer = self.current_buffer();
        let diff = self.diff_gutter
            && self.vcs_asked.get(&buffer.id()).copied() != Some(buffer.revision());
        let blame = self.blame_on && !self.blame.contains_key(&buffer.id());
        (diff || blame).then_some(Self::VCS_IDLE)
    }

    /// 鐘響了：把欠的那一次算掉。
    pub fn vcs_tick(&mut self) {
        self.refresh_vcs(false);
        self.refresh_blame(false);
    }

    /// 重算現在這個 buffer 的 git 逐行差。
    ///
    /// `force` ＝ 「不管快取記的是哪個 revision，重來一次」：`:view-diff` (on) 與
    /// 存檔要的是這個，因為**磁碟上那一份變了而 revision 没變**（存檔不是一次
    /// 編輯）。平時 revision 對得上就直接回來，一個子進程都不生。
    pub fn refresh_vcs(&mut self, force: bool) {
        if !self.diff_gutter {
            return;
        }
        let buffer = self.current_buffer();
        let (id, revision) = (buffer.id(), buffer.revision());
        let Some(path) = buffer.path().map(|p| p.to_path_buf()) else {
            // 無名的 buffer（`:grep` 的結果、剛開的空頁）没有磁碟上那一份可比。
            self.vcs.remove(&id);
            return;
        };
        // **`HEAD` 動過也算「要重算」**。提交之後檔案一個字節都没變、`revision`
        // 也没變，只看它們的話這道快取一直答「不用算」，而改動條說的正是「跟
        // `HEAD` 比」。問一次只讀兩個小檔，不生子進程。
        let lines = buffer.line_count();
        let head_now = crate::vcs::Changes::head_mark(&path);
        let force = force || self.vcs_head.get(&id) != head_now.as_ref();
        if !force && self.vcs_asked.get(&id) == Some(&revision) {
            return;
        }
        match head_now {
            Some(mark) => self.vcs_head.insert(id, mark),
            None => self.vcs_head.remove(&id),
        };
        self.vcs_asked.insert(id, revision);
        // **跟緩衝區比，不跟磁碟比**：跟磁碟比的話，在一段上面插一行，下面那
        // 一段的竪綫就没了——記號釘在磁碟那一份的行號上，而緩衝區已經挪過了。
        // `HEAD` 裏那一份按 buffer 存住：它只在存檔、換檔、`git` 那邊動過的時候
        // 纔會變，而**每一次停手**都要重比一遍。
        // **Git has nothing to say, so the saved file does** (#298 ②):
        // outside a repository, or for a file the repository does
        // not track, the bar compares the buffer with what was last saved —
        // what changed since then. A file never saved has nothing to compare.
        let base = match (force, self.vcs_base.get(&id)) {
            (false, Some(base)) => Some(base.clone()),
            _ => {
                let encoding = self.current_buffer().encoding_on_disk();
                let base = crate::vcs::Changes::head_text(&path, encoding)
                    .or_else(|| crate::encoding::read_file(&path, encoding, false).ok());
                match &base {
                    Some(text) => {
                        self.vcs_base.insert(id, text.clone());
                    }
                    None => {
                        self.vcs_base.remove(&id);
                    }
                }
                base
            }
        };
        let text = base.and_then(|base| {
            crate::vcs::Changes::against(&base, &self.current_buffer().text(), lines)
        });
        match text {
            Some(changes) => {
                self.vcs.insert(id, (revision, changes));
            }
            // 不在 git 倉裏、倉裏還没有第一個提交、機器上没有 git——三種都是
            // 「没話說」，不是錯。畫面上是什麼都不畫。
            None => {
                self.vcs.remove(&id);
            }
        }
    }

    // ---- inline blame (`:view-blame`) ------------------------------------

    /// Whether the cursor's line says who last committed it.
    pub fn blame_on(&self) -> bool {
        self.blame_on
    }

    /// Turn `:view-blame` on or off. On asks git at once, and stays off when
    /// git has nothing to say about this file: a switch that is on and shows
    /// nothing reads as broken. Answers whether it is on.
    pub fn set_blame(&mut self, on: bool) -> bool {
        self.blame_on = on;
        self.blame.clear();
        if on {
            self.refresh_blame(true);
            let id = self.current_buffer().id();
            if !matches!(self.blame.get(&id), Some(Some(_))) {
                self.blame_on = false;
                self.blame.clear();
            }
        }
        self.blame_on
    }

    /// Ask git for this buffer's blame: always when `force` (the switch
    /// turned on, the file opened, read again or saved), otherwise only for a
    /// buffer not asked about yet. Nothing while the switch is off.
    pub fn refresh_blame(&mut self, force: bool) {
        if !self.blame_on {
            return;
        }
        let id = self.current_buffer().id();
        if !force && self.blame.contains_key(&id) {
            return;
        }
        // Edits made before this answer move the old one, never the new:
        // the text it is asked with already holds them.
        self.move_the_problems();
        let buffer = self.current_buffer();
        let Some(path) = buffer.path().map(Path::to_path_buf) else {
            self.blame.insert(id, None);
            return;
        };
        let text = buffer.text();
        // The bytes as `:w` would write them, so git compares like with like.
        let encoding = buffer.encoding_on_disk();
        let bytes = match encoding == crate::encoding::UTF_8 {
            true => {
                let bom = if buffer.marked() { "\u{feff}" } else { "" };
                [bom.as_bytes(), text.as_bytes()].concat()
            }
            false => crate::encoding::encode(encoding, &text),
        };
        let answer = crate::blame::Blame::read(&path, &bytes, &text);
        self.blame.insert(id, answer);
    }

    /// **What is said after the end of `line`**: who committed it. Only on
    /// the cursor's line in the window with the keys, not while typing in
    /// Insert (the line is half written, and the words would sit where the
    /// next character goes), and nothing on a line nobody committed yet: a
    /// note on every line being written is noise, and the change mark in the
    /// margin already says it. Looks the answer up; never asks git.
    pub fn blame_at_end_of(&self, line: usize) -> Option<&crate::blame::Commit> {
        if !self.blame_on
            || self.mode == Mode::Insert
            || self.viewing.get().is_some_and(|v| v.window != self.live)
            || line != self.cursor_line()
        {
            return None;
        }
        let blame = self.blame.get(&self.current_buffer().id())?.as_ref()?;
        let rope = self.current_buffer().rope();
        let now = rope.get_line(line)?.to_string();
        match blame.at(line, &now)? {
            crate::blame::Said::Committed(commit) => Some(commit),
            crate::blame::Said::NotCommitted => None,
        }
    }

    // ---- 語言服務器說的話（#53/#54）---------------------------------------

    /// 收下一個服務器對一個檔說的全部話。
    ///
    /// Warning: **整份換掉，不是添上去**——理由寫在 [`crate::problem::Problems::set`]。
    /// 行與列進來的時候已經是**字符**，不是 LSP 的 UTF-16：換算是前端在收報那
    /// 一刻做的，這道門裏面不該再見到另一套坐標。
    /// **一個服務器說的那一份**——`whose` 是哪一個服務器（#425）。
    ///
    /// Warning: **一種語言跑得了好幾個服務器**（ruff 挑毛病、pylsp 講文檔），而
    /// 每一次 `publishDiagnostics` 只是**那一個**說的全部真相。不帶 `whose` 的
    /// 時候後來的那一個會把前一個說的整片抹掉。
    pub fn set_problems(
        &mut self,
        path: std::path::PathBuf,
        whose: String,
        said: Vec<crate::problem::Problem>,
    ) {
        // What was edited before this was said moves the old word first, and
        // never the new one: it already knows those edits.
        self.move_the_problems();
        self.problems.set(path, whose, said);
    }

    /// A language server serves this prose file (the front end says so when
    /// it opens the file to one).
    pub fn mark_served(&mut self, path: std::path::PathBuf) {
        self.served.insert(path);
    }

    /// **Whether the gutter has a lane for diagnostics**: always in code, and
    /// in prose when a server serves the file.
    pub fn has_a_problem_lane(&self) -> bool {
        self.serves_this_file()
    }

    /// 第 `line` 行（0 起算）上最響的那一句話，給行號旁邊那一格。
    ///
    /// Warning: 和 [`Self::vcs_mark`] 一樣，**這一句只查手上這份，一個進程都不生**：
    /// 它一幀要被問幾十次。
    pub fn problem_on_line(&self, line: usize) -> Option<crate::problem::Severity> {
        let path = self.current_buffer().path()?;
        self.problems.worst_on(path, line)
    }

    /// **How many errors, warnings and the rest the current file has**, from
    /// every server: `[errors, warnings, info]`, hints counted with info.
    ///
    /// The status line's cell and `:info` read the same three numbers, so
    /// the mark and the words never disagree about one file.
    pub fn problem_counts(&self) -> [usize; 3] {
        use crate::problem::Severity;
        let mut counts = [0; 3];
        let Some(path) = self.current_buffer().path() else {
            return counts;
        };
        for p in self.problems.of(path) {
            counts[match p.severity {
                Severity::Error => 0,
                Severity::Warn => 1,
                Severity::Note | Severity::Hint => 2,
            }] += 1;
        }
        counts
    }

    /// **The diagnostics follow the line edits**, of every
    /// buffer: after each key, before each frame, and before a server's
    /// new word, so an edit made by a paste, a formatter or a rename in
    /// another file is never held over to move fresher news later.
    pub fn move_the_problems(&mut self) {
        for buffer in &mut self.buffers {
            let edits = buffer.take_line_edits();
            if let Some(Some(blame)) = self.blame.get_mut(&buffer.id()) {
                for &(line, taken, put, at_start) in &edits {
                    blame.shift(line, taken, put, at_start);
                }
            }
            let Some(path) = buffer.path().filter(|_| !edits.is_empty()) else {
                continue;
            };
            for (line, taken, put, at_start) in edits {
                self.problems.shift(path, line, taken, put, at_start);
            }
        }
    }

    /// **The message drawn after the end of `line`**, helix's
    /// end-of-line diagnostics: the loudest at or above the level asked for,
    /// the first of equals, on one line. `None` when off, and on the line
    /// being typed in Insert, which is always half broken.
    ///
    /// Prose too, as helix, nvim's `virtual_text` and VS Code's Error Lens
    /// all do: after a paragraph's last row. A paragraph's end may be far
    /// from the fault, but a spelling checker's word seen without moving the
    /// cursor is worth more.
    pub fn problem_at_end_of(&self, line: usize) -> Option<(crate::problem::Severity, String)> {
        let level = self.end_of_line_diagnostics?;
        if self.mode == Mode::Insert
            && self.viewing.get().is_none_or(|v| v.window == self.live)
            && line == self.cursor_line()
        {
            return None;
        }
        let path = self.current_buffer().path()?;
        let mut loudest: Option<&crate::problem::Problem> = None;
        for p in self
            .problems
            .of(path)
            .iter()
            .filter(|p| p.line == line && p.severity >= level)
        {
            if loudest.is_none_or(|was| p.severity > was.severity) {
                loudest = Some(p);
            }
        }
        let p = loudest?;
        let message = p
            .message
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join("  ")
            .replace(|c: char| c.is_control(), " ");
        Some((p.severity, message))
    }

    /// The least a diagnostic must be to be drawn after its line, or `None`
    /// for none (`[editor] end_of_line_diagnostics`, `:view-diagnostics`).
    pub fn end_of_line_diagnostics(&self) -> Option<crate::problem::Severity> {
        self.end_of_line_diagnostics
    }

    pub fn set_end_of_line_diagnostics(&mut self, level: Option<crate::problem::Severity>) {
        self.end_of_line_diagnostics = level;
    }

    /// Whether files' vim modelines are read (`[editor] modeline`).
    pub fn set_modeline(&mut self, on: bool) {
        self.modeline = on;
    }

    /// Whether `.editorconfig` files are read (`[editor] editorconfig`).
    pub fn set_editorconfig(&mut self, on: bool) {
        self.editorconfig = on;
    }

    /// The last folder `.editorconfig` files are looked for in.
    #[cfg(test)]
    pub(crate) fn set_editorconfig_stop(&mut self, stop: std::path::PathBuf) {
        self.editorconfig_stop = Some(stop);
    }

    /// **What the `.editorconfig` files say about `path`**: nothing when
    /// they are not read.
    pub(crate) fn editorconfig_of(&self, path: &std::path::Path) -> crate::editorconfig::Said {
        match self.editorconfig {
            true => crate::editorconfig::read(path, self.editorconfig_stop.as_deref()),
            false => crate::editorconfig::Said::default(),
        }
    }

    /// Read them again for buffer `i`, at its name as it is now.
    pub(crate) fn read_editorconfig(&mut self, i: usize) {
        let said = match self.buffers[i].path() {
            Some(path) => self.editorconfig_of(path),
            None => crate::editorconfig::Said::default(),
        };
        self.buffers[i].take_editorconfig(said);
    }

    /// 服務器一共說了幾句。
    #[doc(hidden)]
    pub fn problem_count(&self) -> usize {
        self.problems.count()
    }

    /// **光標這一行上，服務器說的話**——浮框要畫的那一條。
    ///
    /// 一行是紅的，要看得到它是什麼錯：號碼旁邊那一格只說得出**有多響**，說不出
    /// 是什麽。
    ///
    /// Warning: **一行可能有好幾句，最響的那一句先說**，後面的跟在它下面——`conut` 那
    /// 一行 rust-analyzer 同時說「找不到這個函數」和「有個 `count` 長得像」，而
    /// 只給前一句等於把最有用的那半截藏起來。
    ///
    /// 交出來的是「標題、正文」：標題是響度（錯誤/警告/說明/建議），正文是話
    /// 本身。畫成什麽樣是前端的事。
    pub fn problem_here(&self) -> Option<(crate::problem::Severity, Vec<String>)> {
        let path = self.current_buffer().path()?;
        let line = self.cursor_line();
        let mut said: Vec<&crate::problem::Problem> = self
            .problems
            .of(path)
            .iter()
            .filter(|p| p.line == line)
            .collect();
        if said.is_empty() {
            return None;
        }
        // 最響的在前；一樣響的按原來的次序（服務器自己排過）。
        said.sort_by_key(|p| std::cmp::Reverse(p.severity));
        let loudest = said[0].severity;
        let body = said
            .iter()
            .map(|p| match &p.source {
                // 誰說的，寫在話後面的括號裏——同一行上 rustc 和 clippy 各說一句
                // 的時候，那是唯一分得出來的線索。
                Some(who) => format!("{}（{who}）", p.message.replace('\n', " ")),
                None => p.message.replace('\n', " "),
            })
            .collect();
        Some((loudest, body))
    }

    // ---- `gd` 問服務器（#53 ②）---------------------------------------------

    /// **把「這個東西寫在哪」問出去**，問得出就回 `true`。
    ///
    /// 只在**代碼檔**上問：一份 `.md` 裏的「定義」是腳注、鏈接和百科名，那三種
    /// `gd` 自己答得了，而一份 `.rs` 裏一個都不會有。
    ///
    /// Warning: **問完不等**。編輯器是一條線程，答案下一趟循環纔回得來——所以這裏只
    /// 把問題放下，光標過一會兒纔跳。helix 也是這樣（它的請求同樣是異步的）。
    pub(super) fn ask_where_this_is_written(&mut self, kind: crate::lsp::Goto) -> bool {
        if !self.server_answers_here() {
            return false;
        }
        let Some(path) = self
            .current_buffer()
            .path()
            .map(std::path::Path::to_path_buf)
        else {
            return false;
        };
        let rope = self.current_buffer().rope();
        let line = rope.char_to_line(self.sel.head().min(rope.len_chars()));
        let text = rope.line(line).to_string();
        // Warning: 問出去的列是 **UTF-16 碼元**，不是字符數。
        let chars = self.sel.head() - rope.line_to_char(line);
        self.definition_query = Some((path, line, crate::problem::utf16_column(&text, chars)));
        self.definition_kind = kind;
        self.asked_where_from = Some((self.current_buffer().id(), self.sel.head()));
        self.status = say!("lsp.asking");
        true
    }

    /// `gd` 問出去的那一句，給前端發（下一趟循環取走）。
    /// **此刻有没有一句 `gd` 等着發**——前端拿它決定要不要解釋為什麽還没發。
    pub fn definition_query_is_pending(&self) -> bool {
        self.definition_query.is_some()
    }

    pub fn take_definition_query(&mut self) -> Option<(std::path::PathBuf, usize, usize)> {
        self.definition_query.take()
    }

    /// **那一句問話，看一眼而不取走**。
    ///
    /// Warning: **發出去不等於問完了。** 發的那一下就取走的話，服務器答一句空的
    /// 就只能當「哪兒都没寫」——而還在建索引的 rust-analyzer 對
    /// `textDocument/definition` 答的正是一個空數組。問話留到**答案說得準**那
    /// 一刻纔取（[`Editor::take_definition_query`]），中間那幾趟它還在手上，
    /// 服務器忙完了自己會再問一次。
    pub fn definition_query(&self) -> Option<(std::path::PathBuf, usize, usize)> {
        self.definition_query.clone()
    }

    /// Which place that question asks for.
    pub fn definition_kind(&self) -> crate::lsp::Goto {
        self.definition_kind
    }

    /// **`gD` `gy` `gi`: the declaration, the type, an implementation**
    /// (helix's keys): asked of the language server as `gd`'s
    /// definition is. A file no server serves says so.
    pub(super) fn ask_for_place(&mut self, kind: crate::lsp::Goto) {
        if !self.ask_where_this_is_written(kind) {
            self.status = say!("lsp.not-served");
        }
    }

    /// **答案回來了：去那兒**（#53 ②）。
    ///
    /// Warning: **列是 UTF-16 的，而這一頭數字符**——換算要那一行的正文，所以它在這裏
    /// 做，在檔已經打開之後。
    pub fn go_to_definition(&mut self, place: &crate::lsp::Place) {
        // **問完就走開的人，不許把他拽回來**。答案隔幾百毫秒纔到，
        // 而那幾百毫秒裏光標可能已經挪開、緩衝區可能已經換掉、人可能已經在插入
        // 態打字——那時候 `open_file` ＋ `set_cursor` 是把正在寫的那一段從腳下
        // 抽走。懸停與補全都各有這一道閘。
        let here = (self.current_buffer().id(), self.sel.head());
        if self.asked_where_from.take() != Some(here) {
            return;
        }
        self.remember_jump();
        if self.current_buffer().path() != Some(place.path.as_path()) {
            if let Err(err) = self.open_file(&place.path) {
                self.status = say!("buffer.cannot-open", place.path.display(), err);
                return;
            }
        }
        let rope = self.current_buffer().rope();
        let line = place.line.min(crate::motion::last_line(rope));
        let text = rope.line(line).to_string();
        let at = rope.line_to_char(line) + crate::problem::char_column(&text, place.utf16_column);
        self.set_cursor(at.min(rope.len_chars()));
        // helix centres it even on screen (`jump_to_location`).
        self.centre_here();
        self.status = say!("lsp.went", self.current_buffer().display_name(), line + 1);
    }

    /// 服務器說不出這個東西寫在哪。
    pub fn no_definition(&mut self) {
        self.status = say!("lsp.nowhere");
    }

    // ---- `空格 k` 問服務器這是什麽（#53 ③）--------------------------------

    /// **把「這是什麽」問出去**，問得出就回 `true`。
    ///
    /// 與 `gd` 同一個形狀，同一條理由：只在代碼檔上問，問完不等。鍵位是
    /// `空格 k`，helix 的 hover 也是這一個。
    /// **`空格 k`/`空格 K`：把光標底下這個東西講給我聽**（#426）。
    ///
    /// Warning: **講什麽看稿子**：代碼裏是服務器說的那個名字，散文裏是百科詞條，
    /// 不是「這不是程序文件」。兩個鍵說的是同一句話，而
    /// 「畫在哪」是另一件事——`afloat` 那一半，見 [`Editor::ask_for_info`]。
    pub(super) fn ask_what_this_is(&mut self, afloat: bool) -> bool {
        // Writing asks the wiki; code, in a program or in Typst, the server.
        if !self.server_spot(self.sel.head()) {
            return self.show_the_wiki_here(afloat);
        }
        if !self.serves_this_file() {
            self.status = match self.current_buffer().path() {
                None => say!("lsp.buffer-unsaved"),
                Some(_) => say!("lsp.not-served"),
            };
            return true;
        }
        let Some((path, line, utf16)) = self.where_the_cursor_is_in_code() else {
            return false;
        };
        if !self.ask_for_info(crate::sidebar::Info::Docs, afloat) {
            return true;
        }
        self.info_scroll = 0;
        self.hover_query = Some((path, line, utf16));
        self.status = say!("lsp.asking-what");
        true
    }

    /// **`空格 i`/`空格 I`：把這一行的診斷拿出來看**。
    ///
    /// 和 `空格 k`/`空格 K` 一個形狀：小寫浮、大寫進邊欄。Warning: **診斷不必問**
    /// ——它是服務器自己推過來的，早就在內存裏，所以這一支不發任何請求，也没有
    /// 那道三百毫秒的閘。
    pub(super) fn show_the_problem_here(&mut self, afloat: bool) {
        if self.problem_here().is_none() {
            self.status = say!("problem.none-here");
            // 同 `show_the_wiki_here`：大寫是「強制在邊欄」，開好了等着。
            if !afloat {
                self.make_room_for_the_info();
            }
            return;
        }
        self.ask_for_info(crate::sidebar::Info::Problems, afloat);
    }

    /// **`空格 x`/`X`：這一塊改之前寫的是什麼**。
    ///
    /// helix 没有這一件（它只有 `]g`/`[g` 跳塊、`空格 g` 那張改過的檔單子），vim
    /// 要靠插件；gitsigns／gitgutter／signify 三家的形狀一樣——行號槽標出塊、一個
    /// 鍵看、一個鍵還原——這裏照它們做。跳塊是 `]g`/`[g`。
    pub(super) fn show_the_change_here(&mut self, afloat: bool) {
        if self.change_here().is_none() {
            self.status = say!("change.none-here");
            // 同 `show_the_problem_here`：大寫是「強制在邊欄」，開好了等着。
            if !afloat {
                self.make_room_for_the_info();
            }
            return;
        }
        self.ask_for_info(crate::sidebar::Info::Change, afloat);
    }

    /// **把這一塊還原成 `HEAD` 那一份**（改動那一格裏的 `u`）。
    ///
    /// Warning: **它是一次改稿，不是一次 undo。** 所以走和別的改稿同一條路——記進
    /// 歷史、`u` 退得回來。三家插件也是這麼做的（`reset_hunk` 寫的是緩衝區，不是
    /// 盤上那個檔）。
    pub(super) fn restore_the_change_here(&mut self) -> bool {
        let Some(run) = self.change_here() else {
            self.status = say!("change.none-here");
            return false;
        };
        let (at, was) = (run.at.clone(), run.was.clone());
        let cut = run.how.is_cut();
        let rope = self.current_buffer().rope();
        // 剪口不佔內容：那幾行是從它**上面**（`CutAbove` 是從它自己那一行上面）
        // 剪掉的，所以還原就是把它們插回那個縫裏，一行都不刪。
        let (from, to) = match cut {
            true => {
                let seam = rope.line_to_char(at.start.min(rope.len_lines()));
                (seam, seam)
            }
            false => {
                let start = rope.line_to_char(at.start.min(rope.len_lines()));
                let end = rope.line_to_char(at.end.min(rope.len_lines()));
                (start, end)
            }
        };
        // In the file's own line ending: the diff was taken with `\r` off, and
        // a CRLF file must not get its restored lines back with LF.
        let eol = self.current_buffer().ending().to_string();
        let text = match was.is_empty() {
            // 純添的那一段：還原就是把它拿掉。
            true => String::new(),
            false => format!("{}{eol}", was.join(&eol)),
        };
        self.snapshot();
        let _ = self.current_buffer_mut().replace(from..to, &text);
        // 光標擺在還原出來那一段的頭上——下一下 `]g` 纔從這裏往下找。
        self.set_cursor(from.min(self.current_buffer().rope().len_chars()));
        self.clamp_cursor();
        true
    }

    /// 這一刻該不該浮那一則診斷，和它是什麽。
    pub fn problem_afloat(&self) -> Option<(crate::problem::Severity, Vec<String>)> {
        (self.info_afloat() == Some(crate::sidebar::Info::Problems))
            .then(|| self.problem_here())
            .flatten()
    }

    /// 光標此刻在哪個代碼檔的哪一行哪一列（**列是 UTF-16 碼元**）。
    ///
    /// `gd` 與 hover 問的是同一個位置，答案的算法也只該有一份。
    fn where_the_cursor_is_in_code(&self) -> Option<(std::path::PathBuf, usize, usize)> {
        self.where_in_code(self.sel.head())
    }

    /// **代碼裏第 `at` 格在哪** —— `(路徑, 行, utf16 列)`，問服務器用的坐標。
    ///
    /// 光標那一格是 [`Self::where_the_cursor_is_in_code`]；問別的格子的只有一處，
    /// 見 [`Self::a_hover_on_the_callee`]。
    fn where_in_code(&self, at: usize) -> Option<(std::path::PathBuf, usize, usize)> {
        if !self.serves_this_file() || !self.server_spot(at) {
            return None;
        }
        let path = self.current_buffer().path()?.to_path_buf();
        let rope = self.current_buffer().rope();
        let at = at.min(rope.len_chars());
        let line = rope.char_to_line(at);
        let text = rope.line(line).to_string();
        let chars = at - rope.line_to_char(line);
        Some((path, line, crate::problem::utf16_column(&text, chars)))
    }

    /// **What `Space k` would show with the cursor on `at`**, asked without
    /// the cursor going there: the pointer resting on a word of the text
    /// (`[editor] mouse_hover_text`). Writing answers at once with its 百科
    /// entry; code names the question a language server is to be asked.
    /// Nothing on white space, and nothing where `Space k` would only say
    /// there is nothing: a word no entry names, a file no server watches.
    ///
    /// The cursor, the selection, the scroll and the sidebar are not
    /// touched, and neither is anything `Space k` itself keeps.
    pub fn what_is_at(&self, at: usize) -> Option<Pointed<'_>> {
        let rope = self.current_buffer().rope();
        if rope.get_char(at).is_none_or(char::is_whitespace) {
            return None;
        }
        if !self.server_spot(at) {
            let (over, view) = self.wiki_at(at)?;
            return Some(Pointed::Entry { over, view });
        }
        let (path, line, utf16) = self.where_in_code(at)?;
        // The name the pointer is on, by the letters of a name; any other
        // sign stands alone.
        let named = |c: char| c.is_alphanumeric() || c == '_';
        let head = rope.line_to_char(line);
        let end = head + rope.line(line).len_chars();
        let (mut from, mut to) = (at, at + 1);
        if named(rope.char(at)) {
            while from > head && named(rope.char(from - 1)) {
                from -= 1;
            }
            while to < end && named(rope.char(to)) {
                to += 1;
            }
        }
        Some(Pointed::Code {
            over: from..to,
            path,
            line,
            utf16,
        })
    }

    /// **有人按過 `:reload-config`** —— 前端去重讀配置檔並推一遍。
    /// **設置面板存完之後也要重讀一遍**。
    ///
    /// `settings::apply` 的呼叫方是啓動和 `:reload-config`；面板的 `:w` 只寫檔的話，
    /// 把排版方向改成竪排、存、屏幕一動不動，也没有一句話說編輯器跑的還是舊的那一份。
    /// 面板存完走 `:reload-config` 那同一支推進編輯器。
    /// Where the global `config.toml` is, which `:config-open` opens.
    pub fn set_config_file(&mut self, path: std::path::PathBuf) {
        self.config_file = Some(path);
    }

    pub fn set_config_reload(&mut self) {
        self.config_reload = true;
    }

    pub fn take_config_reload(&mut self) -> bool {
        std::mem::take(&mut self.config_reload)
    }

    /// Whether the reload is `:reload-config` itself: the way back
    /// to the saved settings, so what `:theme` and the `:view-*` commands
    /// changed goes too. A save in the settings panel reloads without this.
    pub fn take_config_back(&mut self) -> bool {
        std::mem::take(&mut self.config_back)
    }

    /// **有人按過 `:check-config`** —— 前端去查那兩個檔，開一頁報告。
    pub fn take_config_check(&mut self) -> bool {
        std::mem::take(&mut self.config_check)
    }

    /// **有人按過 `:settings`** —— 前端去開那扇面板。
    pub fn take_settings_request(&mut self) -> bool {
        std::mem::take(&mut self.settings_request)
    }

    /// The setting `:settings <name>` named, left where it is.
    pub fn settings_target(&self) -> Option<&str> {
        self.settings_target.as_deref()
    }

    /// The setting `:settings <name>` named, if one was.
    pub fn take_settings_target(&mut self) -> Option<String> {
        self.settings_target.take()
    }

    /// **A `:genda-…` command**: `:genda` reads the article off the buffer
    /// now, while the selection is the one it was typed over;
    /// `:genda-top-chars` opens the page or changes its article, from a list
    /// only the front end holds; the rest need the page open.
    pub(super) fn ask_the_typing_page(&mut self, ask: crate::genda::Ask) {
        use crate::genda::Ask;
        if let Ask::Top(scope, n) = &ask {
            self.ask_for_the_top(scope, *n);
            return;
        }
        if matches!(ask, Ask::Open) {
            let (start, end) = self.selection();
            let rope = self.current_buffer().rope();
            let name = self.current_buffer().display_name();
            self.genda_article = Some(match end.saturating_sub(start) > 1 {
                true => (
                    say!("genda.article.selection", name),
                    rope.slice(start..end.min(rope.len_chars())).to_string(),
                ),
                false => (name, rope.to_string()),
            });
        } else if !self.genda_open && !matches!(ask, Ask::TopChars(..)) {
            self.status = say!("genda.not-open");
            return;
        }
        self.genda_asks.push(ask);
    }

    /// **`:genda-top` and its scopes**: the scope read the way 認詞 reads
    /// it, its most frequent 漢字 counted into an article, and the page
    /// opened on it (or its article changed, when it is open already).
    fn ask_for_the_top(&mut self, scope: &crate::search_panel::Where, n: usize) {
        use crate::search_panel::Where;
        let text = match scope {
            Where::Buffer => self.current_buffer().text(),
            Where::Buffers => self
                .buffers
                .iter()
                .filter(|b| !b.is_preview())
                .map(|b| b.text())
                .collect::<Vec<_>>()
                .join("\n"),
            Where::Working => self.text_under(&self.working_dir()).0,
            Where::Project => self.text_under(&self.root()).0,
            Where::Named(_) => return,
        };
        let top = crate::genda::top_chars(&text, n);
        if top.is_empty() {
            self.status = say!("genda.top-empty");
            return;
        }
        let name = match scope {
            Where::Buffer => say!("genda.top.buffer", top.len()),
            Where::Buffers => say!("genda.top.buffers", top.len()),
            Where::Working => say!("genda.top.working", top.len()),
            _ => say!("genda.top.project", top.len()),
        };
        self.genda_article = Some((name, top.into_iter().collect()));
        self.genda_asks.push(match self.genda_open {
            true => crate::genda::Ask::Article,
            false => crate::genda::Ask::Open,
        });
    }

    /// What the `:genda` family asked since the last look, oldest first.
    pub fn take_genda_asks(&mut self) -> Vec<crate::genda::Ask> {
        std::mem::take(&mut self.genda_asks)
    }

    /// The article read off the buffer by the last `:genda`.
    pub fn take_genda_article(&mut self) -> Option<(String, String)> {
        self.genda_article.take()
    }

    /// The front end opened or closed the typing page.
    pub fn set_genda_open(&mut self, on: bool) {
        self.genda_open = on;
    }

    /// **`:yume-words` was typed** — the front end opens the words page.
    pub fn take_word_page_request(&mut self) -> bool {
        std::mem::take(&mut self.word_page_request)
    }

    /// The front end opened or closed the words page.
    pub fn set_word_page_open(&mut self, on: bool) {
        self.word_page_open = on;
        if !on {
            self.word_page_close = false;
        }
    }

    /// `:q` while the words page is open.
    pub fn take_word_page_close(&mut self) -> bool {
        std::mem::take(&mut self.word_page_close)
    }

    /// The typing page's switches changed, or it is telling them first.
    pub fn set_genda_switches(&mut self, switches: crate::genda::Switches) {
        self.genda_switches = switches;
    }

    /// 前端進出那扇面板時說一聲。
    ///
    /// Warning: **核心要知道它開着**，因為 `:w` 與 `:q` 在那時說的是面板，不是緩衝區。
    /// 不說的話，設置面板上按 `:w` 會把眼前那一章存一遍——看起來像没反應，其實
    /// 動的是別的東西。
    pub fn set_settings_open(&mut self, on: bool) {
        self.settings_open = on;
    }

    /// **Normal 下按過 Esc 而它没別的事可做**——前端該把輸入法的挂起再說一遍。
    pub fn take_say_it_again(&mut self) -> bool {
        std::mem::take(&mut self.say_it_again)
    }

    /// 前端接上/丟掉一個語言服務器的時候說一聲，給 `:diagnostics-all` 頂上那一行。
    pub fn note_the_server(&mut self, line: Option<String>) {
        self.server_line = line;
    }

    /// **語言服務器在等回話嗎**——前端每一輪說一聲，狀態行上那八個點靠它轉。
    pub fn note_the_server_is_busy(&mut self, since: Option<std::time::Instant>) {
        self.server_busy_since = since;
    }

    /// 從什麽時候起在等，`None` ＝ 没在等。
    pub fn server_busy_since(&self) -> Option<std::time::Instant> {
        self.server_busy_since
    }

    /// **這份檔該有語言服務器而没有**——前端每一輪說一聲，同上一條。
    pub fn note_the_server_is_missing(&mut self, missing: bool) {
        self.server_missing = missing;
    }

    /// 配了服務器、可它没在跑（没裝、起不來、退了）。
    pub fn server_is_missing(&self) -> bool {
        self.server_missing
    }

    /// `:diagnostics-all` 頂上那一行，没有服務器就是 `None`。
    pub(super) fn the_server_line(&self) -> Option<&str> {
        self.server_line.as_deref()
    }

    /// **此刻有没有一句問話等着發**——前端拿它決定要不要解釋為什麽發不出去。
    pub fn hover_query_is_pending(&self) -> bool {
        self.hover_query.is_some()
    }

    /// `空格 k` 問出去的那一句，給前端發（下一趟循環取走）。
    pub fn take_hover_query(&mut self) -> Option<(std::path::PathBuf, usize, usize)> {
        self.hover_query.take()
    }

    /// **答案回來了：浮出來**（#53 ③）。
    ///
    /// Warning: **記下問的時候光標在哪**：這一則是**問出來的**，所以光標一走它就該
    /// 没——跟着光標自己冒出來的是診斷，那一種纔該一直在。
    pub fn show_hover(&mut self, told: impl Into<crate::lsp::Told>) {
        let told: crate::lsp::Told = told.into().coloured(self.code_language());
        self.hovered = Some((self.what_the_hover_covers(&told), told));
        self.info_scroll = 0;
        self.status = String::new();
        // Warning: **鍵不跟過去**。送進邊欄是為了讀得完，而讀得完得走得動——可要
        // 走得動有 `空格 4`，和別的邊欄一個樣；搶走鍵的代價是人正在寫字的時候光標被
        // 挪走，焦點要留在正文。
        self.refresh_sidebar();
    }

    /// 服務器對這個東西無話可說。
    ///
    /// Warning: **跟着光標走的時候不出聲**：那一問是編輯器自己發的，
    /// 報一句「服務器無話可說」等於每走到一個標點就罵一次。面板清空就是答覆。
    pub fn no_hover(&mut self) {
        self.hovered = None;
        // 手動叫出來的那一次要當場作廢，不然那一格會空着等到光標動——而「空着」
        // 的意思是「還在問」，不是「問完了，没有」。
        //
        // Warning: **只作廢文檔那一次。** 這一句是服務器隔了一趟循環纔回的，那時
        // `info_asked` 可能早已經是別人了（問完 `空格 k` 馬上按 `空格 d`）——
        // 無條件 `take()` 會替那一位關窗。
        let by_hand = matches!(self.info_asked, Some((crate::sidebar::Info::Docs, _)));
        if by_hand {
            self.info_asked = None;
        }
        match by_hand {
            true => self.status = say!("lsp.speechless"),
            false => self.refresh_sidebar(),
        }
    }

    /// **跟着光標那一問，這一刻該不該發出去**。
    ///
    /// 前端每一輪問一次。三個條件：開關開着、光標停穩了、而且不是上一次問過的
    /// 那一格。Warning: **停穩纔問，是為了不閃**——按住 `j` 連走的時候一格都不問，面板
    /// 上停着上一條；手一停，三百毫秒後問一次，答案回來纔換（服務器無話可說就
    /// 清空）。
    pub fn docs_owed(&mut self) -> Option<(std::path::PathBuf, usize, usize)> {
        if self.info_live() != crate::sidebar::Info::Docs {
            return None;
        }
        let at = self.sel.head();
        if self.docs_asked_at == Some(at) {
            return None;
        }
        // **手上那一則還說着這個東西，就別再問一遍**。
        //
        // 判準要是「光標還在問過的那一個字上」，在 `counted` 裏走一格就是一次新的
        // 問答：面板收掉、三百毫秒、再問、再畫——没效率，而且那一閃一閃纔是讀者
        // 看見的東西。服務器說得出
        // 它說的是哪一段，那就以那一段為準。
        if self
            .hovered
            .as_ref()
            .is_some_and(|(over, _)| over.contains(&at))
        {
            self.docs_asked_at = Some(at);
            self.docs_moved = None;
            return None;
        }
        let moved = *self.docs_moved.get_or_insert_with(std::time::Instant::now);
        if moved.elapsed() < DOCS_SETTLE {
            return None;
        }
        self.docs_asked_at = Some(at);
        self.docs_moved = None;
        // 不是代碼、或者光標不在一個名字上：把面板清空，別留着上一條。
        let Some(query) = self.where_the_cursor_is_in_code() else {
            self.hovered = None;
            self.refresh_sidebar();
            return None;
        };
        Some(query)
    }

    /// 浮着的那一則從第幾行畫起。
    pub fn info_scroll(&self) -> usize {
        self.info_scroll
    }

    /// **翻那一扇浮窗**——`by` 行，負數往回。
    ///
    /// 回 `true` ＝ 這一鍵歸浮窗，正文不必再看它一眼。Warning: **只有浮着的那一份收
    /// 鍵**：進了邊欄的那一份走邊欄自己的 `jk`，而邊欄是走得進去的
    /// （`空格 4`）——浮窗不是。
    ///
    /// Warning: **五種都收**（#426）。只有文檔收的話，散文稿子裏默認浮的是
    /// **百科**——一條長詞條被切在「…」上，`C-u`/`C-d` 卻去翻了正文，等於没有出路。
    ///
    /// Warning: **那一格開着的時候翻的是那一格**。五種共用一個容器，那就該共用
    /// 一套翻頁鍵——而「光標就在編輯區」正是這四個鍵的全部價值：讀完一條長詞
    /// 條不必先把光標挪進邊欄。
    ///
    /// Warning: **A float that cannot move gives the key back**. Answering
    /// `true` whenever a float is up, a float that shows all it has would eat
    /// the key and nothing would move — a one-line diagnostic would stop
    /// `C-d` paging.
    /// How far the float can go is the drawing's count when there is one
    /// (`note_float_room`): it counts wrapped rows, so a long diagnostic that
    /// is cut pages too, and a short hover that shows whole does not. One
    /// that does scroll keeps the keys at its end, as helix's popup does, so
    /// a reader paging through it is not thrown into the text.
    ///
    /// The sidebar's 百科 page keeps its own scroll (`wiki_scroll`), as its
    /// own `j`/`k` do, so the four keys move what the page draws from.
    pub(super) fn scroll_the_float(&mut self, by: isize) -> bool {
        let Some(last) = self.info_paging_room() else {
            return false;
        };
        let step = |at: usize| at.min(last).saturating_add_signed(by).min(last);
        match (self.info_in_the_sidebar(), self.info_now()) {
            (Some(_), Some(crate::sidebar::Info::Wiki)) => {
                let (at, _) = self.wiki_scroll_now();
                self.set_wiki_scroll(step(at));
            }
            (Some(_), _) => self.panel_scroll = step(self.panel_scroll),
            (None, _) => self.info_scroll = step(self.info_scroll),
        }
        true
    }

    /// **How far the four paging keys can move the info shown**, `None` when
    /// they move nothing and go to the text.
    ///
    /// The one answer both the keys (`scroll_the_float`) and the command
    /// line (`the_way_back_to_the_list`) ask, so the row never names keys
    /// that would turn the page instead. Counted as drawn where the front end
    /// counted it — the float's rows (`note_float_room`), the sidebar's
    /// (`note_sidebar_room`) — and by the text's own lines where it did not.
    pub(super) fn info_paging_room(&self) -> Option<usize> {
        // 最多翻到最後一行，不翻到空白裏去。
        let last = self.how_tall_the_info_is()?.saturating_sub(1);
        let drawn = match self.info_in_the_sidebar() {
            Some(_) => self.sidebar_room.get(),
            None => self.float_room.get(),
        };
        Some(drawn.unwrap_or(last)).filter(|&room| room > 0)
    }

    /// 此刻擺着的那一則有幾行——`None` ＝ 什麽都没擺。
    ///
    /// Warning: **數的是折行**前**的行**，和畫的那一頭數出來的不是同一個數。夾不
    /// 準没關係：畫的那一趟自己再夾一次（`panel.rs` 的 `count - cap`），這裏只要
    /// 別讓它一路翻進空白裏。
    fn how_tall_the_info_is(&self) -> Option<usize> {
        use crate::sidebar::Info;
        match self.info_now()? {
            Info::Docs => Some(self.hover_here()?.lines().count()),
            Info::Wiki => Some(self.wiki_here()?.as_prose().lines().count()),
            Info::Problems => Some(self.problem_here()?.1.len()),
            Info::Change => {
                let run = self.change_here()?;
                Some(run.was.len() + self.change_now().len())
            }
            // Warning: **成對字段的那兩種不收這四個鍵**。
            // 一是它們畫成兩欄（`Body::Keys`），本來就不按行翻；二是記錄**一直
            // 浮着**——讀成格子的時候它跟着光標，於是收了鍵就等於把格子的翻頁
            // 永遠吃掉。它們讀不完的出路是底邊那一行寫的「進邊欄」。
            Info::Dictionary | Info::Record => None,
        }
    }

    /// **還有多久該問那一句**，`None` ＝ 没什麽等着。
    ///
    /// Warning: **不給這個數，那一問永遠不會自己發出去。** 光標是按鍵挪的，那一下把
    /// 循環叫醒了，可那時三百毫秒還没到；循環接着睡，而睡着的循環不會再看一眼
    /// 鬧鐘——除非有人先告訴它鬧鐘幾點響。同 `autosave_due_in` 那一族。
    pub fn docs_due_in(&self) -> Option<std::time::Duration> {
        let moved = self.docs_moved?;
        (self.info_live() == crate::sidebar::Info::Docs)
            .then(|| DOCS_SETTLE.saturating_sub(moved.elapsed()))
    }

    /// 按了一個鍵——跟着走的那一問要重新等它停穩。
    ///
    /// Warning: **不問光標動没動**。這一支跑在派鍵**之前**，那時
    /// 光標還没挪——拿「動没動」當條件，答完一次之後的下一鍵就重新起不了錶，於是
    /// 那一問要等到再下一鍵纔算數。按住 `j` 連走照樣一格都不問：攔住它的是
    /// `docs_asked_at`（同一格不重複問）和這隻錶本身。
    pub(super) fn the_cursor_moved_under_the_docs(&mut self) {
        if self.info_live() == crate::sidebar::Info::Docs {
            self.docs_moved = Some(std::time::Instant::now());
        }
    }

    /// **光標離開了問的那一格，那一則說明就作廢**。
    ///
    /// Warning: 光標一走只是**不畫**而答案還留着的話，走回那一格它又冒出來了。
    /// 那一則是問出來的，問題已經過去了。
    ///
    /// 同 [`Editor::forget_a_dictionary_nobody_is_reading`]，在派鍵**之前**掃：
    /// 挪開光標的那一鍵掃的時候光標還没挪，掃不掉；下一鍵纔掃得掉——而那正是
    /// 「走回去」的那一鍵，所以它回不來。
    pub(super) fn forget_a_hover_nobody_is_looking_at(&mut self) {
        let Some((over, _)) = self.hovered.as_ref() else {
            return;
        };
        // 送進邊欄的那一份（`空格 K`），鍵在它身上的時候光標本來就不動。
        if self.reading_the_info() || over.contains(&self.sel.head()) {
            return;
        }
        self.hovered = None;
    }

    /// **那一則說的是正文的哪一段**，換成字偏移。
    ///
    /// 服務器給的是行與 UTF-16 列，而這一頭數的是字——換算要那一行的正文，所以
    /// 它在這裏做，同 [`Editor::go_to_definition`]。
    ///
    /// 不給範圍的那種服務器退回「問的那一個字」。
    fn what_the_hover_covers(&self, told: &crate::lsp::Told) -> std::ops::Range<usize> {
        let here = self.sel.head();
        let Some(over) = told.over else {
            return here..here + 1;
        };
        let rope = self.current_buffer().rope();
        let spot = |(line, utf16): (usize, usize)| {
            let line = line.min(crate::motion::last_line(rope));
            let text = rope.line(line).to_string();
            rope.line_to_char(line) + crate::problem::char_column(&text, utf16)
        };
        let (from, to) = (spot(over.from), spot(over.to));
        match from < to {
            true => from..to,
            // 服務器給了一個空範圍（有的對關鍵詞就這樣）：照舊算一個字。
            false => here..here + 1,
        }
    }

    /// 這會兒該不該畫那一則說明——光標還在它說的那一段裏纔算。
    pub fn hover_here(&self) -> Option<&str> {
        let (over, told) = self.hovered.as_ref()?;
        over.contains(&self.sel.head())
            .then_some(told.text.as_str())
    }

    /// **The colours of the code lines of [`Self::hover_here`]**: empty when
    /// it is not being shown, or holds no code a grammar here can read.
    pub fn hover_code(&self) -> &[crate::lsp::CodeLine] {
        match self.hover_here() {
            Some(_) => self
                .hovered
                .as_ref()
                .map(|(_, told)| told.code.as_slice())
                .unwrap_or(&[]),
            None => &[],
        }
    }

    /// **The language this page is written in**, when it is code: what a
    /// server's code block that names no language is written in.
    pub fn code_language(&self) -> Option<crate::code::Language> {
        match self.current_buffer().syntax() {
            crate::syntax::Syntax::Code(language) => Some(language),
            crate::syntax::Syntax::Typst => Some(crate::code::Language::Typst),
            _ => None,
        }
    }

    /// **那一則是不是 Markdown**——服務器自己說的（`MarkupContent.kind`）。
    ///
    /// Warning: 不許無條件當 Markdown 畫，不然只會說純文本的服務器被誤畫：
    /// `*` 成了強調、`#` 成了標題。答不出東西的時候回 `true`，那一格本來也不
    /// 畫任何東西。
    pub fn hover_is_markdown(&self) -> bool {
        self.hovered
            .as_ref()
            .map(|(_, told)| told.markdown)
            .unwrap_or(true)
    }

    /// 那一則說明該不該**浮**在光標旁邊。
    pub fn hover_afloat(&self) -> Option<&str> {
        (self.info_afloat() == Some(crate::sidebar::Info::Docs))
            .then(|| self.hover_here())
            .flatten()
    }

    // ---- `C-n` 問服務器接下來能打什麽（#53 ④）------------------------------

    /// **把「接下來能打什麽」問出去**，問得出就回 `true`。
    pub(super) fn ask_what_comes_next(&mut self, by_hand: bool) -> bool {
        let Some((path, line, utf16)) = self.where_the_cursor_is_in_code() else {
            return false;
        };
        self.completion_query = Some((path, line, utf16));
        self.completion_at = Some(self.sel.head());
        self.completion_by_hand = by_hand;
        true
    }

    /// **這個括號裏該填什麼**——簽名提示。
    ///
    /// 插入態裏打 `(`，函數的說明不必另按就出來。helix 的 `auto-signature-help` 是
    /// 同一件事，出廠開着。
    ///
    /// The rules, helix's (`helix-term/src/handlers/signature_help.rs`):
    ///
    /// - **Only in Insert, only in code**, as [`Self::maybe_ask_what_comes_next`].
    /// - **The server's own trigger characters ask** (rust-analyzer: `(`, `,`,
    ///   `<`); `(` and `,` until the server has said which.
    /// - **Entering Insert asks**, and **while one is up, every edit or caret
    ///   move asks again** after [`SIGNATURE_AGAIN`] — see
    ///   [`Self::keep_the_signature_up`]. That is what keeps it up while an
    ///   argument is typed and moves the gold to the parameter under the caret.
    /// - **An empty answer to those closes it**, as helix's does; `)` does not
    ///   close it by itself (in `f(g(x)`, `f` is still being filled).
    pub(super) fn maybe_ask_for_a_signature(&mut self, just_typed: &str) {
        if !self.serves_this_file() || self.mode != Mode::Insert || just_typed.is_empty() {
            return;
        }
        let Some(last) = just_typed.chars().last() else {
            return;
        };
        let before: String = {
            let rope = self.current_buffer().rope();
            let head = self.sel.head().min(rope.len_chars());
            rope.slice(head.saturating_sub(4)..head).to_string()
        };
        if !self
            .signature_triggers_here()
            .iter()
            .any(|t| !t.is_empty() && before.ends_with(t.as_str()))
        {
            return;
        }
        let Some((path, line, utf16)) = self.where_the_cursor_is_in_code() else {
            return;
        };
        // **記的是這一次調用的左括號，不是剛打的那一個字**。
        //
        // 記「剛打的那個觸發字」的話，先打 `std::env::var(` 顯示了簽名，接着打
        // `println!(` 時還顯示 `std::env::var` 的簽名——打下新的 `(` 時這一格跟著
        // 更新了，而 `self.signature` 裏還壓著上一次的答案，於是**新括號配舊答案**，
        // 守衛一路放行。
        //
        // 所以分成兩件事：
        //
        // - 打的是 `(`：這是**另一次調用**。記下新的左括號，並且把舊答案扔掉——
        //   它說的是別人家的事。新答案回來之前什麼都不畫。
        // - 打的是 `,`：還是**同一次調用**，只是跳到下一個參數。左括號不動，
        //   舊答案留著畫——否則每打一個逗號那一扇就闃一下。
        if last != ',' {
            self.signature = None;
            self.signature_on = self.sel.head().checked_sub(1);
        } else if self.signature_on.is_none() {
            // 一開始就打在一個現成的調用裏的逗號上：没有左括號可記，那就記逗號自己。
            self.signature_on = self.sel.head().checked_sub(1);
        }
        self.signature_query = Some((path, line, utf16));
        self.signature_again = false;
        self.signature_due = None;
    }

    /// The trigger characters of the servers for this file's language.
    fn signature_triggers_here(&self) -> Vec<String> {
        // The keys the front end files a server's answers under.
        let language = match self.current_buffer().syntax() {
            crate::syntax::Syntax::Code(language) => language.name(),
            crate::syntax::Syntax::Typst => "typst",
            _ => return Vec::new(),
        };
        match self.signature_triggers.get(language) {
            Some(triggers) => triggers.clone(),
            None => vec!["(".to_string(), ",".to_string()],
        }
    }

    /// **A server said which characters ask for a signature** (on its
    /// `initialize` answer). Two servers for one language: either one's.
    pub fn set_signature_triggers(&mut self, language: &str, triggers: Vec<String>) {
        let known = self
            .signature_triggers
            .entry(language.to_string())
            .or_default();
        for trigger in triggers {
            if !known.contains(&trigger) {
                known.push(trigger);
            }
        }
    }

    /// **After every key and every committed string**: the half of helix's
    /// signature rules that is not about one character. `was` is
    /// the mode, buffer, revision and caret before.
    ///
    /// Entering Insert asks at once (helix asks on the mode switch; at once
    /// rather than after its 120 ms, as the trigger characters here do). While a signature is up or asked for, an edit
    /// or a caret move asks again once things have been still for
    /// [`SIGNATURE_AGAIN`].
    pub(super) fn keep_the_signature_up(&mut self, was: (Mode, u64, u64, usize)) {
        if self.mode != Mode::Insert || !self.serves_this_file() {
            return;
        }
        if was.0 != Mode::Insert {
            if let Some(here) = self.where_the_cursor_is_in_code() {
                self.signature = None;
                self.signature_on = None;
                self.signature_query = Some(here);
                self.signature_again = true;
                self.signature_due = None;
            }
            return;
        }
        let buffer = self.current_buffer();
        if (was.1, was.2, was.3) == (buffer.id(), buffer.revision(), self.sel.head()) {
            return;
        }
        // A trigger character has just asked.
        if self.signature_query.is_some() {
            return;
        }
        if self.signature.is_some()
            || self.signature_asked_at.is_some()
            || self.signature_due.is_some()
        {
            self.signature_due = Some(std::time::Instant::now() + SIGNATURE_AGAIN);
        }
    }

    /// How long until the signature is asked for again, if it is to be.
    pub fn signature_due_in(&self) -> Option<std::time::Duration> {
        self.signature_due
            .map(|due| due.saturating_duration_since(std::time::Instant::now()))
    }

    /// Ask again if it is time. The front end calls this every turn.
    pub fn signature_tick(&mut self) {
        let Some(due) = self.signature_due else {
            return;
        };
        if std::time::Instant::now() < due {
            return;
        }
        self.signature_due = None;
        if self.mode != Mode::Insert {
            return;
        }
        if let Some(here) = self.where_the_cursor_is_in_code() {
            self.signature_query = Some(here);
            self.signature_again = true;
        }
    }

    /// 簽名那一問，交給前端發。
    ///
    /// **問的地方記下來**：服務器說「没有簽名」的時候要在**同一處**回頭問一句
    /// hover（見 [`Self::show_signature`]）。
    pub fn take_signature_query(&mut self) -> Option<(std::path::PathBuf, usize, usize)> {
        let asked = self.signature_query.take();
        if asked.is_some() {
            self.signature_asked_at.clone_from(&asked);
        }
        asked
    }

    /// **簽名回空之後要補問的那一句 hover**，給前端發。
    pub fn take_signature_doc_query(&mut self) -> Option<(std::path::PathBuf, usize, usize)> {
        self.signature_doc_query.take()
    }

    /// **答案回來了**。
    ///
    /// `None` ＝ 服務器說不出簽名。**那就在同一處問一句 hover**——量出來的：
    /// rust-analyzer 對**宏**一律回 `null`（`println!(` 就是），可同一處的 hover
    /// 答得好好的。先 signatureHelp，回空就退到 hover（最多正文第一段）。
    ///
    /// **同一次調用再問一遍，讀者換到的那個重載留着**，除非服務器自己改了它說
    /// 正在用的那一個（helix 的規矩）：打一個逗號不該把 `Alt-n` 換到的第三個重載
    /// 換回第一個；而服務器因為參數多了一個而換了重載，那是它知道得更多。
    /// **換了一次調用就不留**：`foo(a, bar(b), ` 裏答的是 `foo`，`bar` 那裏換到的
    /// 第幾個與它無關——調用認的是它的左括號。
    pub fn show_signature(&mut self, help: Option<crate::lsp::SignatureHelp>) {
        let again = std::mem::take(&mut self.signature_again);
        match help {
            Some(help) => {
                self.signature_asked_at = None;
                let call = self.call_bracket();
                let kept = self
                    .signature
                    .as_ref()
                    .filter(|was| was.call == call && was.help.active == help.active)
                    .map(|was| was.chosen);
                // A number past the overloads is the first, as the protocol says.
                let server = help.active.filter(|&at| at < help.all.len());
                let chosen = kept
                    .or(server)
                    .unwrap_or(0)
                    .min(help.all.len().saturating_sub(1));
                self.float_the_signature(help, chosen, call);
            }
            // Asked again (or on entering Insert) and nothing: the caret has
            // left the call. Closed, as helix's.
            None if again => {
                self.signature_asked_at = None;
                self.signature = None;
                self.signature_on = None;
            }
            // 没有簽名：回頭問一句 hover，問在**被調用的那個名字**上。
            None => self.signature_doc_query = self.a_hover_on_the_callee(),
        }
    }

    /// Float overload `chosen` of `help`, coloured by this page's grammar.
    fn float_the_signature(
        &mut self,
        help: crate::lsp::SignatureHelp,
        chosen: usize,
        call: Option<usize>,
    ) {
        let Some(one) = help.all.get(chosen) else {
            return;
        };
        let mut shown = one.shown(self.code_language());
        (shown.nth, shown.of) = (chosen, help.all.len());
        self.signature = Some(SignatureFloat {
            help,
            chosen,
            shown,
            call,
        });
    }

    /// **The opening bracket of the call the caret is in**: the nearest `(`
    /// before it that no `)` between closes, looked for no further back than
    /// [`Self::CALL_REACH`] characters. Brackets in strings and comments
    /// count as any other: a guess, used only to tell one call from the next.
    pub(super) fn call_bracket(&self) -> Option<usize> {
        let rope = self.current_buffer().rope();
        let head = self.sel.head().min(rope.len_chars());
        let mut depth = 0usize;
        for at in (head.saturating_sub(Self::CALL_REACH)..head).rev() {
            match rope.char(at) {
                ')' => depth += 1,
                '(' if depth == 0 => return Some(at),
                '(' => depth -= 1,
                _ => {}
            }
        }
        None
    }

    /// How far back [`Self::call_bracket`] looks.
    const CALL_REACH: usize = 4096;

    /// Whether the signature float is drawn: up, and not under the
    /// completion panel, which stands over it while it is open.
    fn signature_drawn(&self) -> bool {
        self.signature_here().is_some() && self.completion_panel().is_none()
    }

    /// **The next overload, or the one before** (`Alt-n`, `Alt-p`, helix's
    /// keys in its signature popup; `C-s`, Neovim's), round from the last to
    /// the first. `false` when the float is not drawn or holds one: under
    /// the completion panel the float is hidden, as helix's popup is, and a
    /// float nobody sees does not change.
    pub(super) fn cycle_signature(&mut self, forward: bool) -> bool {
        if !self.signature_drawn() {
            return false;
        }
        let Some(float) = self.signature.take() else {
            return false;
        };
        let n = float.help.all.len();
        if n < 2 {
            self.signature = Some(float);
            return false;
        }
        let chosen = match forward {
            true => (float.chosen + 1) % n,
            false => (float.chosen + n - 1) % n,
        };
        self.float_the_signature(float.help, chosen, float.call);
        true
    }

    /// **`C-s`, Neovim's `i_CTRL-S`**: with overloads drawn, the next one;
    /// otherwise ask for the signature here, by hand — inside a call whose
    /// bracket was typed before this Insert began, or after the float was
    /// closed. Nothing while the completion panel is open.
    ///
    /// The call's bracket is remembered as a typed `(` is, so an answer of
    /// nothing falls back to the hover on the name called, as it does after
    /// `println!(` ([`Self::show_signature`]).
    pub(super) fn signature_by_hand(&mut self) {
        if self.completion_panel().is_some() || self.cycle_signature(true) {
            return;
        }
        if self.mode != Mode::Insert || !self.serves_this_file() {
            return;
        }
        if let Some(here) = self.where_the_cursor_is_in_code() {
            self.signature = None;
            self.signature_on = self.call_bracket();
            self.signature_query = Some(here);
            self.signature_again = false;
            self.signature_due = None;
        }
    }

    /// **那一句回退的 hover 要問在哪一格**。
    ///
    /// Warning: **不是問簽名的那一格**（[`Self::signature_asked_at`]，左括號後面
    /// 那一格）。那一格對 signatureHelp 是對的（協議要的就是「我
    /// 正在填第幾個參數」），可 hover 問的是另一件事：「這一格上是什麽東西」。括號
    /// 裏面空無一物，問那裏的話 rust-analyzer 兩句都回 `null`，回退等於没有回退。
    ///
    /// 要問的那一格在手邊：[`Self::signature_on`] 記着這一次調用的左括號，被
    /// 調用的那個名字就貼在它前面。從括號往前走到第一個字母/數字/下劃線為止，
    /// `println!(` 跳過那個 `!` 落在 `n` 上。往前最多走四格——觸發字符本來就該挨着
    /// 名字，走得更遠就不是這一次調用的事了。
    fn a_hover_on_the_callee(&mut self) -> Option<(std::path::PathBuf, usize, usize)> {
        self.signature_asked_at = None;
        let bracket = self.signature_on?;
        let rope = self.current_buffer().rope();
        // **After a `(` only**: rust-analyzer adds `<` to the triggers, and in
        // `if v.len() < MAX` the walk back from `<` would land on `len` and
        // float its documentation as a signature. A macro's call
        // opens with `(`; a comparison is not one.
        if rope.get_char(bracket) != Some('(') {
            return None;
        }
        let head = rope.line_to_char(rope.char_to_line(bracket.min(rope.len_chars())));
        let mut at = bracket.min(rope.len_chars());
        for _ in 0..4 {
            if at == head {
                return None;
            }
            at -= 1;
            let c = rope.char(at);
            if c.is_alphanumeric() || c == '_' {
                return self.where_in_code(at);
            }
        }
        None
    }

    /// **回退那一句 hover 答回來了**：浮的是一則只有說明、没有簽名的簽名，
    /// 說明只取正文第一段（[`crate::lsp::first_paragraph`]），後面還有就單排一個
    /// `…`。要讀全部是 `空格 k` 的事。
    ///
    /// Warning: **它是散文，不是簽名那一行**：放在 `label` 裏就會照這一頁的語法
    /// 上色，一句英文被讀成一串標識符。
    pub fn show_signature_from_doc(&mut self, told: impl Into<crate::lsp::Told>) {
        let told: crate::lsp::Told = told.into();
        if crate::lsp::first_paragraph(&told.text).is_none() {
            return;
        }
        // Warning: **The hover's text is read already**: its entities are
        // characters. Read again as Markdown, `&amp;lt;` would come out `<`,
        // so its `&` goes back in as the entity it was.
        let text = match told.markdown {
            true => told.text.replace('&', "&amp;"),
            false => told.text,
        };
        let doc = crate::lsp::Doc {
            text,
            markdown: told.markdown,
        };
        let one = crate::lsp::Signature {
            doc: Some(doc),
            ..crate::lsp::Signature::default()
        };
        let call = self.call_bracket();
        self.float_the_signature(one.into(), 0, call);
    }

    /// **此刻該不該畫那一則簽名**。
    ///
    /// Warning: **出了插入態就不畫。** 它是打字當口的東西——`Esc` 之後還浮在那裏，就是
    /// 一則過期的答案佔着正文。位置不比：手正在往裏填字，光標當然一直在動，那正是
    /// 它要跟着的那次調用。
    pub fn signature_here(&self) -> Option<&crate::lsp::SignatureShown> {
        if self.mode != Mode::Insert {
            return None;
        }
        // Warning: **問它的那個括號還在不在**。
        //
        // 位置不比是對的——手正往括號裏填字，光標當然一直在走。要比的是另一件事：
        // **那一次調用還在嗎**。記下問的時候那個 `(` 在第幾格，這一格不再是它了，
        // 那一則就是上一次調用的答案，該收了。刪掉 `first_time_ever(` 再打 `println!`，
        // 原先那一格上現在是 `p`，就是這一條接住的。
        // Asked on entering Insert or again: no bracket was typed, and the
        // server's next answer is what closes it.
        if let Some(at) = self.signature_on {
            let rope = self.current_buffer().rope();
            // 那一格不再是觸發的那個字，或者光標退到了它前面：那一次調用没了。
            let triggers = self.signature_triggers_here();
            if at >= rope.len_chars()
                || !triggers.iter().any(|t| t.starts_with(rope.char(at)))
                || self.sel.head() <= at
            {
                return None;
            }
        }
        self.signature.as_ref().map(|float| &float.shown)
    }

    /// **字落到頁面上了，要不要順手問一句**（#53 ④，自動那一半）。
    ///
    /// 模型是**「只有當文字上屏才算字符落到屏幕上」觸發自動補全**。編碼串還在 IME 手裏的時候這裏一次都不會被叫到——那些鍵根本不進編輯
    /// 器——所以候選欄與補全單子永遠不會同時收同一個鍵。
    ///
    /// Warning: **只在詞的中間問。** 剛打完的是空格、括號、分號，那就是一個詞結束了，
    /// 這時候彈一張單子是打斷而不是幫忙；順手把上一張也收掉。`.` 與 `:` 例外——
    /// 它們正是「接下來能打什麽」最有用的兩個位置（`self.`、`std::`）。
    ///
    /// Warning: **問題只是放下，什麽時候發是前端的事**：服務器得先收到這一份的新正文，
    /// 否則它答的是上一版（見 `Servers::ask_next`）。
    pub(super) fn maybe_ask_what_comes_next(&mut self, just_typed: &str) {
        if self.mode != Mode::Insert {
            return;
        }
        // The server's list on screen narrows first; the server
        // is asked again only when its list said it is incomplete.
        if !just_typed.is_empty() && just_typed.chars().all(|c| c.is_alphanumeric() || c == '_') {
            let before = self.sel.head().saturating_sub(just_typed.chars().count());
            match self.narrow_the_server_list(before) {
                Some(false) => return,
                Some(true) => {
                    self.ask_what_comes_next(false);
                    return;
                }
                None => {}
            }
        }
        // Words and paths the text itself offers; in code, a path
        // before the server is asked.
        if self.offer_from_the_text(false) {
            return;
        }
        // In writing the words answer; the server only where the caret is on
        // code, so a chapter typed in Chinese does not ask it
        // for every character.
        if !self.server_answers_here() {
            self.offering = None;
            return;
        }
        let Some(last) = just_typed.chars().last() else {
            return;
        };
        // `#` and `@` open code and references in Typst; in a program they
        // are comments and decorators.
        let typst = self.current_buffer().syntax() == crate::syntax::Syntax::Typst;
        let asks = last.is_alphanumeric()
            || matches!(last, '_' | '.' | ':')
            || typst && matches!(last, '#' | '@');
        if !asks {
            self.offering = None;
            self.completion_query = None;
            self.completion_at = None;
            return;
        }
        self.ask_what_comes_next(false);
    }

    /// **有一句補全的問題等着發嗎**。
    /// **簽名那一問也等著發嗎**。
    ///
    /// 與 [`Self::completion_is_waiting`] 同一個理由：它也要服務器先收到剛打的那個
    /// `(`，和補全一樣及時。
    pub fn signature_is_waiting(&self) -> bool {
        self.signature_query.is_some()
    }

    ///
    /// 前端拿這一句決定要不要**現在就把 `didChange` 發出去**：那一發平常按
    /// 300 毫秒節流，而補全要等服務器收到剛打的那一個字母才答得出來，於是
    /// 單子慢上那一拍。補全要即時，不像文檔那樣等 300 毫秒。
    pub fn completion_is_waiting(&self) -> bool {
        self.completion_query.is_some()
    }

    /// `C-n` 問出去的那一句，給前端發（下一趟循環取走）。
    pub fn take_completion_query(&mut self) -> Option<(std::path::PathBuf, usize, usize)> {
        let asked = self.completion_query.take();
        if asked.is_some() {
            self.completion_sent = self.completion_at;
        }
        asked
    }

    /// **The answer is back: put the list up** (#53 ④).
    ///
    /// Warning: **The list is about the point it was asked at.** `None` in
    /// `completion_at` is not 「unknown」 but **that question was dropped**: a
    /// space or `;` ended the word and `maybe_ask_what_comes_next` cleared it.
    /// Shown anyway, the list would sit at the new caret while `Tab` used spans
    /// the server worked out on the old text, and cut the wrong characters —
    /// it changes the text.
    ///
    /// **An answer the caret has typed past is still the answer**,
    /// as long as only word characters were typed since: it is narrowed by the
    /// longer word, as helix narrows the list on screen. Anything else in
    /// between and it is stale.
    pub fn show_offers(&mut self, items: Vec<crate::lsp::Offer>, incomplete: bool) {
        // Not in Normal mode: "type a word, Esc" before the answer must not
        // draw the list over Normal mode.
        if self.mode != Mode::Insert {
            self.completion_sent = None;
            self.completion_at = None;
            return;
        }
        let asked = match self.completion_sent.take() {
            Some(sent) => sent,
            None => match self.completion_at.take() {
                Some(at) => at,
                None => return,
            },
        };
        if !self.only_word_typed_since(asked) {
            return;
        }
        let (line, column) = self.line_and_column(asked);
        match self.offer_the_server_list(ServerList {
            all: items,
            incomplete,
            line,
            column,
        }) {
            true => self.status = String::new(),
            false => self.no_offers(),
        }
    }

    /// **Words stand in when the server has nothing**, as Zed's
    /// `completions.words = "fallback"`: an empty answer, or no server for the
    /// language. In practice that is comments and strings, where rust-analyzer
    /// offers nothing. Whether words came up.
    fn words_stand_in(&mut self, list: &ServerList) -> bool {
        if !list.all.is_empty() {
            return false;
        }
        let Some(items) = self.word_offers(self.completion_by_hand) else {
            return false;
        };
        self.offering = Some(Offering {
            buffer: self.current_buffer().id(),
            at: self.sel.head(),
            items,
            chosen: None,
            prefill: None,
            server: Some(list.clone()),
        });
        true
    }

    /// The line of `at` and its UTF-16 column, as a server counts them.
    fn line_and_column(&self, at: usize) -> (usize, usize) {
        let rope = self.current_buffer().rope();
        let at = at.min(rope.len_chars());
        let line = rope.char_to_line(at);
        let text = rope.line(line).to_string();
        (
            line,
            crate::problem::utf16_column(&text, at - rope.line_to_char(line)),
        )
    }

    /// Only word characters between `asked` and the caret.
    fn only_word_typed_since(&self, asked: usize) -> bool {
        let head = self.sel.head();
        let rope = self.current_buffer().rope();
        asked <= head
            && head <= rope.len_chars()
            && rope
                .slice(asked..head)
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_')
    }

    /// Put a server's list up at the caret, narrowed, or the words that stand
    /// in for an empty one. Whether anything is up.
    fn offer_the_server_list(&mut self, list: ServerList) -> bool {
        if self.words_stand_in(&list) {
            return true;
        }
        let items = self.narrowed(&list);
        if items.is_empty() {
            self.offering = None;
            return false;
        }
        self.offering = Some(Offering {
            buffer: self.current_buffer().id(),
            at: self.sel.head(),
            items,
            chosen: None,
            prefill: None,
            server: Some(list),
        });
        true
    }

    /// The server's list as it stands for the caret now: narrowed by the word
    /// before it ([`crate::lsp::narrow`]), and each span on this line moved by
    /// however far the caret has gone since the question, so `Tab` replaces
    /// the whole word typed and not only the part the server saw.
    fn narrowed(&self, list: &ServerList) -> Vec<crate::lsp::Offer> {
        let (line, column) = self.line_and_column(self.sel.head());
        if line != list.line {
            return Vec::new();
        }
        let moved = column as i64 - list.column as i64;
        crate::lsp::narrow(&list.all, &self.word_before_the_cursor())
            .into_iter()
            .filter_map(|mut offer| {
                if let Some(span) = offer.replacing.as_mut().filter(|span| span.line == line) {
                    let to = span.to as i64 + moved;
                    if to < span.from as i64 {
                        return None;
                    }
                    span.to = to as usize;
                }
                Some(offer)
            })
            .collect()
    }

    /// **A letter typed or taken back narrows the list on screen**.
    ///
    /// In helix only the first letter of a name waits for the server; after
    /// it the list shrinks with no delay at all. `update_filter` re-scores
    /// the items it already has on every letter, and asks again only the
    /// servers that said `isIncomplete`, keeping the narrowed list up until
    /// their answer replaces it (`helix-term/src/ui/completion.rs`,
    /// `handlers/completion.rs`). Taking the word back to nothing closes it.
    ///
    /// `before` is where the caret was. `None` when no server list stood
    /// there; otherwise whether to ask the server again.
    pub(super) fn narrow_the_server_list(&mut self, before: usize) -> Option<bool> {
        let here = self.current_buffer().id();
        let stands = self
            .offering
            .as_ref()
            .is_some_and(|o| o.server.is_some() && (o.buffer, o.at) == (here, before));
        if !stands {
            return None;
        }
        let list = self.offering.take()?.server?;
        if self.word_before_the_cursor().is_empty() {
            return Some(false);
        }
        let again = list.incomplete;
        let words = list.all.is_empty();
        Some(match self.offer_the_server_list(list) {
            true => again,
            // Words that stood in for an empty answer: the server said there
            // is nothing here, and a longer word does not change that.
            false if words => again,
            // Nothing of it matches any more: ask afresh, as helix does.
            false => true,
        })
    }

    /// 服務器提不出什麽——**只有按過鍵問的那一次纔說出來**（見
    /// `completion_by_hand`）。
    pub fn no_offers(&mut self) {
        self.offering = None;
        if self.completion_by_hand {
            self.status = say!("lsp.nothing-to-offer");
        }
    }

    /// **光標前面那半個詞**——補全單子拿它篩（[`crate::lsp::narrow`]）。
    ///
    /// 從光標往回走，一直走到不是「名字的字」為止。`.`／`:` 不算在裏面：`self.unw`
    /// 問的是 `unw`，不是 `self.unw`——服務器給的那些 `label` 也只是方法名。
    fn word_before_the_cursor(&self) -> String {
        let rope = self.current_buffer().rope();
        let at = self.sel.head().min(rope.len_chars());
        let line = rope.char_to_line(at);
        let head = rope.line_to_char(line);
        let text: String = rope.slice(head..at).to_string();
        text.chars()
            .rev()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect()
    }

    /// 這會兒該不該畫那張單子——光標還在問的地方纔算。
    pub fn offers_here(&self) -> Option<(&[crate::lsp::Offer], Option<usize>)> {
        let offering = self.offering.as_ref()?;
        (offering.stands_here(self)).then_some((offering.items.as_slice(), offering.chosen))
    }

    /// **Choose the next one (`forward`) or the one before, and write it in**,
    /// as helix's menu does on `Tab`, `C-n` and `Down`: the text shows the
    /// choice while the list stays open, and typing on keeps it. **The ends
    /// meet**: a list of a dozen is quicker walked round than back, and there
    /// is no silent 「that was the last one」. Whether it answered.
    pub(super) fn choose_offer(&mut self, forward: bool) -> bool {
        let here = (self.current_buffer().id(), self.sel.head());
        let Some(offering) = self.offering.as_ref() else {
            return false;
        };
        if (offering.buffer, offering.at) != here || offering.items.is_empty() {
            return false;
        }
        let last = offering.items.len() - 1;
        let index = match (forward, offering.chosen) {
            (true, None) => 0,
            (false, None) => last,
            (true, Some(at)) if at == last => 0,
            (true, Some(at)) => at + 1,
            (false, Some(0)) => last,
            (false, Some(at)) => at - 1,
        };
        let item = offering.items[index].clone();
        let before = offering.prefill.clone();
        // The last choice goes first, so the spans the list was worked out
        // against are the text they were worked out on.
        if let Some(prefill) = &before {
            if !self.put_back(prefill) {
                return false;
            }
        }
        let asked_at = self.sel.head();
        let (start, end) = self.offer_span(&item);
        let rope = self.current_buffer().rope();
        let original: String = rope.slice(start..end).to_string();
        let typed: String = rope.slice(start..asked_at.max(start)).to_string();
        if !self.overwrite(start, end, &item.insert) {
            return false;
        }
        let caret = start + item.insert.chars().count();
        self.set_cursor(caret);
        self.rerecord(&typed, &item.insert);
        if let Some(offering) = self.offering.as_mut() {
            offering.at = caret;
            offering.chosen = Some(index);
            offering.prefill = Some(crate::editor::Prefill {
                start,
                end: caret,
                asked_at,
                original,
            });
        }
        true
    }

    /// **Take the written choice back out**: what it replaced goes back, and
    /// the caret to where the list was asked for.
    fn put_back(&mut self, prefill: &crate::editor::Prefill) -> bool {
        let written: String = {
            let rope = self.current_buffer().rope();
            let end = prefill.end.min(rope.len_chars());
            rope.slice(prefill.start.min(end)..end).to_string()
        };
        if !self.overwrite(prefill.start, prefill.end, &prefill.original) {
            return false;
        }
        let typed: String = prefill
            .original
            .chars()
            .take(prefill.asked_at.saturating_sub(prefill.start))
            .collect();
        self.rerecord(&written, &typed);
        self.set_cursor(prefill.asked_at);
        if let Some(offering) = self.offering.as_mut() {
            offering.at = prefill.asked_at;
            offering.chosen = None;
            offering.prefill = None;
        }
        true
    }

    /// **`C-c` / `C-e`**: the choice written in comes back out, what was typed
    /// stands again, and the list closes. Insert mode stays.
    pub(super) fn cancel_offer(&mut self) {
        if let Some(prefill) = self.offering.as_ref().and_then(|o| o.prefill.clone()) {
            self.put_back(&prefill);
        }
        self.offering = None;
    }

    /// `.` replays what the writer meant, which is the word chosen and not the
    /// letters typed before it. **Only when the recording actually ends with
    /// what is being taken back**: Insert may have opened on top of letters
    /// that were never recorded.
    pub(super) fn rerecord(&mut self, taking: &str, giving: &str) {
        if self.insert_recording.ends_with(taking) {
            let keep = self.insert_recording.len() - taking.len();
            self.insert_recording.truncate(keep);
            self.insert_recording.push_str(giving);
        }
        self.rerecord_keys(taking, giving);
    }

    /// **`.` plays keys, so the keys say the choice too**, under both
    /// keymaps: nvim's `quix C-n C-n Esc` then `.` writes the word chosen
    /// (`:h i_CTRL-N`), and helix's `.` applies the completion it recorded
    /// (`InsertEvent::CompletionApply`) instead of opening the menu again.
    /// The key that walked the list goes, the letters it replaced come out
    /// of the keys, and the choice goes in as it is written
    /// ([`Self::literal_keys`]). Letters typed before this change are
    /// taken back with Backspace, as vim's redo does. Replayed, the list
    /// is never asked again, so what it offers then, nearer words first
    /// at another place, does not matter.
    fn rerecord_keys(&mut self, taking: &str, giving: &str) {
        if self.repeating_edit || self.expanding_alias {
            return;
        }
        self.drop_the_list_key(None);
        let same = taking
            .chars()
            .zip(giving.chars())
            .take_while(|(a, b)| a == b)
            .count();
        let gone: Vec<char> = taking.chars().skip(same).collect();
        // Walk back over the keys that typed `gone`, typed or as written.
        let mut cut = self.edit_keys.len();
        let mut matched = 0;
        for &c in gone.iter().rev() {
            let want = match c {
                '\n' => Key::Enter,
                '\t' => Key::Tab,
                c => Key::Char(c),
            };
            if cut == 0 || self.edit_keys[cut - 1] != want {
                break;
            }
            cut -= 1;
            if cut > 0 && self.edit_keys[cut - 1] == Key::Ctrl('v') {
                cut -= 1;
            }
            matched += 1;
        }
        match matched == gone.len() {
            true => self.edit_keys.truncate(cut),
            false => self
                .edit_keys
                .extend(std::iter::repeat_n(Key::Backspace, gone.len())),
        }
        let new: String = giving.chars().skip(same).collect();
        self.edit_keys.extend(Self::literal_keys(&new));
    }

    /// **A key the completion list took is not one `.` plays**: what it did
    /// is in the keys as text ([`Self::rerecord_keys`]), and played on its
    /// own it would be vim's `C-y` (the character above) or open a list,
    /// which helix's `.` never asks for again. Only the last key, and only
    /// one that walks or answers a list; `Some(key)` asks for that key alone.
    pub(super) fn drop_the_list_key(&mut self, only: Option<Key>) {
        if self.repeating_edit || self.expanding_alias {
            return;
        }
        let n = self.edit_keys.len();
        let Some(&last) = self.edit_keys.last() else {
            return;
        };
        let written = n >= 2 && self.edit_keys[n - 2] == Key::Ctrl('v');
        let lists = matches!(
            last,
            Key::Ctrl('n' | 'p' | 'x' | 'y' | 'e' | 'c')
                | Key::Tab
                | Key::BackTab
                | Key::Up
                | Key::Down
        );
        if lists && !written && only.is_none_or(|key| key == last) {
            self.edit_keys.pop();
        }
    }

    /// **替換多少是服務器說的**，不是這一頭猜的：`self.co` 補成 `count` 要
    /// 蓋掉 `co` 那兩個字符，而哪兩個字符算「已經打出來的那個詞」，只有認得這門
    /// 語言的那一頭知道（見 [`crate::lsp::Offer::replacing`]）。
    pub(super) fn offer_span(&self, item: &crate::lsp::Offer) -> (usize, usize) {
        let rope = self.current_buffer().rope();
        let long = rope.len_chars();
        let line = rope.char_to_line(self.sel.head().min(long));
        let head = rope.line_to_char(line);
        // **行末那個換行符不算這一行的字**。`Rope::line` 把它一起
        // 交出來，而 [`char_column`] 對「超出行尾」的答覆是「行尾」——兩件事湊在
        // 一起，一個數過了頭的 `end` 就指到**下一行的頭上**，`overwrite` 於是把
        // 換行符吃掉，兩行併成一行。服務器照着一份舊的文本數出界，是天天發生的事。
        let text = crate::motion::line_text(rope, line);
        let (start, end) = match item.replacing {
            // Warning: 服務器說的是 **UTF-16 碼元**，這一頭數字符。
            //
            // **說的是哪一行也要對得上**：這一頭只蓋得了光標所在的那一行，而服務
            // 器給的範圍可能在別處（多行的編輯，或者照着一份舊文本算出來的）。對
            // 不上就當作「没給範圍」——什麼都不蓋，只在光標處插入。
            Some(span) if span.line == line => (
                head + crate::problem::char_column(&text, span.from),
                head + crate::problem::char_column(&text, span.to),
            ),
            // **No range: the word before the caret is replaced**: pylsp sends
            // `insertText` alone, and `pri` + Tab must give `print`, not
            // `priprint`. helix replaces from the start of the word there.
            None => (
                self.sel.head() - self.word_before_the_cursor().chars().count(),
                self.sel.head(),
            ),
            // A range on another line was worked out on other text: insert only.
            Some(_) => (self.sel.head(), self.sel.head()),
        };
        let end = end.max(start).min(long);
        (start.min(end), end)
    }

    /// 忘掉一個檔的話——服務器死了，它說過的就不再算數。
    pub fn forget_problems(&mut self, path: &std::path::Path) {
        self.problems.forget(path);
    }

    /// 全部的話，按檔名、行、列排好，給 `:diagnostics-all` 那張單子。
    pub fn problems_listed(&self) -> Vec<(&std::path::Path, &crate::problem::Problem)> {
        self.problems
            .files()
            .into_iter()
            .flat_map(|(path, _)| self.problems.of(path).iter().map(move |said| (path, said)))
            .collect()
    }

    /// Take a pending `:shot`, if one is waiting for a frame.
    pub fn take_screenshot_request(&mut self) -> Option<ShotJob> {
        self.screenshot_request.take()
    }

    /// Take a pending `:theme`, if one is waiting for the front end.
    ///
    /// `None` in either half means「別動這一半」: `:theme dark` names no theme
    /// and `:theme moxiang` names no mood, and a bare `:theme` names neither,
    /// which is how it comes to be the way to *ask*.
    #[allow(clippy::type_complexity)]
    /// **這一幀要不要先畫成別的樣子**。前端每幀取一次。
    pub fn take_trial(&mut self) -> Option<crate::editor::Trial> {
        self.trial.take()
    }

    pub fn take_theme_request(&mut self) -> Option<(Option<String>, Option<crate::command::Mood>)> {
        self.theme_request.take()
    }

    /// Whether the theme and fill requests standing came from a replayed
    /// session, to be answered quietly; asked once, before taking them.
    pub fn take_theme_replayed(&mut self) -> bool {
        std::mem::take(&mut self.theme_replayed)
    }

    /// Take a pending `:theme-fill` — `Some(None)` is 「the other one」.
    pub fn take_fill_request(&mut self) -> Option<crate::command::Switch> {
        self.fill_request.take()
    }

    /// Take a pending `:yume-annotation` request, if one is waiting for the
    /// IME: `Some(None)` asks, `Some(Some(word))` is `off`, `next` or a mode.
    pub fn take_annotation_request(&mut self) -> Option<Option<String>> {
        self.annotation_request.take()
    }

    /// **What the mouse wheel does**: the page moves `amount` steps onward
    /// (or `back`) the way the text is read, and the cursor stays where it
    /// is, pushed in only as far as scrolloff when the page would leave it
    /// behind — helix's wheel (`ui/editor.rs` calls `commands::scroll`
    /// without `sync_cursor`) and vim's `<ScrollWheelDown>`, which are
    /// `C-e` and `C-y` by another name (`Self::scroll_the_page`). A step
    /// is a screen row set horizontally, a 縱 set vertically
    /// (`Self::scroll_the_zongs`), so the wheel turns a 縱書 page sideways.
    ///
    /// Reading on with the wheel is reading, not moving: the place being
    /// written stays put until the page would carry it off, and a click
    /// puts the cursor where the eye has got to.
    ///
    /// Two cases move the cursor instead. A table that takes the whole
    /// window is drawn around its cursor and keeps no page of its own, so
    /// there the wheel walks its rows; and before the first frame there is
    /// no page to move, so the cursor walks the steps the page would have.
    pub fn scroll(&mut self, amount: usize, back: bool) {
        let vertical = self.layout() == Layout::Vertical;
        // **A flick does not leave 全窗表格 either** — it is a window onto one
        // table, and the wheel is a movement like any other (see
        // [`Self::hold_the_pane`], which cannot see this one: scrolling comes
        // in as a mouse event rather than as a key).
        let held = self
            .table
            .as_ref()
            .is_some_and(|view| view.takes_the_pane())
            .then(|| self.table_row_span())
            .flatten();
        if held.is_none() {
            let scrolled = match vertical {
                true => self.scroll_the_zongs(!back, amount),
                false => {
                    self.page_rows().is_some() && {
                        self.scroll_the_page(!back, amount);
                        true
                    }
                }
            };
            if scrolled {
                return;
            }
        }
        for _ in 0..amount.max(1) {
            let before = self.sel.head();
            if vertical {
                self.move_zong_from(!back, true);
            } else {
                self.move_vertical(back);
            }
            if let Some((first, last)) = held {
                if !(first..=last).contains(&self.cursor_line()) {
                    self.sel.set_head(before);
                    break;
                }
            }
            if self.sel.head() == before {
                break;
            }
        }
    }
}

/// **What a place in the text has to say** ([`Editor::what_is_at`]), with
/// the characters of the word it is said of.
#[derive(Debug)]
pub enum Pointed<'a> {
    /// Writing: the 百科 entry the word names.
    Entry {
        over: std::ops::Range<usize>,
        view: super::WikiView<'a>,
    },
    /// Code: where a language server is to be asked what this is — the
    /// file, the line and the UTF-16 column.
    Code {
        over: std::ops::Range<usize>,
        path: std::path::PathBuf,
        line: usize,
        utf16: usize,
    },
}

/// **How a window without the keys was last drawn**, for the wheel to
/// scroll it where it stands ([`Editor::scroll_window`]): the columns its
/// text is folded to, the span of text its last frame showed (`None`
/// before one), and the rows it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrawnWindow {
    pub width: usize,
    pub span: Option<(usize, usize)>,
    pub rows: usize,
}

/// A shipped keymap's own lines, its keys in the internal spelling.
fn preset_lines(keymap: yumete_cjk::KeyPreset) -> HashMap<String, Vec<String>> {
    keymap
        .table()
        .iter()
        .map(|(k, v)| (yumete_cjk::actions::written(k), vec![v.to_string()]))
        .collect()
}

fn keymap_index(keymap: yumete_cjk::KeyPreset) -> usize {
    match keymap {
        yumete_cjk::KeyPreset::Vim => 1,
        _ => 0,
    }
}
