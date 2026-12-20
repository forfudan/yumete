//! Pairs, and moving the cursor (#296).
//!
//! Helix's `m`: jump to the matching bracket, select the pair, add or drop or
//! change what surrounds a selection. The cursor moves live here too — the
//! goal column, the 縱書 axis, and the clamp that keeps a caret on a character
//! boundary — because every one of them is asked for by a `m`/`w`/`h` key.

use super::*;

/// **What is being stepped clear of a table's dead zones** — a caret, or the
/// far edge of a selection.
///
/// A dead zone is a run of file characters that owns no column on the page:
/// a turned table's surplus alignment spaces, and the one space either side of
/// a `|` wall, which is drawn as part of the single `┆`.
///
/// The two need opposite treatment and both are right:
///
/// * A **caret** must come out of every one of them, onward with the travel.
///   A key that moves the caret somewhere invisible is a key that did nothing
///   — what is not drawn is stepped straight over.
/// * A selection's **edge** may rest in the space beside a wall. It is drawn
///   exactly where the last visible character is, so moving it changes
///   nothing on the page and everything about what `d` takes: pushed onward
///   it paints the wall as selected and makes `w` then `d` answer
///   「分隔符删不掉」 for a word that holds no wall; pulled back it sticks,
///   and `w` stops advancing at the end of a cell.
///
/// The wall itself is in neither list. It owns its column, so **every** key
/// stands on it — which is why this enum is about the spaces rather than
/// about the wall.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stepping {
    Caret,
    Edge,
}

impl Editor {
    // ---- Match mode (Helix `m`) -------------------------------------------

    /// **光標底下那個括號的另一半在哪**，字符下標。
    ///
    /// 光標不在括號上、或者那一半不存在（括號没配對）就是 `None`。
    ///
    /// Warning: **一幀問一次，所以它不許把緩衝攤開。** 走的是 `mm` 那兩支
    /// （`find_forward`/`find_backward`），一個 `String`、一個 `Vec` 都不造。
    ///
    /// 最壞的那一檔是「光標停在一個**配不上**的括號上」——那時要從光標一路掃到
    /// 檔尾。量過（release，四十萬字一行，跑三趟）：**1.3–2.3 ms**（逐格
    /// `rope.char(i)` 是 22.8 ms，所以走迭代器，理由寫在 `find_forward` 那裏）。配得上的時候掃到那一半就停，正常稿子上
    /// 是幾微秒。所以不設上限：那一檔要湊齊「一行四十萬字」加「光標正停在一個配
    /// 不上的括號上」纔碰得到，而它已經比畫一幀便宜。
    ///
    /// Warning: **引號不算一對**（`closing_of`/`opening_of` 跳過 `open == close`）。
    /// `"` 的兩半長得一樣，站在一個上面說不出另一半在左還是在右——helix 那一支
    /// 走語法樹，也只認括號。
    pub fn matching_bracket(&self) -> Option<usize> {
        let rope = self.current_buffer().rope();
        let here = self.sel.head();
        if here >= rope.len_chars() {
            return None;
        }
        let c = rope.char(here);
        let half = match closing_of(c) {
            Some(close) => find_forward(rope, here, c, close),
            None => find_backward(rope, here, opening_of(c)?, c),
        }?;
        // **全窗裏配對也不出這一格.** The other half of a pair in another cell
        // is not a pair the reader can act on here, and saying so is better
        // than jumping out of the record they are reading.
        match self.cell_the_caret_is_in() {
            Some((first, last)) if !(first..=last).contains(&half) => None,
            _ => Some(half),
        }
    }

    /// Link to the bracket matching the one under the cursor (`mm`).
    ///
    /// **跳的那一格和畫成金的那一格是同一個答案**：兩支寫兩遍就意味
    /// 着頁面指着一格而 `mm` 跳到另一格。
    pub(super) fn goto_matching_bracket(&mut self) {
        // Under the vim keymap `%` (which arrives here) looks along the line
        // when the cursor is not on a bracket; helix's `mm` does not move.
        if self.as_vim() && self.matching_bracket().is_none() {
            if let Some((_, other)) = self.vim_percent_target() {
                self.remember_jump();
                self.move_head(other);
                return;
            }
        }
        match self.matching_bracket() {
            // vim's `%` is a jump (`:h jump-motions`), on a bracket as off
            // one; helix's `mm` leaves the jump list alone.
            Some(pos) => {
                if self.as_vim() {
                    self.remember_jump();
                }
                self.move_head(pos)
            }
            // **A key that does nothing says why**: the arm that confines a
            // pair to its cell holds that 「saying so is better than jumping
            // out of the record」, so the `None` is said, not dropped.
            None if self.cell_the_caret_is_in().is_some() => {
                self.status = say!("table.no-pair-in-this-cell")
            }
            None => {}
        }
    }

    /// **vim's `{count}%`** (`:h N%`): the line `count` percent
    /// of the way down, worked out as vim's `nv_percent` does,
    /// `(count × lines + 99) / 100`, and landed on as `{line}G` lands (the
    /// same `beginline`). A count over 100 does nothing, as in vim.
    pub(super) fn percent_line(&self, count: usize) -> Option<usize> {
        if count == 0 || count > 100 {
            return None;
        }
        let lines = motion::last_line(self.current_buffer().rope()) + 1;
        Some(((count * lines).div_ceil(100)).clamp(1, lines))
    }

    pub(super) fn goto_percent(&mut self, count: usize, cx: super::normal::Cx) {
        let Some(line) = self.percent_line(count) else {
            return;
        };
        self.acting(true, |e| {
            e.cmd_goto_line(super::normal::Cx {
                count: line,
                operator_count: Some(line),
                ..cx
            })
        });
    }

    /// **vim's `%`** (`:h %`): the bracket under the cursor, or
    /// else the first one after it on the line, and that bracket's other
    /// half, as `(bracket, other half)`.
    pub(super) fn vim_percent_target(&mut self) -> Option<(usize, usize)> {
        let here = self.sel.head();
        let found = {
            let rope = self.current_buffer().rope();
            let line_end = motion::line_last(rope, here);
            (here..=line_end.max(here)).find(|&at| {
                at < rope.len_chars()
                    && (closing_of(rope.char(at)).is_some() || opening_of(rope.char(at)).is_some())
            })?
        };
        let saved = self.sel.clone();
        self.sel.set_anchor(found);
        self.sel.set_head(found);
        let other = self.matching_bracket();
        self.sel = saved;
        other.map(|other| (found, other))
    }

    /// The count a pair command was typed with — `2mi(`, `2md(` — or 1.
    pub(super) fn pair_count(&self) -> usize {
        self.operator_count.unwrap_or(1).max(1)
    }

    pub(super) fn select_pair(&mut self, c: char, around: bool, count: usize) {
        // **`w` 是一個對象，不是一對括號**。helix 的 `mi w`/`ma w` 是這麽寫的，
        // 而 vim 的 `ciw` `diw` `daw` 走的是同一扇門——`i`/`a` 那兩個動作播的就是
        // `mi%`/`ma%`（`keymap.rs` 的 `object`）。只認括號的話，vim 手指最熟的那一組
        // 按下去**什麽也不發生**：`ciw` 剪掉光標底下那一個字就進了插入，比不動還糟。
        // **An object is a motion** (B1). What stays here is
        // what only the editor can do: name the pair the key stands for, and
        // say the sentence when there is nothing to take.
        let what = match c {
            'w' => motion::Object::Word { big: false },
            'W' => motion::Object::Word { big: true },
            // helix has this one too (`mi p`, `select_textobject`), and in a
            // manuscript it is the handier of the two: a 段 is the unit a
            // writer moves around, a word is the unit they fix.
            'p' => motion::Object::Paragraph,
            // `mi s`/`ma s`：光標所在的那一句。
            's' => motion::Object::Sentence,
            // `mi u`/`ma u`: 短句, up to any punctuation.
            'u' => motion::Object::Clause,
            // **`m` is the nearest pair, `k` the Markdown marks**: helix uses
            // `m` for the nearest matching pair only, so the marks are `k`,
            // mar(k)up.
            'm' => motion::Object::NearestPair,
            'k' => motion::Object::Markup,
            // **`mi f`/`mi t`：光標所在的那個函數/類**（helix 的
            // `mi f`/`mi t`）。語法樹那一邊的事，所以不走 `Object`——它是
            // 純文本的一支，而這個要問那棵樹。整份是代碼的檔才有，`ma` 和 `mi`
            // 在這裏是同一段：一個定義没有「連着外面那層」可言。
            //
            // Warning: **類是 `t` 不是 `c`**：helix 的 `c` 是**註釋**、`t` 纔是類
            // （`select_textobject`：`'t' => "class"`、`'c' => "comment"`）。
            // 照抄參考實現，不照記憶。
            'f' | 't' => return self.select_definition(c == 'f'),
            // **`mi a` 參數、`mi c` 註釋**（helix 的同兩個字母）。用的
            // 是我們自己寫的那份查詢（`code::Language::objects`），不是 helix 的
            // `textobjects.scm`——授權的事見那裏。
            // **`mi l`/`ma l`: the table cell the caret is in** (`l`, cel(l), so
            // that `c` is the comment only, as in helix). After typing,
            // 「replace this whole cell」 is the commonest edit in a table.
            //
            // `ma l` and `mi l` are the same span: a cell has no 「outer
            // layer」, as `mi f`/`mi t` have none. The walls are not the cell's.
            'l' if self.cell_here().is_some() => return self.select_the_cell(),
            // **`mi g`/`ma g`: the change around the caret** (helix's `g`) — the whole lines the change bar marks.
            'g' => return self.select_the_change(),
            // In a code file, and in the code fence the caret is in.
            'a' if self.writes_code() || self.in_a_code_fence() => {
                return self.select_object(crate::code::Object::Parameter)
            }
            'c' if self.writes_code() || self.in_a_code_fence() => {
                return self.select_object(crate::code::Object::Comment)
            }
            // **`mi T` a test, `mi e` an entry, `mi x` an HTML element**
            // (helix's `T` `e` `x`), from our own queries.
            'T' if self.writes_code() || self.in_a_code_fence() => {
                return self.select_object(crate::code::Object::Test)
            }
            'e' if self.writes_code() || self.in_a_code_fence() => {
                return self.select_object(crate::code::Object::Entry)
            }
            'x' if self.writes_code() || self.in_a_code_fence() => {
                return self.select_object(crate::code::Object::Element)
            }
            c => match pair_of(c) {
                Some((open, close)) => motion::Object::Pair { open, close },
                // **Any character that is not a letter or a digit acts as a
                // pair** (helix's `select_textobject`): `mi$` in
                // `$x$`, `mi*` in `*斜*`. A letter is the name of an object,
                // so one that names none is still nothing.
                None if !c.is_alphanumeric() => motion::Object::Pair { open: c, close: c },
                None => {
                    self.object_missed = true;
                    return;
                }
            },
        };
        if what == motion::Object::Paragraph && self.extend && self.as_vim() {
            return self.vim_visual_paragraph(around, count);
        }
        // `V` is a line, not a word: the selection a word takes is charwise
        // (vim's `current_word`).
        if matches!(what, motion::Object::Word { .. }) && self.extend && self.as_vim() {
            self.vim_lines = false;
            if self.sel.anchor() != self.sel.head() {
                return self.vim_visual_words(what, around, count);
            }
        }
        let span = self.run_motion(motion::Motion::Object {
            what,
            around,
            count,
        });
        if span == motion::Span::Missed {
            self.status = match what {
                motion::Object::Word { .. } => say!("edit.no-word-here"),
                motion::Object::Pair { open, close } => say!("edit.no-pair-around", open, close),
                motion::Object::NearestPair => say!("edit.no-pair-to-delete"),
                // 一段永遠在：光標停在空行上，那一段就是那幾個空行。
                motion::Object::Paragraph => say!("edit.no-word-here"),
                motion::Object::Markup => say!("edit.no-markup-here"),
                // 一句永遠在，除非這一行是空的。
                motion::Object::Sentence => say!("edit.no-word-here"),
                // Only punctuation between the two marks.
                motion::Object::Clause => say!("edit.no-word-here"),
            };
            self.object_missed = true;
            return;
        }
        self.take_object(span);
    }

    /// **vim's `ip` and `ap` in Visual mode** (`current_par`): over one
    /// line, the paragraph or the blank lines the cursor is in, `count` of
    /// them, made whole lines with the cursor at the last one's start. A
    /// selection over more lines than one, or `V` on the first line of what
    /// it would take (a lone blank line), grows instead by as many again
    /// from the cursor's end, the kind of Visual mode kept. A count that
    /// runs off the file fails, as a motion does.
    fn vim_visual_paragraph(&mut self, around: bool, count: usize) {
        let rope = self.current_buffer().rope().clone();
        let last = motion::last_line(&rope) as isize;
        let white = |line: isize| rope.line(line as usize).to_string().trim().is_empty();
        let line_of = |at: usize| rope.char_to_line(at.min(rope.len_chars())) as isize;
        let (visual, cursor) = (line_of(self.sel.anchor()), line_of(self.sel.head()));
        let count = count.max(1);
        let mut start = cursor;
        let mut grow = start != visual;
        if !grow {
            let Some((from, end)) = vim_paragraph_lines(&rope, cursor, around, count) else {
                return self.fail_the_motion();
            };
            start = from;
            grow = self.vim_lines && start == cursor;
            if !grow {
                if start != visual {
                    self.sel.set_anchor(rope.line_to_char(start as usize));
                }
                self.sel.set_head(rope.line_to_char(end as usize));
                self.vim_lines = true;
                return self.refresh_goal_column();
            }
        }
        let dir: isize = if start < visual { -1 } else { 1 };
        let edge = if dir < 0 { 0 } else { last };
        let mut failed = false;
        for _ in 0..count {
            if start == edge {
                failed = true;
                break;
            }
            let mut before: Option<bool> = None;
            for _ in 0..2 {
                start += dir;
                let blank = white(start);
                if before == Some(blank) {
                    start -= dir;
                    break;
                }
                while start != edge && white(start + dir) == blank {
                    start += dir;
                }
                if !around || start == edge {
                    break;
                }
                before = Some(blank);
            }
        }
        self.sel.set_head(rope.line_to_char(start as usize));
        self.refresh_goal_column();
        if failed {
            self.fail_the_motion();
        }
    }

    /// **vim's `iw` and `aw` on a Visual selection of more than one
    /// character** (`current_word`): it grows from the cursor's end by
    /// `count` more, away from the anchor. Each step past the cursor takes
    /// the word or the run of blanks there (`iw`), or that and the next one
    /// when they are a word and blanks (`aw`: a word and the blanks after
    /// it, or blanks and the word after them). A line's break is stepped
    /// over, and a step off the file fails, as a motion does.
    fn vim_visual_words(&mut self, what: motion::Object, around: bool, count: usize) {
        let back = self.sel.head() < self.sel.anchor();
        let was = self.sel.clone();
        let rope = self.current_buffer().rope().clone();
        let len = rope.len_chars();
        let blank = |at: usize| matches!(rope.get_char(at), Some(' ' | '\t' | '\u{3000}'));
        let breaks = |at: usize| matches!(rope.get_char(at), Some('\n') | None);
        // One unit, `iw`'s, at `at`: its first and last character.
        let unit = |ed: &mut Self, at: usize| -> Option<(usize, usize)> {
            ed.sel = crate::selection::Selections::one(crate::selection::Range::at(at));
            let span = ed.run_motion(motion::Motion::Object {
                what,
                around: false,
                count: 1,
            });
            match span {
                motion::Span::Over { anchor, head } => Some((anchor.min(head), anchor.max(head))),
                _ => None,
            }
        };
        let mut at = was.head();
        let mut failed = false;
        for _ in 0..count.max(1) {
            // The character after the cursor's (before it, going back), over
            // the break of a line that has text.
            let probe = match back {
                false => {
                    let next = motion::next_grapheme(&rope, at);
                    match next < len && breaks(next) && next > 0 && !breaks(next - 1) {
                        true => next + 1,
                        false => next,
                    }
                }
                true => match at.checked_sub(1) {
                    Some(prev) if breaks(prev) && prev > 0 && !breaks(prev - 1) => prev - 1,
                    Some(_) => motion::prev_grapheme(&rope, at),
                    None => usize::MAX,
                },
            };
            if probe >= len {
                failed = true;
                break;
            }
            // An empty line is blanks up to the next word: `iw` stops at that
            // word's first character, `aw` takes the word too.
            if !back && breaks(probe) {
                if probe + 1 >= len {
                    failed = true;
                    break;
                }
                at = match around {
                    false => probe + 1,
                    true => unit(self, probe + 1).map_or(probe + 1, |(_, last)| last),
                };
                continue;
            }
            let Some((first, last)) = unit(self, probe) else {
                failed = true;
                break;
            };
            let on_blank = blank(probe);
            at = match back {
                false => last,
                true => first,
            };
            if around {
                // The second unit of `aw`: blanks after a word, a word after blanks.
                let next = match back {
                    false => (last + 1 < len).then(|| motion::next_grapheme(&rope, last)),
                    true => first.checked_sub(1),
                };
                if let Some(next) = next.filter(|&n| !breaks(n) && blank(n) != on_blank) {
                    if let Some((first, last)) = unit(self, next) {
                        at = match back {
                            false => last,
                            true => first,
                        };
                    }
                }
            }
        }
        self.sel = was;
        self.sel.set_head(at);
        self.refresh_goal_column();
        if failed {
            self.fail_the_motion();
        }
    }

    /// **Take both ends exactly as the object named them** (B1).
    ///
    /// The third reading of a span, and the narrowest: an object knows what it
    /// is taking, so neither end is negotiable — no extend, and no clamping to
    /// what the page draws. Warning: Objects have never respected extend mode; that
    /// is preserved here rather than decided, because 「`mi(` while extending」
    /// is a question nobody has asked yet.
    pub(super) fn take_object(&mut self, span: motion::Span) {
        if let motion::Span::Over { anchor, head } = span {
            self.sel.set_anchor(anchor);
            self.sel.set_head(head.max(anchor));
        }
    }

    /// **選中光標所在的那個函數/類**（`mi f`/`mi t`）。
    ///
    /// 取**最裏面**那一個：巢狀的函數、`impl` 裏的方法，光標站在哪一層就取哪一層
    /// ——和 `mi(` 在同族括號之間挑的規矩一樣。
    /// **`mi l`／`ma l`: the cell the caret is in**.
    ///
    /// 空格子選得中它那一個位置——`row_cells` 把空格子報在一個偏移上，選區收
    /// 在那裏，接着按 `c` 就在那一格裏打字。
    fn select_the_cell(&mut self) {
        // 到不了：那一條 match 臂已經問過 `cell_here()` 了。
        let Some((from, to)) = self.cell_here() else {
            self.status = say!("table.not-in-a-table");
            return;
        };
        let head = motion::prev_grapheme(self.current_buffer().rope(), to).max(from);
        self.sel.set_anchor(from);
        self.sel.set_head(head);
        self.extend = false;
        self.refresh_goal_column();
    }

    /// **The change the caret's line is in**, whole lines (`mi g`/`ma g`).
    ///
    /// helix's `textobject_change`: inside and around are the same, a line not
    /// in any change leaves the selection where it was, and a file git does not
    /// track says so. A cut — lines removed, nothing in their place — is a
    /// place rather than a stretch, so the caret goes to it.
    ///
    /// Warning: **The changes are only worked out while the change bar is on**
    /// (`refresh_vcs` returns at once otherwise). With it off this asks git
    /// once and throws the answer away again, as `set_diff_gutter(false)`
    /// does — an answer nobody is looking at only goes stale.
    fn select_the_change(&mut self) {
        let id = self.current_buffer().id();
        let gutter = self.diff_gutter;
        self.diff_gutter = true;
        self.refresh_vcs(!gutter);
        let tracked = self.vcs.contains_key(&id);
        let found = self
            .change_here()
            .map(|run| (run.at.start, run.at.end, run.how.is_cut()));
        if !gutter {
            self.diff_gutter = false;
            self.vcs.remove(&id);
            self.vcs_asked.remove(&id);
        }
        if !tracked {
            self.status = say!("edit.no-diff-here");
            self.object_missed = true;
            return;
        }
        let Some((start, end, cut)) = found else {
            self.status = say!("change.none-here");
            self.object_missed = true;
            return;
        };
        let rope = self.current_buffer().rope();
        let from = rope.line_to_char(start.min(rope.len_lines()));
        let to = rope.line_to_char(end.min(rope.len_lines()));
        self.sel.set_anchor(from);
        self.sel.set_head(match cut || to <= from {
            true => from,
            false => to - 1,
        });
        self.extend = false;
        self.refresh_goal_column();
    }

    fn select_definition(&mut self, function: bool) {
        let want = match function {
            true => crate::code::Define::Function,
            false => crate::code::Define::Class,
        };
        let here = self.sel.head();
        let found = self
            .definitions_here()
            .into_iter()
            .filter(|&(from, to, kind)| kind == want && (from..to).contains(&here))
            .max_by_key(|&(from, _, _)| from);
        let Some((from, to, _)) = found else {
            self.status = say!("code.no-definition-here");
            return;
        };
        let head = motion::prev_grapheme(self.current_buffer().rope(), to).max(from);
        self.sel.set_anchor(from);
        self.sel.set_head(head);
        self.extend = false;
        self.clamp_cursor();
        self.refresh_goal_column();
    }

    /// **選中光標所在的那個參數/註釋**（`mi a`/`mi c`）。
    ///
    /// 取最裏面那一個，同 `mi f`：巢狀的閉包參數、文檔註釋裏套的註釋，站在哪一層
    /// 取哪一層。
    fn select_object(&mut self, want: crate::code::Object) {
        let here = self.sel.head();
        let found = self
            .objects_here(want)
            .into_iter()
            .filter(|&(from, to)| (from..to).contains(&here))
            .max_by_key(|&(from, _)| from);
        let Some((from, to)) = found else {
            self.status = match want {
                crate::code::Object::Parameter => say!("code.no-parameter-here"),
                crate::code::Object::Comment => say!("code.no-comment-here"),
                crate::code::Object::Test => say!("code.no-test-here"),
                crate::code::Object::Entry => say!("code.no-entry-here"),
                crate::code::Object::Element => say!("code.no-element-here"),
            };
            return;
        };
        let head = motion::prev_grapheme(self.current_buffer().rope(), to).max(from);
        self.sel.set_anchor(from);
        self.sel.set_head(head);
        self.extend = false;
        self.clamp_cursor();
        self.refresh_goal_column();
    }

    /// **跳到下一段/上一段註釋**（`]c`/`[c`，helix 的
    /// `goto_next_comment`）。到頭繞回去，同 `]g`。
    pub(super) fn go_to_object_nearby(
        &mut self,
        forward: bool,
        want: crate::code::Object,
        count: usize,
    ) {
        let spans = self.objects_here(want);
        if spans.is_empty() {
            self.status = match want {
                crate::code::Object::Parameter => say!("code.no-parameter-here"),
                crate::code::Object::Comment => say!("code.no-comments"),
                crate::code::Object::Test => say!("code.no-test-here"),
                crate::code::Object::Entry => say!("code.no-entry-here"),
                crate::code::Object::Element => say!("code.no-element-here"),
            };
            return;
        }
        self.go_to_span_nearby(&spans, forward, count);
    }

    /// **The next or previous of these spans, selected** (helix's
    /// `goto_ts_object_impl`): the `count`-th one past the
    /// cursor, facing the way it was reached; in select mode the selection
    /// grows to it. Past the last it goes round to the first, as `]g` does.
    fn go_to_span_nearby(&mut self, spans: &[(usize, usize)], forward: bool, count: usize) {
        // From where the selection starts, so a selected object is stepped
        // past in either direction.
        let mut here = self.sel.anchor().min(self.sel.head());
        let mut to = spans[0];
        for _ in 0..count.max(1) {
            to = match forward {
                true => spans
                    .iter()
                    .copied()
                    .find(|&(s, _)| s > here)
                    .unwrap_or(spans[0]),
                false => spans
                    .iter()
                    .copied()
                    .rfind(|&(s, _)| s < here)
                    .unwrap_or(spans[spans.len() - 1]),
            };
            here = to.0;
        }
        self.remember_jump();
        let mut range = self.from_drawn(to.0, to.1.max(to.0 + 1));
        if !forward {
            std::mem::swap(&mut range.anchor, &mut range.head);
        }
        match self.extend {
            true => self.sel.set_head(range.head),
            false => {
                self.sel.set_anchor(range.anchor);
                self.sel.set_head(range.head);
            }
        }
        self.clamp_cursor();
        self.refresh_goal_column();
    }

    /// **跳到下一個/上一個診斷**（`]d`/`[d`，`]D`/`[D` 是第一個/最後一個，
    /// 照 helix 的 `keymap/default.rs`）。
    ///
    /// 只看**這一份**的診斷：`空格 d` 那張單子是整個項目的，而這一對是「在這一頁
    /// 上走」，同 `]g`、`]f`。
    pub(super) fn go_to_problem(&mut self, forward: bool, edge: bool) {
        let Some(path) = self
            .current_buffer()
            .path()
            .map(std::path::Path::to_path_buf)
        else {
            self.status = say!("code.no-problems");
            return;
        };
        let mut lines: Vec<usize> = self
            .problems_listed()
            .into_iter()
            .filter(|(at, _)| *at == path)
            .map(|(_, said)| said.line)
            .collect();
        lines.sort_unstable();
        lines.dedup();
        if lines.is_empty() {
            self.status = say!("code.no-problems");
            return;
        }
        let here = self.cursor_line();
        let to = match (edge, forward) {
            (true, true) => lines[lines.len() - 1],
            (true, false) => lines[0],
            (false, true) => lines
                .iter()
                .copied()
                .find(|&l| l > here)
                .unwrap_or(lines[0]),
            (false, false) => lines
                .iter()
                .copied()
                .rfind(|&l| l < here)
                .unwrap_or(lines[lines.len() - 1]),
        };
        self.remember_jump();
        self.goto_line(to + 1);
    }

    /// **跳到屏幕的頂/中/底**（vim 的 `H`/`M`/`L`）。
    ///
    /// 屏幕畫了哪一段是前端每一幀交過來的（`set_page_span`，`gw` 也靠它），所以
    /// 這裏問的是**真畫出來的那一段**，不是「光標那一行加減半屏」。
    /// **Which line of the file the screen's top, middle or bottom is**,
    /// for `H`/`M`/`L` and for `dH`/`dL` alike.
    ///
    /// Warning: **One answer, two callers.** Two copies of this arithmetic for
    /// the key and the operator would drift apart with the first correction
    /// made to one of them.
    ///
    /// `nth` is vim's count: the nth row in from that edge, clamped to the
    /// page. `None` when no frame has been drawn yet — the off-screen path's
    /// first keystroke — so an operator misses rather than guessing.
    pub(super) fn screen_line(&self, which: char, nth: usize) -> Option<usize> {
        // Counted in the page's rows: a wrapped
        // paragraph is several, a closed fold's hidden lines none, so the
        // middle of the page is never a line the page does not show.
        let rows = self.page_rows()?;
        let step = nth.max(1) - 1;
        let at = match which {
            'H' => step.min(rows.len() - 1),
            'L' => (rows.len() - 1).saturating_sub(step),
            _ => (rows.len() - 1) / 2,
        };
        Some(rows[at].line)
    }

    /// **`H` `M` `L` and helix's `gt` `gc` `gb`**: [`Self::screen_line`]
    /// kept `scrolloff` rows in from the edges (measured), scrolloff as the
    /// window's height allows it, not the rows the file still fills.
    ///
    /// helix keeps them always, and its last row is the empty line after a
    /// closing newline, which it draws (`last_visual_line`): `gb` with that
    /// line on the page lands scrolloff rows above it, and where the page
    /// holds too few rows for both margins the lower one wins
    /// (`goto_window`). vim keeps none above when the page starts the file
    /// and none below when it ends it, and counts no row past the file's
    /// last line.
    fn screen_line_kept(&self, which: char, nth: usize) -> Option<usize> {
        let mut rows = self.page_rows()?;
        let vim = self.keymap_rules().vim_scrolling;
        let height = self.window_rows(rows.len());
        let step = nth.max(1) - 1;
        if !vim {
            if rows.len() < height {
                let more = self.with_page_measure(
                    self.wrap_width().unwrap_or(crate::wrap::NO_WRAP),
                    |rope, m| {
                        let last = rows[rows.len() - 1];
                        let open = rope.len_lines().saturating_sub(1);
                        let follows = last.ends_line
                            && last.line + 1 == open
                            && motion::last_line(rope) < open;
                        match follows {
                            true => crate::wrap::rows_from(
                                rope,
                                crate::wrap::Anchor {
                                    line: open,
                                    index_in_line: 0,
                                },
                                m,
                                1,
                            ),
                            false => Vec::new(),
                        }
                    },
                );
                rows.extend(more);
            }
            let last = rows.len() - 1;
            let so = self.scrolloff_seen.get().min(height.saturating_sub(1) / 2);
            let at = match which {
                'H' => so + step,
                'L' => last.saturating_sub(so + step),
                _ => last / 2,
            };
            return Some(rows[at.max(so).min(last.saturating_sub(so))].line);
        }
        let end = self.last_row_end();
        while rows.len() > 1 && rows.last().is_some_and(|r| r.start > end) {
            rows.pop();
        }
        let last = rows.len() - 1;
        let (above, below) = self.vim_margins(height);
        let above = if rows[0].start == 0 { 0 } else { above };
        let below = if rows[last].end >= end { 0 } else { below };
        let at = match which {
            'H' => step.max(above),
            'L' => last.saturating_sub(step).min(last.saturating_sub(below)),
            _ => last / 2,
        };
        let at = at
            .max(above)
            .min(last.saturating_sub(below).max(above))
            .min(last);
        Some(rows[at].line)
    }

    /// The rows the page last drew, from its top: `None` before a frame.
    pub(super) fn page_rows(&self) -> Option<Vec<crate::wrap::Row>> {
        let (from, to) = self.page_span;
        let len = self.current_buffer().rope().len_chars();
        if to <= from || from > len {
            return None;
        }
        let width = self.wrap_width().unwrap_or(crate::wrap::NO_WRAP);
        let (told, lines) = (self.page_top_row, self.page_lines);
        let rows = self.with_page_measure(width, |rope, m| {
            let starts_the_span = |top: &crate::wrap::Anchor| {
                crate::wrap::rows_from(rope, *top, m, 1)
                    .first()
                    .is_some_and(|row| row.start == from.min(len))
            };
            let top = told.filter(starts_the_span).unwrap_or_else(|| {
                crate::wrap::Anchor::from(crate::wrap::position(rope, from.min(len), m))
            });
            let end = to.min(len).max(from + 1);
            let mut rows = Vec::new();
            for row in crate::wrap::rows_from(rope, top, m, 4096) {
                // Filler after the page's last line starts where the span
                // ends; the page holds as much of it as its rows have room for.
                let past = match row.filler && row.start == end {
                    true => rows.len() >= lines,
                    false => row.start >= end,
                };
                if past && !rows.is_empty() {
                    break;
                }
                rows.push(row);
            }
            rows
        });
        (!rows.is_empty()).then_some(rows)
    }

    /// **The view scrolls `n` lines and the cursor stays, pushed in only as
    /// far as scrolloff** (helix's `scroll` and vim's `CTRL-F`, measured): `zj` `zk` `C-e` `C-y` and the whole pages.
    ///
    /// The top is worked out from the page last drawn and then written back
    /// as a guess, so keys faster than the frames still add up: eleven `zk`
    /// reading the same stale frame would scroll six. A pushed cursor
    /// lands at the line's start under helix and keeps its column under vim.
    pub(super) fn scroll_the_page(&mut self, down: bool, n: usize) {
        let n = n.max(1);
        self.scroll_the_page_with(Some(down), |rope, was, m, _| match down {
            true => crate::wrap::advance(rope, was, m, n),
            false => crate::wrap::retreat(rope, was, m, n),
        });
    }

    /// **The view's top row put at row `rows_in` of line `line`** — the
    /// scrollbar's thumb dragged — and the cursor kept as `C-e` keeps it:
    /// where it is while that stays on the page, pushed in to scrolloff
    /// from whichever edge it fell past otherwise. A line off the page (a
    /// closed fold's inside, a blank line the indent takes away) stands for
    /// the next one on it; a row past the line's last is its last.
    pub fn scroll_the_page_to(&mut self, line: usize, rows_in: usize) {
        self.scroll_the_page_with(None, |rope, _, m, _| {
            let lines = rope.len_lines();
            let mut line = line.min(lines.saturating_sub(1));
            while m.folded(line) && line + 1 < lines {
                line += 1;
            }
            while m.folded(line) && line > 0 {
                line -= 1;
            }
            let rows = crate::wrap::row_count_in_line(rope, line, m);
            crate::wrap::Anchor {
                line,
                index_in_line: rows_in.min(rows.saturating_sub(1)),
            }
        });
    }

    /// **The view's last row put on the document's last** — the thumb
    /// dragged to the foot of its bar: the page `G` shows, the cursor kept
    /// as [`Self::scroll_the_page_to`] keeps it.
    pub fn scroll_the_page_to_end(&mut self) {
        self.scroll_the_page_with(None, |rope, _, m, height| {
            let end = crate::wrap::Anchor::from(crate::wrap::position(rope, rope.len_chars(), m));
            crate::wrap::retreat(rope, end, m, height.saturating_sub(1))
        });
    }

    /// The scroll itself, to the top `top_of` answers from the top the page
    /// last drew and the window's rows: the cursor pushed in from the top
    /// edge when `down`, from the bottom when not, and from whichever it
    /// fell past when the view jumps (`None`).
    fn scroll_the_page_with(
        &mut self,
        down: Option<bool>,
        top_of: impl FnOnce(
            &ropey::Rope,
            crate::wrap::Anchor,
            crate::wrap::Measure,
            usize,
        ) -> crate::wrap::Anchor,
    ) {
        let Some(rows) = self.page_rows() else { return };
        let height = self.window_rows(rows.len());
        let vim = self.keymap_rules().vim_scrolling;
        let so = self.scrolloff_seen.get().min(height.saturating_sub(1) / 2);
        // vim's half below rounds up (`cursor_correct`; see `vim_margins`).
        let (above, below) = match vim {
            true => self.vim_margins(height),
            false => (so, so),
        };
        let head = self.sel.head();
        let width = self.wrap_width().unwrap_or(crate::wrap::NO_WRAP);
        let moved = self.with_page_measure(width, |rope, m| {
            use crate::wrap::{distance, position, rows_from, Anchor};
            let was = Anchor {
                line: rows[0].line,
                index_in_line: rows[0].index_in_line,
            };
            // **vim's view stops with the file's last line at its top** (nvim:
            // `G` then `C-e` until it stands); the empty line after a closing
            // newline is no row of vim's. helix's goes on to that line, which
            // it draws.
            let end = last_row(rope, m);
            let top = match vim {
                true => top_of(rope, was, m, height).min(end.max(was)),
                false => top_of(rope, was, m, height),
            };
            // A page with only a side-by-side diff's filler where the cursor
            // may stand goes on to the text the way it went; going up, those
            // pages are passed as one row.
            let reach = match vim {
                true => Reach::whole(height),
                false => Reach {
                    lo: so,
                    hi: height.saturating_sub(1 + so),
                },
            };
            let top = match (down, top >= was) {
                (Some(true), _) => settled_down(rope, top, m, reach),
                (Some(false), _) => {
                    let n = distance(rope, top, was, m, usize::MAX).unwrap_or(0);
                    retreat_shown(rope, was, m, reach, n).0
                }
                // A jump goes to whichever page with text is nearer, so a
                // thumb dragged over the run moves one way.
                (None, _) => {
                    let (up, down) = (
                        settled_up(rope, top, m, reach),
                        settled_down(rope, top, m, reach),
                    );
                    let rows = |a, b| distance(rope, a, b, m, usize::MAX).unwrap_or(usize::MAX);
                    match rows(up, top) <= rows(top, down) {
                        true => up,
                        false => down,
                    }
                }
            };
            // **Nothing to scroll moves nothing** under vim: `C-y` in a file
            // that fits the window leaves the cursor, as nvim does, rather than
            // pulling it in by scrolloff. A jump to where the view stands
            // moves nothing under either.
            if (vim || down.is_none()) && top == was {
                return None;
            }
            let page = rows_from(rope, top, m, height);
            // A jump pushes the cursor down from the top edge when it is
            // above that edge's row, up from the bottom edge otherwise.
            let down =
                down.unwrap_or_else(|| page.get(above).is_some_and(|edge| head < edge.start));
            // **A page with fewer rows than the margin pushes the cursor to
            // its last row**: helix's cursor goes to the file's end, the
            // empty line after a closing newline (`scroll` clamps the row it
            // looks for), and scrolloff then sets the view on the next frame;
            // vim's stays on the file's last line, inside scrolloff, as nvim's
            // `cursor_correct` keeps none at the file's end.
            let shown = match vim {
                true => page
                    .iter()
                    .take_while(|r| {
                        Anchor {
                            line: r.line,
                            index_in_line: r.index_in_line,
                        } <= end
                    })
                    .count()
                    .max(1),
                false => page.len(),
            };
            let edged = &page[..shown.min(page.len())];
            // …and keeps none below it there either (`Gzt` then `C-y`
            // leaves the cursor on the last line).
            let ends = edged.last().is_some_and(|r| {
                Anchor {
                    line: r.line,
                    index_in_line: r.index_in_line,
                } >= end
            });
            let below = if vim && ends { 0 } else { below };
            let edge = match down {
                true => above,
                false => height.saturating_sub(1 + below),
            };
            let edge = (!edged.is_empty()).then(|| &edged[text_row_near(edged, edge, down)]);
            let mut to = head;
            if let Some(edge) = edge {
                let pushed = match down {
                    true => edge.start > head,
                    false => edge.start < head && head >= edge.end.max(edge.start + 1),
                };
                if pushed {
                    to = match vim {
                        // vim keeps the column, as far as the row reaches.
                        true => {
                            let goal = crate::wrap::column_of(rope, head, m);
                            let mut at = edge.start;
                            while at + 1 < edge.end
                                && crate::wrap::column_of(rope, at + 1, m) <= goal
                            {
                                at += 1;
                            }
                            at
                        }
                        false => edge.start,
                    };
                }
            }
            let at = Anchor::from(position(rope, to, m));
            let row = distance(rope, top, at, m, height + 1).unwrap_or(0);
            let span = (
                page.first().map_or(0, |r| r.start),
                page.last().map_or(0, |r| r.end),
            );
            Some((to, row, span, top))
        });
        let Some((to, row, span, top)) = moved else {
            return;
        };
        if to != head {
            self.move_head(to);
        }
        // Written back as a guess, so keys faster than the frames add up.
        self.page_span = span;
        self.page_top_row = Some(top);
        self.aim = Some(crate::editor::Aim::Row(row));
    }

    /// **The 縱書 page moves `n` 縱 and the cursor stays**, pushed in only
    /// as far as scrolloff — [`Self::scroll_the_page`] counted in 縱, for
    /// the wheel. `onward` turns the page to the left, the way the text
    /// runs. A pushed cursor lands at the 縱's head under helix, as a
    /// pushed one lands at a line's start, and keeps its slot under vim.
    /// `false` before a page has been drawn.
    ///
    /// The page's first 縱 and how many it holds come from the span the
    /// last frame drew, and the span the scroll leaves is written back as a
    /// guess, so a flick faster than the frames still adds up.
    pub(super) fn scroll_the_zongs(&mut self, onward: bool, n: usize) -> bool {
        let (from, to) = self.page_span;
        let vim = self.keymap_rules().vim_scrolling;
        let head = self.sel.head();
        let moved = {
            let hidden = |line: usize| self.markup_hidden_on_line(line);
            let folded = |line: usize| self.line_is_folded(line);
            let drawn = |line: usize| self.drawn_runs_on_line(line);
            let turned = |line: usize| self.line_is_table_row(line);
            let grid = self.grid_with(&hidden, &folded, &drawn, &turned);
            let rope = self.current_buffer().rope();
            if to <= from || from > rope.len_chars() {
                return false;
            }
            let anchor = |z: &zong::Zong| zong::Anchor {
                line: z.line,
                index_in_line: z.index_in_line,
            };
            // The 縱 drawn, found by which 縱 the span ends with rather than
            // how far each reaches: a wrapped table row's first 縱 spans the
            // whole row ([`zong::page_of`]).
            let shown = zong::page_of(rope, (from, to), grid, self.page_columns.max(1));
            let was = shown.first().map_or_else(
                || zong::Anchor::from(zong::position(rope, from, grid)),
                anchor,
            );
            let height = shown.len().max(1);
            let (above, below) = match vim {
                true => self.vim_margins(height),
                false => {
                    let so = self.scrolloff_seen.get().min(height.saturating_sub(1) / 2);
                    (so, so)
                }
            };
            let top = match onward {
                true => zong::zongs_from(rope, was, grid, n.max(1) + 1)
                    .last()
                    .map_or(was, anchor),
                false => zong::retreat(rope, was, grid, n.max(1)),
            };
            // Nothing to scroll moves nothing under vim, as `C-y` at the top.
            if vim && top == was {
                None
            } else {
                let page = zong::zongs_from(rope, top, grid, height);
                let edge = match onward {
                    true => page.get(above),
                    false => page.get(height.saturating_sub(1 + below)).or(page.last()),
                };
                let here = zong::Anchor::from(zong::position(rope, head, grid));
                let mut to = head;
                if let Some(edge) = edge {
                    let at = anchor(edge);
                    let pushed = match onward {
                        true => here < at,
                        false => here > at,
                    };
                    if pushed {
                        to = match vim {
                            true => zong::at_slot(
                                rope,
                                at,
                                self.sel
                                    .goal_slot()
                                    .unwrap_or_else(|| zong::slot_of(rope, head, grid)),
                                grid,
                            ),
                            false => edge.start,
                        };
                    }
                }
                let at = zong::Anchor::from(zong::position(rope, to, grid));
                let row = zong::distance(rope, top, at, grid, height + 1).unwrap_or(0);
                let span = zong::span_of(&page).unwrap_or((0, 0));
                Some((to, row, span))
            }
        };
        let Some((to, row, span)) = moved else {
            return true;
        };
        if to != head {
            let slot = self.sel.goal_slot();
            self.move_head(to);
            // The slot wanted stays wanted, as a 縱 motion keeps it.
            if vim {
                self.sel.set_goal_slot(slot);
            }
        }
        self.page_span = span;
        self.aim = Some(crate::editor::Aim::Row(row));
        true
    }

    /// **The 縱書 page's first 縱 put at 縱 `zongs_in` of line `line`** — a
    /// vertical page's scrollbar thumb dragged — and the cursor kept as the
    /// wheel keeps it: where it is while that stays on the page, pushed in to
    /// scrolloff from whichever edge it fell past otherwise. A line off the
    /// page stands for the next one on it; a 縱 past the line's last is its
    /// last. [`Self::scroll_the_page_to`] counted in 縱.
    pub fn scroll_the_zongs_to(&mut self, line: usize, zongs_in: usize) -> bool {
        self.jump_the_zongs(|rope, grid, _| {
            let lines = rope.len_lines();
            let mut line = line.min(lines.saturating_sub(1));
            while grid.folded(line) && line + 1 < lines {
                line += 1;
            }
            while grid.folded(line) && line > 0 {
                line -= 1;
            }
            let count = zong::zong_count_in_line(rope, line, grid);
            zong::Anchor {
                line,
                index_in_line: zongs_in.min(count.saturating_sub(1)),
            }
        })
    }

    /// **The 縱書 page's last 縱 put on the document's last** — the thumb
    /// dragged to the end of its bar — the cursor kept as
    /// [`Self::scroll_the_zongs_to`] keeps it.
    pub fn scroll_the_zongs_to_end(&mut self) -> bool {
        self.jump_the_zongs(|rope, grid, height| {
            let end = zong::Anchor::from(zong::position(rope, rope.len_chars(), grid));
            zong::retreat(rope, end, grid, height.saturating_sub(1))
        })
    }

    /// The jump itself, to the first 縱 `top_of` answers from the page's
    /// size in 縱, as the last frame drew it: the cursor pushed in from the
    /// edge it fell past, the span the page will show written back as a
    /// guess, and where the cursor stands on it aimed at. `false` before a
    /// page has been drawn.
    fn jump_the_zongs(
        &mut self,
        top_of: impl FnOnce(&ropey::Rope, zong::Grid, usize) -> zong::Anchor,
    ) -> bool {
        let (from, to) = self.page_span;
        let vim = self.keymap_rules().vim_scrolling;
        let head = self.sel.head();
        let moved = {
            let hidden = |line: usize| self.markup_hidden_on_line(line);
            let folded = |line: usize| self.line_is_folded(line);
            let drawn = |line: usize| self.drawn_runs_on_line(line);
            let turned = |line: usize| self.line_is_table_row(line);
            let grid = self.grid_with(&hidden, &folded, &drawn, &turned);
            let rope = self.current_buffer().rope();
            if to <= from || from > rope.len_chars() {
                return false;
            }
            let anchor = |z: &zong::Zong| zong::Anchor {
                line: z.line,
                index_in_line: z.index_in_line,
            };
            let height = zong::page_of(rope, (from, to), grid, self.page_columns.max(1))
                .len()
                .max(1);
            let (above, below) = match vim {
                true => self.vim_margins(height),
                false => {
                    let so = self.scrolloff_seen.get().min(height.saturating_sub(1) / 2);
                    (so, so)
                }
            };
            let top = top_of(rope, grid, height);
            let page = zong::zongs_from(rope, top, grid, height);
            let first = page.get(above).or(page.last());
            let last = page.get(height.saturating_sub(1 + below)).or(page.last());
            let here = zong::Anchor::from(zong::position(rope, head, grid));
            let edge = match (first, last) {
                (Some(edge), _) if here < anchor(edge) => Some(edge),
                (_, Some(edge)) if here > anchor(edge) => Some(edge),
                _ => None,
            };
            let to = match edge {
                None => head,
                Some(edge) if vim => {
                    let slot = self
                        .sel
                        .goal_slot()
                        .unwrap_or_else(|| zong::slot_of(rope, head, grid));
                    zong::at_slot(rope, anchor(edge), slot, grid)
                }
                Some(edge) => edge.start,
            };
            let at = zong::Anchor::from(zong::position(rope, to, grid));
            let row = zong::distance(rope, top, at, grid, height + 1).unwrap_or(0);
            (to, row, zong::span_of(&page).unwrap_or((0, 0)))
        };
        let (to, row, span) = moved;
        if to != head {
            let slot = self.sel.goal_slot();
            self.move_head(to);
            if vim {
                self.sel.set_goal_slot(slot);
            }
        }
        self.page_span = span;
        self.aim = Some(crate::editor::Aim::Row(row));
        true
    }

    /// The rows the window holds: its height, which is more than the page
    /// drew when the file ends inside it.
    fn window_rows(&self, drawn: usize) -> usize {
        match self.layout() == Layout::Horizontal {
            true => self.page_lines.max(drawn),
            false => drawn,
        }
    }

    /// **A whole page** (`C-f` `C-b`, `PgDn` `PgUp`): helix scrolls the
    /// view's height and takes no count; vim scrolls the height less two
    /// lines, `count` times (`:h CTRL-F`, measured in nvim).
    /// `false` before a page has been drawn, when there is no view to scroll.
    pub(super) fn scroll_a_page(&mut self, down: bool, count: usize) -> bool {
        let Some(rows) = self.page_rows() else {
            return false;
        };
        let height = self.window_rows(rows.len());
        if self.keymap_rules().vim_scrolling {
            self.vim_turn_a_page(down, count, &rows, height);
            return true;
        }
        self.scroll_the_page(down, height);
        true
    }

    /// **vim's `CTRL-F` and `CTRL-B`** (nvim's `pagescroll`, measured): the
    /// view moves the height less two lines `count` times
    /// — the whole height when the far end of the file is already in view —
    /// and the cursor goes to the new top line (`CTRL-F`) or the last one
    /// (`CTRL-B`), its column kept, then in by scrolloff. With nothing to
    /// scroll only the scrolloff moves it.
    fn vim_turn_a_page(
        &mut self,
        down: bool,
        count: usize,
        rows: &[crate::wrap::Row],
        height: usize,
    ) {
        let head = self.sel.head();
        let wanted = self.sel.goal();
        let width = self.wrap_width().unwrap_or(crate::wrap::NO_WRAP);
        let whole = Reach::whole(height);
        let moved = self.with_page_measure(width, |rope, m| {
            use crate::wrap::{advance, rows_from, Anchor};
            let top = Anchor {
                line: rows[0].line,
                index_in_line: rows[0].index_in_line,
            };
            let last = rows.last().map_or(top, |r| Anchor {
                line: r.line,
                index_in_line: r.index_in_line,
            });
            let end = last_row(rope, m);
            let at_the_end = last >= end;
            let at_the_start = top == Anchor::default();
            // The overlap is two lines, fewer where they are not there to
            // spare (nvim's `get_scroll_overlap`, measured): one at
            // four rows and none at three or fewer, and none or one when the
            // page runs out of file — a `C-b` from a page showing only the
            // last line overlaps nothing.
            let third = match down {
                true => rows.len() >= 2 || !at_the_start,
                false => top != end,
            };
            let fourth = match down {
                true => rows.len() >= 3 || !at_the_start,
                false => third && advance(rope, top, m, 1) != end,
            };
            let step = match (down, at_the_end, at_the_start) {
                (true, true, _) | (false, _, true) => height,
                _ if height <= 3 || !third => height.max(1),
                _ if height == 4 || !fourth => height - 1,
                _ => height - 2,
            } * count.max(1);
            // A page of a side-by-side diff's filler alone is passed, as
            // vim passes it: down to the page with the next line at its foot,
            // up over it as one row.
            let new_top = match down {
                true => settled_down(rope, advance(rope, top, m, step).min(end), m, whole),
                false => retreat_shown(rope, top, m, whole, step).0,
            };
            let mut page = rows_from(rope, new_top, m, height);
            page.retain(|r| r.line <= motion::last_line(rope));
            // Nothing to scroll still pulls the cursor in by scrolloff, as
            // nvim's `cursor_correct` does after a `CTRL-B` at the top.
            let row = match (new_top == top, down) {
                (true, _) => page.iter().rposition(|r| r.start <= head)?,
                (false, true) => 0,
                (false, false) => page.len().checked_sub(1)?,
            };
            let goal = wanted.unwrap_or_else(|| self.standing_column(rope, head, m));
            let span = (
                page.first().map_or(0, |r| r.start),
                page.last().map_or(0, |r| r.end),
            );
            Some((row, page, span, new_top, goal))
        });
        let Some((row, page, span, new_top, goal)) = moved else {
            return;
        };
        let (shown, from_the_start) = (page.len(), new_top == crate::wrap::Anchor::default());
        let ends_here = shown < height || span.1 >= self.last_row_end();
        let row = self.kept_off_the_edges(row, shown, height, from_the_start, ends_here);
        // The cursor never stands on filler: past it the way the page went.
        let row = text_row_near(&page, row, down);
        let mut to = self.on_row(page.get(row), span.0, goal);
        let mut goal = goal;
        // nvim pages with 'smoothscroll' on for the length of the scroll
        // (`scroll_with_sms`), and a cursor left on the top line is then
        // pushed scrolloff rows' worth of columns in (`cursor_correct_sms`).
        // With scrolloff at least half an even window that is past the end
        // of a short line, so a `C-f` that leaves the file's last line at
        // the top takes the cursor to its end, wanting that column after
        // (nvim 0.12, measured).
        if let (0, false, Some(w)) = (row, from_the_start, self.wrap_width()) {
            let so = self
                .scrolloff_asked
                .get()
                .unwrap_or(self.scrolloff_seen.get());
            let rope = self.current_buffer().rope();
            let size = self.line_column(motion::line_end(rope, to));
            let col = self.with_page_measure(w, |rope, m| crate::wrap::column_of(rope, to, m));
            if let Some(col) = Self::column_past_scrolloff(col, size, so, height, w) {
                goal = col;
                to = self.on_row(page.get(row), span.0, goal);
            }
        }
        self.move_head(to);
        self.sel.set_goal(Some(goal));
        self.page_span = span;
        self.page_top_row = Some(new_top);
        self.aim = Some(crate::editor::Aim::Row(row));
    }

    /// **nvim's `cursor_correct_sms`** for a cursor at column `col` of the
    /// top line, `size` columns wide, in a window `height` rows of `width`
    /// columns: scrolloff counts columns, a row's worth each, no more than
    /// half the window and less what the line lacks; a cursor short of
    /// that moves on a row's width at a time. `None` where it stays. (The
    /// rule's other half, for a column past the window's last row, has
    /// nothing to do here: a column here is one row's.)
    fn column_past_scrolloff(
        col: usize,
        size: usize,
        so: usize,
        height: usize,
        width: usize,
    ) -> Option<usize> {
        if so == 0 || width == 0 {
            return None;
        }
        let mut so_cols = so
            .saturating_mul(width)
            .min(height.saturating_sub(1) * width / 2);
        while so_cols > size && so_cols >= 2 * width {
            so_cols -= width;
        }
        if so_cols >= width && so_cols > size {
            so_cols -= width;
        }
        if col >= so_cols {
            return None;
        }
        let mut col = if col < width { col + width } else { col };
        while col < so_cols {
            col += width;
        }
        Some(col)
    }

    /// **vim's `CTRL-D` and `CTRL-U`** (nvim's `pagescroll` with `half`,
    /// measured): a count sets this window's 'scroll'; the view
    /// moves that many lines (half the window when unset), never so far
    /// that it shows past the end of the file, and the cursor moves the same
    /// number of rows whatever the view did, then in by scrolloff.
    pub(super) fn vim_half_page(&mut self, down: bool, count: Option<usize>) -> bool {
        let Some(rows) = self.page_rows() else {
            return false;
        };
        let height = self.window_rows(rows.len());
        if let Some(n) = count {
            self.half_page = Some((n.min(height).max(1), height));
        }
        let n = match self.half_page {
            Some((n, at)) if at == height => n,
            _ => (height / 2).max(1),
        };
        let head = self.sel.head();
        let wanted = self.sel.goal();
        let width = self.wrap_width().unwrap_or(crate::wrap::NO_WRAP);
        // **Whether the file's end is on the page is asked of the text the page
        // drew**, not of how many rows it holds: a page whose rows this side
        // counts short of the drawn ones (an indented front matter wrapped
        // with its hanging indent) would read as the end of the file, so `C-d`
        // would never scroll, and a cursor sent below that short page would go
        // back to its first line.
        let shows_the_end = self.page_span.1 >= self.last_row_end();
        let (row, off, page, span, new_top, goal) = self.with_page_measure(width, |rope, m| {
            use crate::wrap::{advance, distance, position, retreat, rows_from, Anchor};
            let top = Anchor {
                line: rows[0].line,
                index_in_line: rows[0].index_in_line,
            };
            // Never past the end: the view goes as far as puts the file's
            // last row at the bottom, and no further when it shows that row.
            let new_top = match down {
                true => {
                    let end = last_row(rope, m);
                    let room = match rows.last().filter(|_| !shows_the_end) {
                        Some(r) => {
                            let bottom = Anchor {
                                line: r.line,
                                index_in_line: r.index_in_line,
                            };
                            distance(rope, bottom, advance(rope, bottom, m, n).min(end), m, n)
                                .unwrap_or(0)
                        }
                        None => 0,
                    };
                    advance_shown(rope, top, m, Reach::whole(height), room)
                }
                false => retreat_shown(rope, top, m, Reach::whole(height), n),
            };
            // The cursor moves `n` rows of text. Where filler was passed
            // the view moved fewer rows than that, and it follows the
            // cursor to keep it on the page (nvim's `C-d`, measured).
            let cursor = Anchor::from(position(rope, head, m));
            let goes_to = match down {
                true => text_rows_on(rope, cursor, m, n, true).min(last_row(rope, m)),
                false => text_rows_on(rope, cursor, m, n, false),
            };
            let new_top = match new_top {
                (top, true) if goes_to < top => goes_to,
                (top, true) if distance(rope, top, goes_to, m, height - 1).is_none() => {
                    retreat(rope, goes_to, m, height.saturating_sub(1))
                }
                (top, _) => top,
            };
            let mut page = rows_from(rope, new_top, m, height);
            page.retain(|r| r.line <= motion::last_line(rope));
            let goal = wanted.unwrap_or_else(|| self.standing_column(rope, head, m));
            // Off the page, the cursor is kept to the start of the edge
            // it fell past.
            let (row, off) = match distance(rope, new_top, goes_to, m, height) {
                Some(row) if row < page.len() => (row, false),
                Some(_) => (page.len().saturating_sub(1), true),
                None => (0, true),
            };
            let span = (
                page.first().map_or(0, |r| r.start),
                page.last().map_or(0, |r| r.end),
            );
            (row, off, page, span, new_top, goal)
        });
        let (shown, from_the_start) = (page.len(), new_top == crate::wrap::Anchor::default());
        let ends_here = shown < height || span.1 >= self.last_row_end();
        let kept = self.kept_off_the_edges(row, shown, height, from_the_start, ends_here);
        // The cursor never stands on filler: past it the way the page went.
        let kept = text_row_near(&page, kept, down);
        let to = match page.get(kept) {
            Some(r) if off && kept == row => r.start,
            Some(r) => self.on_row(Some(r), span.0, goal),
            None => head,
        };
        if to != head {
            self.move_head(to);
        }
        self.sel.set_goal(Some(goal));
        self.page_span = span;
        self.page_top_row = Some(new_top);
        self.aim = Some(crate::editor::Aim::Row(kept));
        true
    }

    /// Where the file's last row ends: the empty line after a closing
    /// newline is no row of vim's.
    fn last_row_end(&self) -> usize {
        let rope = self.current_buffer().rope();
        motion::line_last(rope, rope.line_to_char(motion::last_line(rope)))
    }

    /// The row the cursor may sit on, scrolloff rows in from either edge of
    /// the page, as nvim's `cursor_correct`: no room is kept above when the
    /// page starts the file, nor below when it ends it.
    fn kept_off_the_edges(
        &self,
        row: usize,
        shown: usize,
        height: usize,
        starts: bool,
        ends: bool,
    ) -> usize {
        let (above, below) = self.vim_margins(height);
        let above = if starts { 0 } else { above };
        let below = if ends { 0 } else { below };
        let lowest = shown.saturating_sub(1).saturating_sub(below);
        row.max(above)
            .min(lowest.max(above))
            .min(shown.saturating_sub(1))
    }

    /// **The rows vim keeps above and below the cursor** on a page of
    /// `height`: scrolloff, but no more than half the window, and the half
    /// below rounds up. `cursor_correct` counts a row below first and then
    /// one above until they meet, so with scrolloff 5 on six rows the cursor
    /// sits on the third, not the fourth (as nvim's `C-b` `C-y` `L` do).
    pub(super) fn vim_margins(&self, height: usize) -> (usize, usize) {
        let so = self
            .scrolloff_asked
            .get()
            .unwrap_or(self.scrolloff_seen.get());
        (so.min(height.saturating_sub(1) / 2), so.min(height / 2))
    }

    /// **The row vim puts a cursor on when it lands off the page**, a step
    /// or a jump alike (nvim's `update_topline`, measured).
    /// `height` is the page's rows, `so` its scrolloff, `after` how many
    /// rows the file has below the cursor.
    ///
    /// Above the page: within half the window less one (at least two) of
    /// the top, scrolloff counted, the page scrolls to put it scrolloff
    /// rows down (`scroll_cursor_top`); further, it is centred.
    ///
    /// Below it: further than the window, scrolloff counted, it is
    /// centred. Nearer, `scroll_cursor_bot` counts a row above the cursor
    /// and a row below it in turns until the rows between the page and the
    /// cursor and scrolloff below it are in; when they fill the window
    /// before that it centres too, but with the extra row of an even
    /// window above the cursor (`20G` from the top of ten rows lands on
    /// the sixth), and otherwise the page scrolls as far as needed.
    ///
    /// A centred cursor near the file's end sits lower, so the page is
    /// filled down to the last line.
    pub fn vim_landing_row(
        height: usize,
        so: usize,
        landing: crate::editor::Landing,
        after: usize,
    ) -> usize {
        use crate::editor::Landing;
        let last = height.saturating_sub(1);
        let centred = |more_above: bool| {
            let row = match more_above {
                true => height / 2,
                false => last / 2,
            };
            row.max(last.saturating_sub(after))
        };
        match landing {
            Landing::Above(n) => match n + so >= (height / 2).saturating_sub(1).max(2) {
                true => centred(false),
                false => so,
            },
            Landing::Below(None) => centred(false),
            Landing::Below(Some(rows)) => {
                // Rows past the first one under the page.
                let past = rows.saturating_sub(height);
                if past + so > height {
                    return centred(false);
                }
                let (mut used, mut extra, mut up, mut down) = (1, 0, 0, 0);
                while up < past || (extra < so && down < after) {
                    up += 1;
                    used += 1;
                    if used > height {
                        return centred(true);
                    }
                    if down < after {
                        down += 1;
                        used += 1;
                        if used > height {
                            return centred(true);
                        }
                        extra = (extra + 1).min(so);
                    }
                }
                last.saturating_sub(so.min(after))
            }
        }
    }

    /// The character on `row` of a page nearest column `goal`; the page's
    /// first, starting at `top`, with no row.
    fn on_row(&self, row: Option<&crate::wrap::Row>, top: usize, goal: usize) -> usize {
        let Some(row) = row else {
            return self.on_page_row(top, 0, goal);
        };
        let width = self.wrap_width().unwrap_or(crate::wrap::NO_WRAP);
        self.with_page_measure(width, |rope, m| {
            let mut to = row.start;
            while to + 1 < row.end && crate::wrap::column_of(rope, to + 1, m) <= goal {
                to += 1;
            }
            to
        })
    }

    /// The character on the page's `row` (counted from the row starting at
    /// `top`) nearest column `goal`.
    fn on_page_row(&self, top: usize, row: usize, goal: usize) -> usize {
        let width = self.wrap_width().unwrap_or(crate::wrap::NO_WRAP);
        self.with_page_measure(width, |rope, m| {
            use crate::wrap::{position, rows_from, Anchor};
            let start = Anchor::from(position(rope, top, m));
            let rows = rows_from(rope, start, m, row + 1);
            let Some(r) = rows.get(row).or(rows.last()) else {
                return top;
            };
            let mut to = r.start;
            while to + 1 < r.end && crate::wrap::column_of(rope, to + 1, m) <= goal {
                to += 1;
            }
            to
        })
    }

    /// **vim's count on `zt` `zz` `zb`**: the line to put there, gone to
    /// first as a jump, the column kept (`nv_zet`, measured in nvim). helix's
    /// take no count.
    pub(super) fn vim_aim_at_line(&mut self, count: Option<usize>) {
        let Some(n) = count.filter(|_| self.keymap_rules().vim_scrolling) else {
            return;
        };
        let rope = self.current_buffer().rope();
        let line = n.saturating_sub(1).min(motion::last_line(rope));
        let here = rope.char_to_line(self.sel.head());
        if line == here {
            return;
        }
        let column = motion::visual_column(rope, self.sel.head());
        let at = motion::pos_at_visual_column(rope, line, column);
        let at = at.min(motion::line_last(rope, rope.line_to_char(line)));
        self.remember_jump();
        self.move_head(at);
    }

    /// vim's `z<CR>` `z.` `z-`: `zt` `zz` `zb` with the cursor past the
    /// indent (`nv_zet`'s `beginline(BL_WHITE | BL_FIX)`).
    pub(super) fn vim_aim_past_indent(&mut self, aim: crate::editor::Aim, count: Option<usize>) {
        self.vim_aim_at_line(count);
        self.past_the_indent();
        self.aim_the_page(aim);
    }

    /// vim's `z+` and `z^` (measured in nvim). `z+` puts the
    /// line below the page at the top; `z^` the line above it at the
    /// bottom. With a count, `z+` is `z<CR>`, and `z^` is vim's odd one: the
    /// line that would be at the top with line N at the bottom goes to the
    /// bottom (`100z^` on 22 rows: line 79).
    pub(super) fn vim_turn_the_page(&mut self, down: bool, count: Option<usize>) {
        let (first, last) = (self.screen_line('H', 1), self.screen_line('L', 1));
        let end = motion::last_line(self.current_buffer().rope());
        let line = match (down, count, first, last) {
            (true, Some(_), ..) => None,
            (true, None, _, Some(last)) => Some((last + 1).min(end)),
            (false, Some(n), Some(first), Some(last)) => {
                Some(n.saturating_sub(1).min(end).saturating_sub(last - first))
            }
            (false, None, Some(first), _) => Some(first.saturating_sub(1)),
            _ => None,
        };
        match line {
            Some(line) => {
                self.remember_jump();
                let at = self.current_buffer().rope().line_to_char(line);
                self.move_head(at);
            }
            None => self.vim_aim_at_line(count),
        }
        self.past_the_indent();
        self.aim_the_page(match down {
            true => crate::editor::Aim::Top,
            false => crate::editor::Aim::Bottom,
        });
    }

    /// **The first non-blank of `pos`'s line**, and on a line of blanks
    /// under vim the last blank (vim's `beginline(BL_WHITE | BL_FIX)`,
    /// measured in nvim: `^`, `_`, `'a`), as vim's cursor cannot stand on
    /// the line break.
    pub(super) fn first_non_blank_of(&self, pos: usize) -> usize {
        let rope = self.current_buffer().rope();
        let first = motion::line_first_non_blank(rope, pos);
        let (start, end) = (motion::line_start(rope, pos), motion::line_end(rope, pos));
        let blanks = end > start
            && rope
                .slice(start..end)
                .chars()
                .all(|c| c == ' ' || c == '\t');
        match self.keymap_rules().caret_off_newline && first == start && blanks {
            true => motion::line_last(rope, pos),
            false => first,
        }
    }

    /// The cursor to its line's first character that is not a blank.
    fn past_the_indent(&mut self) {
        let rope = self.current_buffer().rope();
        let at = motion::line_first_non_blank(rope, self.sel.head());
        self.move_head(at);
    }

    /// **The view sideways**, with wrapping off (measured in nvim): vim's `zh` `zl` `zH` `zL` `zs` `ze` and helix's `zm`. The
    /// columns are the page's, from the frame last drawn; the view goes no
    /// further right than the cursor line's last character, and a cursor
    /// left off the page is pushed in to its edge. Wrapped, there is nothing
    /// to the side and nothing happens, as in both editors.
    pub(super) fn scroll_sideways(&mut self, how: crate::editor::Sideways) {
        use crate::editor::Sideways;
        let (left, page) = self.side_seen.get();
        let wrapped = self.soft_wrap || self.pages_on_screen > 1;
        if page == 0 || wrapped || self.layout() != Layout::Horizontal {
            return;
        }
        let head = self.sel.head();
        let (to, left) = self.with_page_measure(crate::wrap::NO_WRAP, |rope, m| {
            let line = rope.char_to_line(head);
            let start = rope.line_to_char(line);
            let last = motion::line_last(rope, start);
            let column = |at: usize| crate::wrap::column_of(rope, at, m);
            let wide = |at: usize| match at < rope.len_chars() {
                true => yumete_cjk::char_width(rope.char(at)).max(1),
                false => 1,
            };
            let c = column(head);
            let end = column(last);
            let left = match how {
                Sideways::Shift(n) if n >= 0 => (left + n as usize).min(end),
                Sideways::Shift(n) => left.saturating_sub(n.unsigned_abs()),
                Sideways::CursorAtLeft => c,
                Sideways::CursorAtRight => (c + wide(head)).saturating_sub(page),
                Sideways::Center => c.saturating_sub(page / 2),
            };
            // The first character from `from` on whose column is at least
            // `at`; the columns grow along a line, so halve.
            let first_from = |at: usize| {
                let (mut lo, mut hi) = (start, last);
                while lo < hi {
                    let mid = (lo + hi) / 2;
                    match column(mid) < at {
                        true => lo = mid + 1,
                        false => hi = mid,
                    }
                }
                lo
            };
            let to = if c < left {
                first_from(left)
            } else if c + wide(head) > left + page {
                let after = first_from(left + page + 1);
                let mut at = after;
                while at > start && column(at) + wide(at) > left + page {
                    at -= 1;
                }
                at
            } else {
                head
            };
            (to, left)
        });
        if to != head {
            self.move_head(to);
        }
        self.side_aim.set(Some(left));
    }

    pub(super) fn go_to_screen(&mut self, which: char, nth: usize) {
        let Some(line) = self.screen_line_kept(which, nth) else {
            return;
        };
        // vim's `H` `M` `L` are jumps; helix's `gt` `gc` `gb` are not.
        if !self.keymap_rules().vim_scrolling {
            self.jumped = true;
            self.move_to_line(line + 1);
            return;
        }
        self.remember_jump();
        let want = self.column_wanted();
        self.land_at_column(line, want);
    }

    /// **The column vim's cursor wants**: the one `j` and `k` keep (`$`'s
    /// end of line among them), or where it stands. vim's line jumps and
    /// linewise operators come back to it, nvim's default being
    /// 'nostartofline' (measured), where classic vim goes to the first
    /// non-blank.
    pub(super) fn column_wanted(&self) -> usize {
        let head = self.sel.head();
        self.sel.goal().unwrap_or_else(|| self.line_column(head))
    }

    /// Whether vim's cursor at `head` stands on a tab's last column: in
    /// Normal mode it is drawn there and takes 'curswant' from there
    /// (`getvcol`), so `0` on a tab-indented line and then `k` or `gg`
    /// lands under the tab's end (as in nvim).
    fn stands_at_tab_end(&self, rope: &ropey::Rope, head: usize) -> bool {
        self.keymap_rules().caret_off_newline
            && self.mode == Mode::Normal
            && !self.extend
            && rope.get_char(head) == Some('\t')
    }

    /// The column the cursor at `head` stands at in the page's measure `m`
    /// (see [`Self::stands_at_tab_end`]).
    pub(super) fn standing_column(
        &self,
        rope: &ropey::Rope,
        head: usize,
        m: crate::wrap::Measure,
    ) -> usize {
        let at = crate::wrap::column_of(rope, head, m);
        match self.stands_at_tab_end(rope, head) {
            true => crate::wrap::column_of(rope, head + 1, m)
                .saturating_sub(1)
                .max(at),
            false => at,
        }
    }

    /// The column `pos` stands at on its line, a tab spanning to its stop
    /// (see [`Self::stands_at_tab_end`]).
    pub(super) fn line_column(&self, pos: usize) -> usize {
        let rope = self.current_buffer().rope();
        let start = rope.line_to_char(rope.char_to_line(pos));
        let ts = self.tab_stop();
        // Up to the grapheme the cursor is on, with room for its marks.
        let text: String = rope
            .slice(start..(pos + 64).min(motion::line_end(rope, start)))
            .chars()
            .collect();
        let (mut col, mut at) = (0, start);
        for g in yumete_cjk::graphemes(&text) {
            let w = match g {
                "\t" => ts - col % ts,
                g => yumete_cjk::grapheme_width(g),
            };
            if at >= pos {
                return match self.stands_at_tab_end(rope, pos) {
                    true => col + w - 1,
                    false => col,
                };
            }
            col += w;
            at += g.chars().count();
        }
        col
    }

    /// **The character on `line` at column `want`**, a tab spanning to its
    /// stop: a column inside a tab or a wide character lands on it, as
    /// vim's `coladvance` does; past the end, on the last character.
    pub(super) fn char_at_line_column(&self, line: usize, want: usize) -> usize {
        let rope = self.current_buffer().rope();
        let start = rope.line_to_char(line);
        let end = motion::line_end(rope, start);
        let ts = self.tab_stop();
        // Every grapheme takes a column at least, so the answer is among
        // the first `want + 1`: a stretch of the line is read, not all of
        // it, and read again twice as long when it falls short.
        let mut span = want.saturating_add(1).saturating_mul(4).max(256);
        loop {
            let upto = start.saturating_add(span).min(end);
            let text: String = rope.slice(start..upto).chars().collect();
            let (mut col, mut at) = (0, start);
            for g in yumete_cjk::graphemes(&text) {
                col += match g {
                    "\t" => ts - col % ts,
                    g => yumete_cjk::grapheme_width(g),
                };
                if col > want {
                    return at.min(motion::line_last(rope, start));
                }
                at += g.chars().count();
            }
            if upto == end {
                return at.min(motion::line_last(rope, start));
            }
            span = span.saturating_mul(2);
        }
    }

    /// The cursor onto `line` at the column it wants, as near as the line
    /// reaches, still wanting it ([`Self::char_at_line_column`]).
    pub(super) fn land_at_column(&mut self, line: usize, want: usize) {
        let line = line.min(motion::last_line(self.current_buffer().rope()));
        let at = self.char_at_line_column(line, want);
        self.move_head(at);
        self.sel.set_goal(Some(want));
    }

    /// **A `:` line jump** onto `line` (from 0), already held within the
    /// file: a fold there left closed, the page told it was a jump, and the
    /// cursor at the column vim keeps ([`Self::line_jump_keeps`]), or at the
    /// line's first non-blank.
    pub(super) fn land_on_line(&mut self, line: usize) {
        self.fold_stays_closed = true;
        self.jumped = true;
        match self.line_jump_keeps() {
            Some(want) => self.land_at_column(line, want),
            None => self.move_to_line(line + 1),
        }
    }

    /// The column vim's line jumps keep, `None` where they do not: helix's,
    /// and in a table's grid or cell, where the cell is the place.
    pub(super) fn line_jump_keeps(&self) -> Option<usize> {
        (self.as_vim() && !self.grid_has_the_pane() && self.cell_far_wall().is_none())
            .then(|| self.column_wanted())
    }

    /// **跳到下一個/上一個函數或類**（`]f`/`[f`/`]c`/`[c`）。
    ///
    /// 到頭繞回去，同 `]g`。
    pub(super) fn go_to_definition_nearby(&mut self, forward: bool, function: bool, count: usize) {
        let want = match function {
            true => crate::code::Define::Function,
            false => crate::code::Define::Class,
        };
        let spans: Vec<(usize, usize)> = self
            .definitions_here()
            .into_iter()
            .filter(|&(_, _, kind)| kind == want)
            .map(|(from, to, _)| (from, to))
            .collect();
        if spans.is_empty() {
            self.status = say!("code.no-definitions");
            return;
        }
        self.go_to_span_nearby(&spans, forward, count);
    }

    /// The span a pair of delimiters encloses, `around` taking the marks too.
    fn pair_span(&self, open: char, _close: char, around: bool, count: usize) -> motion::Span {
        let rope = self.current_buffer().rope();
        // Warning: **一個鍵管一族括號**：按 `(` 找得到 `()` 也找得到 `（）`，
        // 按 `[` 連 `【】`『』一起找。取**最裏面**那一對——`【他說（不）】` 裏光標在
        // 「不」上按 `di[`，要的是 `（）` 還是 `【】`？答案跟 `md` 一致：最裏面那一對。
        // 這張族表在 `editor.rs` 的 `FAMILIES`，理由記在那裏。
        //
        // Warning: **没有包着光標的那一對，就往前找**（vim 的
        // `current_block`／`current_quote` 都有這一步）：`ab (cd) ef` 上光標在行首
        // 按 `di(`，vim 刪掉 `cd`。
        //
        // 括號和引號是兩支：括號往前找**不限行**，引號只在自己那一行上找，而且
        // 「光標正停在引號上」要從行首一對一對數起（見 `quoted`）。
        let here = self.sel.head();
        let family = super::pair_family(open);
        // Warning: **數目在兩條路上不是同一個意思**（從 nvim 神諭上量過）。vim 的 `current_block` 先往回找包着光標的那一對，找到了就把
        // `count` 用在**往外數幾層**上；一對都没包着的時候走另一條路，而那一條
        // 把 `count` 用在**往前數第幾個開括號**上。`a (b (c) d) e` 的行首按
        // `d2a(` 刪的是 `(c)`——往前第二個 `(`，不是外面那一層。
        // **Under the helix keymap only a pair around the caret counts**
        // (measured: helix 25.07.1's `ma(` at the start of
        // `ab (cd) ef` selects nothing; vim 9.1 and nvim 0.12.5 take `(cd)`).
        // So the step ahead below is vim's alone, and so is a quote found
        // ahead on the line by `quoted`'s vim rule.
        let vim = self.keymap_rules().vim_text_objects;
        let enclosing = family
            .iter()
            .filter_map(|&(open, close)| match open == close {
                true => super::quoted(rope, here, open),
                false => super::surrounding(rope, here, open, close),
            })
            .filter(|&(start, end)| vim || (start <= here && here <= end))
            // 同族套着的時候取最裏面那一對（`【他說（不）】`）。
            .max_by_key(|&(start, _)| start);
        let ahead = || {
            family
                .iter()
                .filter(|&&(open, close)| open != close)
                .filter_map(|&(open, close)| super::nth_ahead(rope, here, open, close, count))
                .min_by_key(|&(start, _)| start)
        };
        let found = match vim {
            true => enclosing.or_else(ahead),
            false => enclosing,
        };
        let Some((mut start, mut end)) = found else {
            return motion::Span::Missed;
        };
        // 往前找到的那一對已經把數目用掉了。
        let count = match enclosing.is_some() {
            true => count,
            false => 1,
        };
        // **`2i(` 往外數一層**（從 nvim 神諭上量過）。vim 的
        // `current_block` 把 `count` 交給 `findmatch` 連問幾次，每一次從上一層的
        // 開括號再往外找。Warning: **層數不夠就一個字都不動**——`a (b) c` 上
        // `d2i(` 在 vim 裏整行不變，而不是退回那一層。同 `d9iw` 那一條。
        //
        // 引號没有「外一層」（一行上的引號不套），它那邊 `count` 另有意思，見下。
        let nests = rope.char(start) != rope.char(end);
        // **helix counts quotes outward, mark by mark**: `2mi"`
        // is the second quote on each side, not vim's 「quotes included」.
        if !nests && !vim && count > 1 {
            match super::nth_quotes_out(rope, here, rope.char(start), count) {
                Some((a, b)) => (start, end) = (a, b),
                None => return motion::Span::Missed,
            }
        }
        if nests {
            for _ in 1..count {
                // One level out, never a sibling (`[[a][b]]`), and across the
                // family (`（a (b) c）`) as the first step is.
                match super::next_pair_out(rope, start, &family) {
                    Some((a, b)) => (start, end) = (a, b),
                    None => return motion::Span::Missed,
                }
            }
        }
        // `end` is the closing bracket's own index. The head goes on the last
        // character the selection covers, not one past it — the cursor's
        // grapheme is inside the selection.
        // **引號上數目 ≥2 ＝ 連引號一起拿**（vim 的 `current_quote`：
        // `if (!include && count < 2) ++col_start;`，收那一頭同理）。空白不拿，
        // 那是 `a` 纔有的。
        let whole = around || (!nests && count > 1 && vim);
        let (mut anchor, head) = match whole {
            true => (start, end),
            false => (start + 1, end.saturating_sub(1)),
        };
        let mut head = head;
        // **`a"` 連空白一起拿，`a(` 不拿**（vim 的 `current_quote` 末尾那一段，
        // 量過）：收引號後面那一串空白，没有就拿開引號前面那一串。
        // 和 `aw` 同一條規矩，而括號那一族没有這一條。
        // Not helix's: its `ma"` is the quotes and no more (25.07.1).
        if around && !nests && vim {
            let (from, to) = super::line_bounds(rope, here);
            let mut at = head + 1;
            while at < to && rope.char(at).is_whitespace() {
                at += 1;
            }
            match at > head + 1 {
                true => head = at - 1,
                false => {
                    while anchor > from && rope.char(anchor - 1).is_whitespace() {
                        anchor -= 1;
                    }
                }
            }
        }
        motion::Span::Over {
            anchor,
            head: head.max(anchor),
        }
    }

    /// **光標底下那一段 Markdown 標記**（`mi k`/`ma k`）。
    ///
    /// `i` 取標記裏面的文字，`a` 連標記一起——`**粗**` 上按 `mi k` 選中「粗」，按
    /// `ma k` 選中「**粗**」。
    ///
    /// Warning: **靠 `construct` 把一族綁起來**。解析器把一個構造拆成三段交出來（開標記、
    /// 文字、閉標記），三段共用一個 `construct` 號。所以 `a` 那一半不必去數星號有幾個，
    /// 取同號那幾段的兩個端點就行——`**` 兩個字符、`` ` `` 一個字符、`](地址)` 一長串，
    /// 同一句話都說得下來。
    ///
    /// Warning: **套不起來，因為解析器不套。** 量過：``**粗的`碼`**`` 交出
    /// 來的是 `Marker`/`Strong`/`Marker` 三段，中間那一段連反引號一起算成粗體的正文，
    /// 没有內層的 `Code`。所以這裏「取起點最靠後的那一個」永遠只有一個候選。留着這
    /// 一句是因為解析器哪天學會套的時候，這一支不必跟着改。
    ///
    /// Warning: **標記本身（`Kind::Marker`）不算一種**。光標停在星號上按 `mi k`，要的是它
    /// 圍着的那段文字，不是那兩個星號——而星號的 `construct` 和文字是同一個，所以照樣
    /// 找得到。
    fn markup_object_span(&self, around: bool) -> motion::Span {
        use crate::markdown::Kind;
        let rope = self.current_buffer().rope();
        let head = self.sel.head().min(rope.len_chars());
        let line = rope.char_to_line(head);
        let start = rope.line_to_char(line);
        let at = head - start;
        let runs = self.markup_runs(line);
        // 收哪幾種：**有一對標記裹着一段文字**的那些。標題不在裏面（它没有閉標記，
        // 整行就是它，而整行有 `x`），`Marker` 自己也不在（見上面那一條）。
        let takes = |kind: Kind| {
            matches!(
                kind,
                Kind::Strong
                    | Kind::Emphasis
                    | Kind::Code
                    | Kind::Strike
                    | Kind::Highlight
                    | Kind::Link
                    | Kind::WikiLink
                    | Kind::Comment
                    | Kind::Footnote
            )
        };
        // 光標可能正停在標記上，那時 `Marker` 那一段才是包住它的——所以先找出包住光標
        // 的**構造號**，再去那個構造裏取文字那一段。
        let Some(construct) = runs
            .iter()
            .filter(|span| (span.start..span.end).contains(&at))
            .filter(|span| {
                runs.iter()
                    .any(|s| s.construct == span.construct && takes(s.kind))
            })
            .max_by_key(|span| span.start)
            .map(|span| span.construct)
        else {
            return motion::Span::Missed;
        };
        let group: Vec<&crate::markdown::Span> = runs
            .iter()
            .filter(|span| span.construct == construct)
            .collect();
        let (from, to) = match around {
            true => (
                group.iter().map(|span| span.start).min().unwrap_or(at),
                group.iter().map(|span| span.end).max().unwrap_or(at),
            ),
            false => {
                let text = group.iter().find(|span| takes(span.kind));
                match text {
                    Some(span) => (span.start, span.end),
                    None => return motion::Span::Missed,
                }
            }
        };
        let (anchor, head) = (start + from, start + to.saturating_sub(1).max(from));
        motion::Span::Over {
            anchor,
            head: head.max(anchor),
        }
    }

    /// **光標所在的那一句**（`mi s`/`ma s`，vim 的 `cis`/`das`）。
    ///
    /// Warning: **邊界走 `sentence_starts`**，和 `(`/`)`、`:view-sentence`、`:check-punct`
    /// 同一支。兩個答案就意味着 `mi s` 選的那一段和版面斷行的地方對不上。
    ///
    /// Warning: **一句不跨行**：這個倉的解析是逐行的，`sentence_starts` 也是。一段話寫成一
    /// 行（中文稿子的常態）的時候這没有分別；硬折過行的稿子裏，`mi s` 取的是這一行裏
    /// 的那一句。
    /// **光標所在那一段的字符範圍**。
    ///
    /// 「一段」照 [`Self::paragraph_span`] 的判準：連着的同一種行（都空或都不空）。
    /// 句對象要它，因為一句話的邊界是段落不是行。
    /// (The prose ladder asks about places the caret is not on.)
    pub(super) fn paragraph_at(&self, at: usize) -> (usize, usize) {
        let rope = self.current_buffer().rope();
        let here = rope.char_to_line(at.min(rope.len_chars()));
        let last = motion::last_line(rope);
        let blank = |line: usize| rope.line(line).to_string().trim().is_empty();
        let same = blank(here);
        let mut first = here;
        while first > 0 && blank(first - 1) == same {
            first -= 1;
        }
        let mut end = here;
        while end < last && blank(end + 1) == same {
            end += 1;
        }
        let start = rope.line_to_char(first);
        // **末行那個換行算段落的一部分**（量過）：vim 的句對象在段
        // 末連它一起取——`dis` 站在一段没有句末標點的話上，整段連換行一起没。
        let stop = match end < last {
            true => rope.line_to_char(end + 1),
            false => rope.len_chars(),
        };
        (start, stop.max(start))
    }

    fn sentence_object_span(&self, around: bool) -> motion::Span {
        self.sentence_span_at(self.sel.head(), around)
    }

    /// `mi s` / `ma s` around any character.
    pub(super) fn sentence_span_at(&self, head: usize, around: bool) -> motion::Span {
        let rope = self.current_buffer().rope();
        let head = head.min(rope.len_chars());
        // **一句話的邊界是段落，不是行**（照 vim）。取 `line_chars(rope, line)` 的
        // 話，一行没有句末標點的時候那一句就在換行處結束——vim 裏它跑到段落結束（`alpha beta, gamma delta` 換行 `xx` 同一段，
        // `das` 兩行一起没）。中文稿一段常常就是一行，所以這一條在那裏看不出來；
        // 英文草稿換行多就常撞。`scripts/oracle/vim_sweep.py` 的 `dis`/`das` 逐格
        // 對 nvim。
        let (start, stop) = self.paragraph_at(head);
        let chars: Vec<char> = rope.slice(start..stop).chars().collect();
        if chars.is_empty() {
            return motion::Span::Missed;
        }
        let at = (head.saturating_sub(start)).min(chars.len().saturating_sub(1));
        // **站在空白上，`is` 要的就是那一段空白**（同上，照 vim）。空白算前一句的
        // 尾巴的話，光標在 `First one.| Second one` 那個空格上按 `dis` 刪掉的是整句
        // `First one.`，而 vim 刪的是那一個空格。
        let starts = motion::sentence_starts(&chars);
        let mut at = at;
        if chars[at].is_whitespace() {
            let mut from = at;
            while from > 0 && chars[from - 1].is_whitespace() {
                from -= 1;
            }
            let mut end = at + 1;
            while end < chars.len() && chars[end].is_whitespace() {
                end += 1;
            }
            // Warning: **只有「兩句之間」那一段空白自成一段**。句子**裏面**的空格
            // （`alpha| beta`）照舊屬於那一句——vim 的說法是「a sentence, or the
            // white space between sentences」，而這一段空白是不是「之間」，問的是
            // 它後面緊接着的是不是一句的開頭。把任何空白都當成「之間」的話，
            // `alpha| beta` 上的 `dis` 只刪掉一個空格。
            let between = from > 0 && starts.contains(&end);
            if between {
                match around {
                    // **`as` 站在句間空白上就是「後面那一句的 `as`」**（逐格量過）：`First one.| Second one…` 上按 `das`，nvim 留
                    // 下 `First one. Third.`——那個空格還在，刪的是後面那一句連它
                    // 自己的尾巴。所以不在這裏另算一遍，把光標挪過去走同一條路：
                    // 「尾巴上没有空格就拿前面的」那條規矩纔跟着一起生效。
                    true => at = end,
                    false => {
                        let (anchor, head) =
                            (start + from, start + end.saturating_sub(1).max(from));
                        return motion::Span::Over {
                            anchor,
                            head: head.max(anchor),
                        };
                    }
                }
            }
        }
        // **段首那一段空白屬於第一句**（量過）：`starts[0]` 是第一個非空白，所以
        // 光標站在它前面的時候没有哪一句「開始得比它早」。回 `Missed` 的話，
        // `  he said…` 開頭兩格上按 `dis` 什麼都不發生，而 vim 取的是整句（連那兩格
        // 空白）。
        let which = starts.iter().rposition(|&s| s <= at).unwrap_or(0);
        let mut from = match which {
            0 => 0,
            n => starts[n],
        };
        let to = starts.get(which + 1).copied().unwrap_or(chars.len());
        let mut end = to;
        match around {
            // `as`：連句末那一段空白。Warning: 中文句子之間没有空白，所以這一支在中文裏和
            // `is` 拿到同一段——vim 那條規矩在没有空白的文字裏的自然結果，不是算錯。
            // 後面没有空白就取前面的，同 `aw`。
            true => {
                if end == to && to == from {
                    return motion::Span::Missed;
                }
                // Warning: **句末那一段空白裏不算換行**（量過）。
                // `as` 要的是「這一句連着它後面那一段空白」，而行末那個換行屬於
                // 下一行，不是這一句的尾巴：`…here. |Third.\nxx` 上按 `das`，nvim
                // 刪的是 ` Third.`（連**前面**那個空格），換行留着。
                // The paragraph's last line break is not taken either; see `is`.
                while end > from && chars[end - 1] == '\n' {
                    end -= 1;
                }
                let trails = end > from && chars[end - 1].is_whitespace() && chars[end - 1] != '\n';
                if !trails {
                    while from > 0 && chars[from - 1].is_whitespace() && chars[from - 1] != '\n' {
                        from -= 1;
                    }
                }
            }
            // `is`：句子本身，句末那一段空白不要。
            //
            // Warning: **No line break, not even the paragraph's last**. vim's
            // `dis` removes it when the sentence fills its lines — but that is
            // vim's operator turning linewise (`:h exclusive-linewise`), not the
            // object: `One. Two.` then a blank line, `dis` on `Two` keeps the
            // break, and helix-keymap `mis` must not show it selected. The
            // linewise rule lives where vim keeps it, with the operator
            // (`keys.rs`, the object path).
            false => {
                while end > from && chars[end - 1].is_whitespace() {
                    end -= 1;
                }
            }
        }
        let (anchor, head) = (start + from, start + end.saturating_sub(1).max(from));
        motion::Span::Over {
            anchor,
            head: head.max(anchor),
        }
    }

    /// **`mi u`/`ma u` — the clause the caret is in**: the run
    /// between two punctuation marks ([`motion::ends_a_clause`]), within the
    /// paragraph, so a hard-wrapped English clause crosses its line breaks.
    ///
    /// `mi u` trims the blanks off both ends. `ma u` adds the marks that end
    /// it (`。」`, `?!`) and the spaces after them. A caret on a mark belongs to
    /// the clause that mark ends, as a full stop belongs to its sentence; with
    /// nothing before it (a paragraph opening on 「), to the one after.
    fn clause_object_span(&self, around: bool) -> motion::Span {
        self.clause_span_at(self.sel.head(), around)
    }

    /// `mi u` / `ma u` around any character.
    pub(super) fn clause_span_at(&self, head: usize, around: bool) -> motion::Span {
        let rope = self.current_buffer().rope();
        let head = head.min(rope.len_chars());
        let (start, stop) = self.paragraph_at(head);
        let chars: Vec<char> = rope.slice(start..stop).chars().collect();
        if chars.is_empty() {
            return motion::Span::Missed;
        }
        let ends = |i: usize| motion::ends_a_clause(&chars, i);
        let mut at = head.saturating_sub(start).min(chars.len() - 1);
        if ends(at) {
            // Back over the marks to the clause they end, if there is one.
            let mut back = at;
            while back > 0 && ends(back) {
                back -= 1;
            }
            match ends(back) {
                false => at = back,
                true => {
                    while at < chars.len() && ends(at) {
                        at += 1;
                    }
                    if at == chars.len() {
                        return motion::Span::Missed;
                    }
                }
            }
        }
        let mut from = at;
        while from > 0 && !ends(from - 1) {
            from -= 1;
        }
        let mut to = at + 1;
        while to < chars.len() && !ends(to) {
            to += 1;
        }
        while from < to && chars[from].is_whitespace() {
            from += 1;
        }
        let mut end = to;
        while end > from && chars[end - 1].is_whitespace() {
            end -= 1;
        }
        if from == end {
            return motion::Span::Missed;
        }
        // Warning: **never a line break**, the lesson `mis` taught (see `is`).
        let blank = |i: usize| chars[i].is_whitespace() && chars[i] != '\n';
        if around && to < chars.len() {
            end = to;
            while end < chars.len() && ends(end) {
                end += 1;
            }
            while end < chars.len() && blank(end) {
                end += 1;
            }
        }
        let (anchor, head) = (start + from, start + end - 1);
        motion::Span::Over {
            anchor,
            head: head.max(anchor),
        }
    }

    /// 光標底下那個**段落**（vim 的 `dip`/`dap`，B5）。
    ///
    /// 一段是「上下都被空行夾着的那幾行」，而光標停在空行上時，那一段**就是
    /// 那幾個空行**——vim 自己的規矩，也是 `dap` 在段與段之間按下去能把多餘的
    /// 空行收掉的原因。
    ///
    /// `around` ＝ `ap`：再加它**下面**那一段空行；下面没有就取上面的。
    /// Warning: 少了這一條，`dap` 會在原地留下一個洞——段落走了，夾着它的兩個空行併
    /// 成一個更大的空當，而 `dap` 讀起來應該是「這一段整個不見了」。
    ///
    /// Warning: **整行，不是一段字符**——區間從頭一行的行首一直到末一行的**換行**，
    /// 那個換行**在裏面**。helix 也是這樣（`textobject.rs` 末尾兩行：`anchor`
    /// 與 `head` 都是 `line_to_char`，也就是行首到行首），而它是對的：少了那個
    /// 換行，`mip` 之後按 `d` 會取走那幾行的正文卻把空行留下，原地多出一個洞。
    fn paragraph_span(&self, around: bool) -> motion::Span {
        let rope = self.current_buffer().rope();
        let here = rope.char_to_line(self.sel.head().min(rope.len_chars()));
        let last = motion::last_line(rope);
        let blank = |line: usize| rope.line(line).to_string().trim().is_empty();
        let same = blank(here);
        // 往兩頭走，走到「不是同一種行」爲止。
        let mut first = here;
        while first > 0 && blank(first - 1) == same {
            first -= 1;
        }
        let mut end = here;
        while end < last && blank(end + 1) == same {
            end += 1;
        }
        if around {
            // 下面那一段異類；没有就換上面那一段。
            let mut after = end;
            while after < last && blank(after + 1) != same {
                after += 1;
            }
            match after > end {
                true => end = after,
                false => {
                    while first > 0 && blank(first - 1) != same {
                        first -= 1;
                    }
                }
            }
        }
        // 末一行的換行本身；没有換行（檔尾没有空行結尾）就退到最後一個字。
        let tail = match end < last {
            true => rope.line_to_char(end + 1).saturating_sub(1),
            false => motion::line_last(rope, rope.line_to_char(end)),
        };
        motion::Span::Over {
            anchor: rope.line_to_char(first),
            head: tail,
        }
    }

    /// **vim's `ip` and `ap` after an operator** (`current_par`), `count`
    /// of them ([`vim_paragraph_lines`]): whole lines, the last one's break
    /// in it. Missed when the count runs off the file: `2dap` on the last
    /// paragraph, or `dap` on the blank lines that end it, takes nothing.
    fn vim_paragraph_span(&self, around: bool, count: usize) -> motion::Span {
        let rope = self.current_buffer().rope();
        let here = rope.char_to_line(self.sel.head().min(rope.len_chars()));
        let Some((first, end)) = vim_paragraph_lines(rope, here as isize, around, count) else {
            return motion::Span::Missed;
        };
        let (first, end) = (first as usize, end as usize);
        let tail = match end < motion::last_line(rope) {
            true => rope.line_to_char(end + 1).saturating_sub(1),
            false => motion::line_last(rope, rope.line_to_char(end)),
        };
        motion::Span::Over {
            anchor: rope.line_to_char(first),
            head: tail,
        }
    }

    /// 光標底下那個**詞**（`mi w`/`ma w`）。vim 的 keymap 走
    /// [`Self::vim_word_object`]，下面這一套是 helix 那一頭的。
    ///
    /// `around` ＝ vim 的 `aw`：詞本身，再加它後面那一段空白；後面没有空白就取
    /// 它前面的，這是 vim 自己的規矩，也是 `daw` 讀起來「整個詞連着那道縫一起
    /// 没了」的原因。
    ///
    /// Warning: 用的是走 `w`/`e` 的那一份分詞（`motion::line_words`），**不是**
    /// `segment_line`——那一支只交漢字，標點與拉丁文一個都不交，而 `ciw` 最常
    /// 按在一個拉丁詞上（`delete_selection` 這種）。
    ///
    /// Warning: **粒度跟着 `w` 走，不寫死**。寫死成 `Grain::Coarse` 而 `w`/`b` 問的是
    /// `word_grain()` 的話，同一個編輯器對「詞」有兩個答案：「今天天氣很好」按 `diw`
    /// 刪掉六個字，按 `w` 卻走三步——`diw` 要聽中文分詞器的。`coarse` 為真的是 `iW`，
    /// 那個一律粗。
    ///
    /// Warning: **`aw` 在中文裏會退化成 `iw`**：它取的是「詞加它後面那段空白」，而中文詞之間
    /// 没有空白，於是 `daw` 和 `diw` 拿到同一段。這是 vim 那條規矩在中文裏的自然結果，
    /// 不是這一支算錯了。
    fn word_object_span(&self, around: bool, big: bool, count: usize) -> motion::Span {
        // vim's keymap walks vim's own `current_word`; the Visual reading
        // takes the object up to and including where that walk ends.
        if self.keymap_rules().vim_text_objects {
            return match self.vim_word_object(around, big, count) {
                Ok(VimWordObject { start, end, .. }) => motion::Span::Over {
                    anchor: start.min(end),
                    head: start.max(end),
                },
                Err(_) => motion::Span::Missed,
            };
        }
        let rope = self.current_buffer().rope().clone();
        let line = rope.char_to_line(self.sel.head().min(rope.len_chars()));
        let start = rope.line_to_char(line);
        // Warning: **`iW` 是 `Grain::Big`，不是 `Grain::Coarse`**（從 nvim 神諭上量過）。
        // 兩個名字裏都有一個「粗」字，而它們是兩條規
        // 矩：`Big` 是「一串非空白」（vim 的 `W`），`Coarse` 是「一次一類」
        // （`e` 的規矩，標點自成一段）。挑錯的話 `diW` 站在 `(no, yes)` 的 `(` 上只
        // 刪掉一個括號，而 vim 刪 `(no,`。
        //
        // 詞**動作**那一頭是 `select_word_forward` 的 `big`，`W` 和 `iW` 同一個答案。
        let grain = match big {
            true => crate::motion::Grain::Big,
            false => self.word_grain(),
        };
        let words = crate::motion::line_words(&rope, line, grain, self.segmenter.as_ref());
        let here = words
            .iter()
            .find(|&&(a, b)| (a..b).contains(&self.sel.head()))
            .copied();
        let Some((from, to)) = here.or_else(|| {
            // **停在空白上的時候，那一串空白就是「詞」**——vim 的規矩，而這裏
            // 特別要緊：`w` 走完光標正停在詞後面那個空格上（本編輯器的 `w` 連
            // 着邊界一起取），於是 `wdiw` 是最順手的一按。`aw` 在空白上再連下
            // 一個詞，也是 vim 的。
            let line_end = start + crate::zong::line_chars(&rope, line).len();
            if self.sel.head() >= line_end || !rope.char(self.sel.head()).is_whitespace() {
                return None;
            }
            let mut a = self.sel.head();
            while a > start && rope.char(a - 1).is_whitespace() {
                a -= 1;
            }
            // Warning: **`aw` 那一串空白跨得過一個換行，`iw` 跨不過**（從 nvim 神諭上
            // 量過）。`ab␣␣` ⏎ `cd ef` 上光標停在行末那個空格，
            // `daw` 刪掉 `␣␣⏎cd` 而 `diw` 只刪掉 `␣␣`。
            //
            // Warning: **至多一個換行。** 下一行要是空的（`ab␣␣` ⏎ ⏎ `cd`），vim
            // 停在那裏——空行在它眼裏自成一個「詞」，不歸這一串空白。
            let mut b = self.sel.head();
            let mut crossed = false;
            while b < rope.len_chars() {
                match rope.char(b) {
                    '\n' if around && !crossed => crossed = true,
                    '\n' => break,
                    c if c.is_whitespace() => {}
                    _ => break,
                }
                b += 1;
            }
            if around {
                // 跟着的那個詞可能在下一行上，所以問的是 `b` 落在哪一行。
                let bline = rope.char_to_line(b.min(rope.len_chars()));
                let ahead = match bline == line {
                    true => words.clone(),
                    false => {
                        crate::motion::line_words(&rope, bline, grain, self.segmenter.as_ref())
                    }
                };
                if let Some(&(_, end)) = ahead.iter().find(|&&(s, _)| s >= b) {
                    b = end;
                }
            }
            Some((a, b))
        }) else {
            return motion::Span::Missed;
        };
        // 空白那一支已經把 `around` 算進去了，下面那一段只管詞本身。
        // Warning: **原來那個 `around` 還要用**：數目那一段每多要一個單位都要知道
        // 這是 `iw` 還是 `aw`，而這裏把它壓成了 `false`。
        let asked_around = around;
        let around = around && here.is_some();
        let (mut a, mut b) = (from, to.saturating_sub(1).max(from));
        let line_end = start + crate::zong::line_chars(&rope, line).len();
        // 這一趟有没有把後面那道縫吃進去——「没有就改取前面那一道」那條退路要
        // 等整個對象取完了纔問一次（見下面）。
        let mut ate_trailing = false;
        if around {
            let mut at = to;
            while at < line_end && rope.char(at).is_whitespace() {
                at += 1;
            }
            if at > to {
                b = at.saturating_sub(1);
                ate_trailing = true;
            }
        }
        // **數目：再要幾個單位**（從 nvim 神諭上量過）。
        //
        // vim 的 `2iw` 是「兩個單位」，而單位在**詞**和**空白**之間交替——所以
        // `he said` 上的 `d2iw` 刪掉 `he ` 而不是 `he`。`2aw` 數的是兩個「詞 ＋
        // 它後面那道縫」，上面那一段已經替第一個算過了。
        //
        // Warning: **要不夠就一個都不取**（問過 nvim）。`one two` 上 `d9iw` 在 vim 裏
        // **整行不動**——數目湊不齊，整個對象就不成立。「有多少取多少」會把一行清空，
        // 常識的猜法「取到有的為止」是錯的。
        let mut taken = 1;
        while taken < count {
            // Warning: **換行不算一個單位，跨過去就是了**（從 nvim 神諭上量過）。
            // `ab cd;` ⏎ `ef gh` 上光標停在 `;`，vim 的 `d2iw` 刪掉 `;⏎ef`——兩個
            // 單位是 `;` 和 `ef`，中間那個換行是**被圈進來的**，不是第二個。撞上行尾
            // 就 `Missed` 的話，跨行的數目一格都不走。
            let mut at = b + 1;
            if at < rope.len_chars() && rope.char(at) == '\n' {
                at += 1;
            }
            if at >= rope.len_chars() {
                return motion::Span::Missed;
            }
            // 單位可能落在下一行上，所以每一趟都問「`at` 在哪一行」。
            let at_line = rope.char_to_line(at);
            let at_end = rope.line_to_char(at_line) + crate::zong::line_chars(&rope, at_line).len();
            let ahead = match at_line == line {
                true => words.clone(),
                false => crate::motion::line_words(&rope, at_line, grain, self.segmenter.as_ref()),
            };
            let mut end = match rope.char(at).is_whitespace() {
                true => {
                    let mut e = at;
                    while e < at_end && rope.char(e).is_whitespace() {
                        e += 1;
                    }
                    e
                }
                false => match ahead.iter().find(|&&(s, e)| (s..e).contains(&at)) {
                    Some(&(_, e)) => e,
                    None => return motion::Span::Missed,
                },
            };
            // **`aw` 的一個單位是一個詞連着它旁邊那道縫。** 從詞起就往後帶縫，
            // 從縫起就往後帶詞——後者正是光標停在空白上那一種（`d2aw` 在
            // `  he said` 的行首：兩個單位是 `  he` 和 ` said`）。
            if asked_around {
                match rope.char(at).is_whitespace() {
                    true => {
                        if let Some(&(_, e)) = ahead.iter().find(|&&(s, _)| s >= end) {
                            end = e;
                        }
                        ate_trailing = false;
                    }
                    false => {
                        let was = end;
                        while end < at_end && rope.char(end).is_whitespace() {
                            end += 1;
                        }
                        ate_trailing = end > was;
                    }
                }
            }
            b = end.saturating_sub(1).max(b);
            taken += 1;
        }
        // **「後面没有縫就取前面那一道」問的是整個對象，不是每一個單位**
        //（從神諭上量過）。`alpha beta, gamma` 上 `2aw` 站在
        // `beta` 的頭上，vim 刪的是 `beta, `——第一個單位後面確實没有縫（跟着的是
        // 逗號），可第二個有，所以那條退路一次都不該走。逐個單位問的話就多吞了
        // `alpha` 後面那個空格。
        if around && !ate_trailing {
            while a > start && rope.char(a - 1).is_whitespace() {
                a -= 1;
            }
        }
        motion::Span::Over {
            anchor: a,
            head: b.max(a),
        }
    }

    /// **vim's `iw`/`aw`/`iW`/`aW`**, step for step as vim's `current_word`
    /// walks them, over this editor's words.
    ///
    /// The units alternate between a word and the white space after it, and
    /// **an empty line is a unit of its own**: `daw` on an empty line takes
    /// it and the next line's first word, `d2iw` there takes the line and
    /// the next line's indent. The walk is vim's (`back_in_line`,
    /// `end_word`, `fwd_word`, `incl`); only the classes are this editor's —
    /// a word is one of [`crate::motion::line_words`], so 中文 splits where
    /// `w` stops, as everywhere else.
    ///
    /// `Err` when the object cannot be made, the count included: vim takes
    /// nothing at all then, and its cursor stays where the walk stopped,
    /// which the `Err` holds.
    pub(super) fn vim_word_object(
        &self,
        around: bool,
        big: bool,
        count: usize,
    ) -> Result<VimWordObject, usize> {
        let rope = self.current_buffer().rope();
        let grain = match big {
            true => crate::motion::Grain::Big,
            false => self.word_grain(),
        };
        let mut w = VimWalker::new(rope, grain, self.segmenter.as_ref(), self.sel.head());
        w.back_in_line();
        let mut start = w.p;
        let mut include_white = false;
        let mut inclusive = true;
        if (w.cls() == 0) == around {
            if !w.end_word() {
                return Err(w.p);
            }
        } else {
            w.fwd_word();
            match w.col0() {
                true => {
                    w.decl();
                }
                false => {
                    w.oneleft();
                }
            }
            include_white = around;
        }
        for left in (1..count.max(1)).rev() {
            inclusive = true;
            if w.incl() == -1 {
                return Err(w.p);
            }
            if around != (w.cls() == 0) {
                if !w.fwd_word() && left > 1 {
                    return Err(w.p);
                }
                // Past a line's end the unit stops before the next line's
                // first character.
                if !w.oneleft() {
                    inclusive = false;
                }
            } else if !w.end_word() {
                return Err(w.p);
            }
        }
        // No white space after the word: take the white space before it,
        // but never a line's indent.
        if include_white && (w.cls() != 0 || (w.col0() && !inclusive)) {
            let end = w.p;
            w.p = start;
            if w.oneleft() {
                w.back_in_line();
                if w.cls() == 0 && !w.col0() {
                    start = w.p;
                }
            }
            w.p = end;
        }
        Ok(VimWordObject {
            start,
            end: w.p,
            inclusive,
        })
    }

    /// Wrap the selection in the pair named by `c` (`ms`).
    pub(super) fn surround_add(&mut self, c: char) {
        if self.refuse_readonly() {
            return;
        }
        if self.keymap_rules().vim_surround {
            return self.vim_surround_add(c);
        }
        // Any character wraps as a pair of itself (helix's `surround_add`): `ms*` makes `*斜*`, `ms~` half of a strikethrough.
        let (open, close) = pair_of(c).unwrap_or((c, c));
        self.surround_with(&open.to_string(), &close.to_string());
    }

    /// **`ms` then `Enter`: the selection on lines of its own** (helix's
    /// `surround_add`) — a line break before and after it, in the
    /// file's own ending (`\r\n` in a CRLF file).
    pub(super) fn surround_with_lines(&mut self) {
        if self.refuse_readonly() {
            return;
        }
        let ending = self.current_buffer().ending();
        self.surround_with(ending, ending);
    }

    pub(super) fn surround_with(&mut self, open: &str, close: &str) {
        let (start, end) = self.selection();
        let end = end.max(start);
        // vim's `u` after vim-surround's put goes back to where the text
        // wrapped begins.
        match self.keymap_rules().vim_surround {
            true => self.snapshot_returning_to(start),
            false => self.snapshot(),
        }
        let done = {
            let buffer = self.current_buffer_mut();
            // The closer first, so writing it cannot shift the opener.
            buffer
                .insert(end, close)
                .and_then(|()| buffer.insert(start, open))
        };
        if !self.applied(done) {
            return;
        }
        self.sel.set_anchor(start);
        // The wrapped text plus its two marks runs `start ..= end + 1` for a
        // one-character mark, and the head sits on the last grapheme of it —
        // not one past. At `end + 2` the character *after* the closing mark was
        // inside the selection, so `ms(` then `d` took one more than the
        // highlight showed. A longer mark (a CRLF line break) moves it on.
        let marks = open.chars().count() + close.chars().count();
        self.sel.set_head(end + marks - 1);
        // vim-surround ends its put with `` `[ ``: the caret on the opener,
        // and `` `] `` on the closer, the last character it put.
        if self.keymap_rules().vim_surround {
            self.sel.set_head(start);
            self.current_buffer_mut()
                .set_change_span(start, end + marks - 1);
        }
        self.clamp_cursor();
    }

    /// **The Markdown marks around the caret, both sides** —
    /// `(outer start, inner start, inner end, outer end)`, half-open ends.
    ///
    /// A mark is a run on each side (`**` two, `](網址)` a stretch), and `mdk`
    /// takes the two runs between outer and inner.
    ///
    /// Warning: **It does not answer `mdm`**: `m` is the nearest pair only, so
    /// `mdm` on `[字](網址)` takes only `[` and `]` and leaves `字(網址)`, as
    /// helix's does, and `mdk` takes the link.
    pub(super) fn markup_around_the_cursor(&self) -> Option<(usize, usize, usize, usize)> {
        match (
            self.markup_object_span(true),
            self.markup_object_span(false),
        ) {
            (
                motion::Span::Over {
                    anchor: out,
                    head: out_end,
                },
                motion::Span::Over {
                    anchor: inn,
                    head: inn_end,
                },
            ) if out < inn || out_end > inn_end => Some((out, inn, inn_end + 1, out_end + 1)),
            // The same width both ways: this construct has no marks to take.
            _ => None,
        }
    }

    /// Remove the innermost pair around the cursor (`md`).
    ///
    /// Warning: **markdown 的標記也算一對**。`PAIRS` 裏只有括號和引號，而這是一部
    /// 以 markdown 為主的編輯器——要把 `**一句話**` 的星號去掉、字留下，不該要四步
    /// 八鍵（`mik` 複製、`mak` 選中、`R` 貼回去）。
    ///
    /// `*斜*`、`**粗**`、`~~刪~~`、`==標==`、`[字](網址)`、`[[條目]]` 都是三個鍵。
    /// 腳註與註釋同理（凡是 `ma k` 與 `mi k` 答得不一樣的構造）。
    /// `which` 說拆哪一種：**`m` ＝ 最內層那一對**，別的字符 ＝ 只拆那一種。
    ///
    /// Warning: **它吃一個字符**，同 helix 的 `surround_delete`（`commands.rs`：
    /// `Some('m') => None, // m selects the closest surround pair`）——同一個鍵在兩個
    /// 編輯器裏要是同一件事：vim 和 helix 都對齊，不讓人意外。vim 的 `ds(` 於是一行表
    /// 映得過來：`md` 正好在等那個字符。
    /// The two characters of the innermost bracket or quote pair around the
    /// caret — what `m` names in `mi`, `md` and `mr`.
    fn nearest_pair_chars(&self) -> Option<(char, char)> {
        let (open, _) = self.innermost_pair()?;
        pair_of(self.current_buffer().rope().char(open))
    }

    /// What `md` *which* would take off at the primary selection:
    /// `(outer start, inner start, inner end, outer end)`.
    ///
    /// `m` the nearest pair and `k` the Markdown marks, as in `mi` — not
    /// whichever of the two is nearer.
    pub(super) fn pair_to_take_off(
        &self,
        which: char,
        count: usize,
    ) -> Option<(usize, usize, usize, usize)> {
        if self.keymap_rules().vim_surround {
            return self.vim_pair_to_take_off(which, count);
        }
        if which == 'k' {
            // Marks rarely nest, and a count is not theirs to read.
            return self.markup_around_the_cursor();
        }
        self.pair_to_change(which, count)
            .map(|(open, close)| (open, open + 1, close, close + 1))
    }

    /// The pair `md`/`mr` act on: the two characters' positions — the
    /// innermost, or with a count that many pairs out (helix's `2md(`). `m` counts pairs of any kind, a bracket its own kind. Two of
    /// the same character do not nest, so a count above one finds nothing.
    pub(super) fn pair_to_change(&self, from: char, count: usize) -> Option<(usize, usize)> {
        let rope = self.current_buffer().rope();
        let here = self.sel.head();
        let mut found = match from {
            // **`m` ＝ 最內層那一對**，同 helix（`surround_replace` 那一支也認它），
            // 所以 `mrm[` 有反應。
            'm' => self.innermost_pair_at(here),
            // Warning: **一個鍵管一族括號**。取對象那條路（`mi(`/`di(`）走的是
            // `pair_family`——按 `(` 找得到 `（）`，按 `[` 連 `「」`【】一起找。這一支
            // 逐字符精確的話，`md(` 在 `（甲乙）` 上答「外面没有成對的符號」，而 `mi(`
            // 選得中；vim 的 `ds[` 在中文稿子上同理。同族套着的時候取最裏面那一對，同 `pair_span`。
            //
            // **A quote is found the way `mi"` finds it**: with the caret on a
            // quote mark, vim's rule of counting the line's quotes from its
            // start says which pair it belongs to. Nearest-before-and-after
            // would pair the caret's own quote with the next one (`say "a" and
            // "b"`, `md"` on the second `"` would give `say "a and b"`). helix
            // refuses there in prose; this follows `mi"` instead. Only a pair around the caret: `md` never reaches
            // ahead.
            ch => super::pair_family(ch)
                .into_iter()
                .filter_map(|(open, close)| match open == close {
                    true => {
                        super::quoted(rope, here, open).filter(|&(a, b)| a <= here && here <= b)
                    }
                    false => surrounding(rope, here, open, close),
                })
                .max_by_key(|&(open, _)| open),
        }?;
        if count > 1 && rope.char(found.0) == rope.char(found.1) {
            // helix's `2md"`: the second quote out on each side.
            return match self.keymap_rules().vim_text_objects {
                true => None,
                false => super::nth_quotes_out(rope, here, rope.char(found.0), count),
            };
        }
        for _ in 1..count {
            let (open, _) = found;
            // One level out, never a sibling, and across the key's family.
            let kinds = match from {
                'm' => PAIRS.to_vec(),
                ch => super::pair_family(ch),
            };
            found = super::next_pair_out(rope, open, &kinds)?;
        }
        Some(found)
    }

    /// **Before `md`/`mr` touch several selections, every one must have its
    /// own pair** (helix's `get_surround_pos`). Two cursors inside
    /// the same pair would otherwise take it off twice — the second time
    /// taking the pair outside it — so, as helix does, the command is refused
    /// whole: when a cursor has no pair, and when two share one. Returns
    /// whether to go ahead; with one selection it always does.
    pub(super) fn every_selection_has_its_own_pair(&mut self, pending: Pending, c: char) -> bool {
        if !self.sel.is_plural() {
            return true;
        }
        let count = self.pair_count();
        let pair_of_one = |e: &Self| match pending {
            Pending::SurroundOff => e.pair_to_take_off(c, count).map(|(a, _, _, d)| (a, d)),
            Pending::SurroundTo(from) => e.pair_to_replace(from, count).map(|(a, _, _, d)| (a, d)),
            _ => Some((0, 0)),
        };
        if !matches!(pending, Pending::SurroundOff | Pending::SurroundTo(_)) {
            return true;
        }
        let was = self.sel.clone();
        let mut found = Vec::with_capacity(was.len());
        for one in was.iter() {
            self.sel = crate::selection::Selections::one(*one);
            found.push(pair_of_one(self));
        }
        self.sel = was;
        if found.iter().any(Option::is_none) {
            self.status = say!("edit.no-pair-to-delete");
            return false;
        }
        let mut pairs: Vec<_> = found.into_iter().flatten().collect();
        pairs.sort_unstable();
        if pairs.windows(2).any(|w| w[0] == w[1]) {
            self.status = say!("edit.one-pair-for-two-cursors");
            return false;
        }
        true
    }

    /// **`mr` shows the pair it found before asking what to change it to**
    /// (helix's `surround_replace`): after the first key the
    /// selection is the two characters of each pair, so the reader sees which
    /// pair the next key will change. The selection they had is set aside and
    /// comes back with the next key, whatever it is. No pair, or two cursors
    /// sharing one: said now, not after the second key.
    pub(super) fn show_the_pair_to_change(&mut self, from: char) {
        self.surround_shown = None;
        if !self.every_selection_has_its_own_pair(Pending::SurroundTo(from), from) {
            return;
        }
        let count = self.pair_count();
        let was = self.sel.clone();
        let primary = was.primary();
        let ranges: Vec<crate::selection::Range> = was.iter().copied().collect();
        let mut points = Vec::with_capacity(ranges.len() * 2);
        let mut which = 0;
        for one in &ranges {
            self.sel = crate::selection::Selections::one(*one);
            let Some((open, inn, inn_end, close_end)) = self.pair_to_replace(from, count) else {
                self.sel = was;
                self.status = match pair_of(from) {
                    Some((open, close)) => say!("edit.no-pair-around", open, close),
                    None => say!("edit.no-pair-to-delete"),
                };
                return;
            };
            if *one == primary {
                which = points.len();
            }
            points.push(crate::selection::Range::new(open, inn - 1));
            points.push(crate::selection::Range::new(inn_end, close_end - 1));
        }
        let mut shown = crate::selection::Selections::one(points[0]);
        shown.rebuild(points, which);
        self.sel = shown;
        self.surround_shown = Some(was);
        self.pending = Pending::SurroundTo(from);
    }

    /// The selection `mr` set aside, back — before its second key is read.
    pub(super) fn back_from_the_pair_shown(&mut self) {
        if !matches!(self.pending, Pending::SurroundTo(_)) {
            return;
        }
        if let Some(was) = self.surround_shown.take() {
            self.sel = was;
        }
    }

    pub(super) fn surround_delete(&mut self, which: char, count: usize) {
        if self.refuse_readonly() {
            return;
        }
        let Some((out, inn, inn_end, out_end)) = self.pair_to_take_off(which, count) else {
            self.status = say!("edit.no-pair-to-delete");
            return;
        };
        let vim = self.keymap_rules().vim_surround;
        match vim {
            true => self.snapshot_returning_to(out + 1),
            false => self.snapshot(),
        }
        let done = {
            let buffer = self.current_buffer_mut();
            // The closer first, so removing it cannot shift the opener.
            buffer
                .remove(inn_end..out_end)
                .and_then(|()| buffer.remove(out..inn))
        };
        if !self.applied(done) {
            return;
        }
        // **vim-surround puts the text back and ends on `` `[ ``**: the caret
        // where the opener stood, `` `] `` on the text's last character.
        if vim {
            let kept = inn_end - inn;
            self.current_buffer_mut()
                .set_change_span(out, out + kept.saturating_sub(1));
            self.set_cursor(out);
            self.clamp_cursor();
            return;
        }
        // **The selection goes through the two removals, both ends**, not
        // collapsed to its head (helix 25.07.1 keeps `bc` of `(bcd)` selected
        // after `md(`). The opener's length, not
        // one: `**` is two characters.
        let opener = inn - out;
        let closer = out_end - inn_end;
        let through = |p: usize| match p {
            p if p >= out_end => p - closer - opener,
            p if p >= inn_end => inn_end - opener,
            p if p >= inn => p - opener,
            p if p >= out => out,
            p => p,
        };
        let (anchor, head) = (through(self.sel.anchor()), through(self.sel.head()));
        self.sel.set_anchor(anchor);
        self.sel.set_head(head);
        self.clamp_cursor();
    }

    /// Swap the innermost pair around the cursor for another (`mr`).
    pub(super) fn surround_replace(&mut self, from: char, to: char, count: usize) {
        if self.refuse_readonly() {
            return;
        }
        if self.keymap_rules().vim_surround {
            return self.vim_surround_change(from, to, count);
        }
        let (new_open, new_close) = pair_of(to).unwrap_or((to, to));
        let Some((start, end)) = self.pair_to_change(from, count) else {
            let (open, close) = pair_of(from).unwrap_or((from, from));
            self.status = say!("edit.no-pair-around", open, close);
            return;
        };
        self.snapshot();
        let done = {
            let buffer = self.current_buffer_mut();
            // The closer first, so replacing it cannot shift the opener.
            buffer
                .replace(end..end + 1, &new_close.to_string())
                .and_then(|()| buffer.replace(start..start + 1, &new_open.to_string()))
        };
        if !self.applied(done) {
            return;
        }
        self.clamp_cursor();
    }

    /// The nearest pair of delimiters enclosing the cursor, whichever kind.
    fn innermost_pair(&self) -> Option<(usize, usize)> {
        self.innermost_pair_at(self.caret())
    }

    /// The innermost pair around `pos` whose halves differ: brackets, and
    /// quotes that open and close differently (“” 「」).
    ///
    /// Warning: **Not `"` `'` `` ` ``**: on `(don't go, it's fine)` `mdm` must
    /// not take the two apostrophes out. helix's closest-pair
    /// search looks at brackets only; a straight quote cannot say which side
    /// it is on, and in prose it is as often an apostrophe. `md"` names one
    /// when one is meant.
    fn innermost_pair_at(&self, pos: usize) -> Option<(usize, usize)> {
        let rope = self.current_buffer().rope();
        PAIRS
            .iter()
            .filter(|&&(open, close)| open != close)
            .filter_map(|&(open, close)| surrounding(rope, pos, open, close))
            .max_by_key(|&(start, _)| start)
    }

    /// **Forget the goal column `j` and `k` aim at**, so the next one works it out.
    ///
    /// Warning: **不就地算**：那是打字時最貴的一筆。一行四百萬字的稿子上，插入態
    /// 每按一個鍵 `on_insert_key` → `refresh_goal_column` → `wrap::position` →
    /// `line_rows_for_caret`，把**整行的字素走一遍**——合**每打一個字 75 毫秒**
    /// （1240 萬字的行按此推是 230 毫秒）。四十四處呼叫它，每一處都會付這一筆，而
    /// 開不開折行一樣貴。
    ///
    /// 不必算：`j`／`k` 那一支本來就寫着「没記過就現算一次」，而算完它自己記回去
    /// （[`Editor::move_row`] 那一段註釋說的正是這件事）。「忘掉」和就地算答案
    /// 一個字不變——中間没有別的東西動過光標，所以現算出來的就是這裏本來要算
    /// 的那一個——而那筆 O(行長) 挪到了**真按 `j` 的那一下**，付一次。
    ///
    /// 名字照舊叫 refresh：四十四個呼叫方要的本來就是「目標列現在不算數了」。
    pub(super) fn refresh_goal_column(&mut self) {
        self.sel.set_goal(None);
    }

    /// `j`/`k` inside a grid: the cell's own rows first, then the cell below.
    ///
    /// Answers whether it took the step, which inside a cell is **always**:
    /// a layer exists only in the dedicated grid, so there is no prose for
    /// the ordinary path to walk the caret out into, and the three answers
    /// are 「a row further down this cell」, 「the same column of the next
    /// record」 and 「stay where you are」.
    ///
    /// At the top layer the row is [`Self::move_cell_row`]'s job.
    fn step_grid_row(&mut self, up: bool, textual: bool) -> bool {
        if !self.table_here() || self.table_layer() != Layer::Inside {
            return false;
        }
        let Some((line, cell)) = self.cell_position() else {
            return false;
        };
        let Some((from, to)) = self.cell_here() else {
            return false;
        };
        // **Inside the cell first**: in Normal and Insert `hjkl` stay within
        // the cell, `j`/`k` go across cells vertically, and `hjkl` reach the
        // next logical or visual line within the cell.
        //
        // A cell has rows of its own; reading straight past them, one `j` in
        // a two-line field would go to the record below and the second line
        // would be unreachable. So `j`/`k` walk the
        // cell's rows and **fall out of it only at its last one** — which
        // leaves 「down a column」 exactly as it was for the one-line cells
        // that are nearly all of them.
        //
        // `textual` is the editor's own split, not a new rule: `j` walks the
        // rows on the screen and `gj` the rows of the file ([`Self::move_row`]).
        //
        // Warning: **the dedicated grid only** (`t t`, not `t b`/`t f`). Without
        // the pane there is no layer — [`Editor::table_layer`] answers
        // `Inside` for every level, because that is where the walls are — and
        // a table drawn into a document is part of it: `j` off its last row
        // walks into the paragraph underneath, which is what `t b` means.
        let grid = self.layers_here();
        let rows = match grid {
            true => self.cell_rows(from, to, cell, !textual),
            false => vec![(from, to)],
        };
        let into = match Self::row_of_the_cell(&rows, self.caret()) {
            Some((nth, column)) => {
                let next = match up {
                    true => nth.checked_sub(1),
                    false => (nth + 1 < rows.len()).then_some(nth + 1),
                };
                if let Some(next) = next {
                    let (a, b) = rows[next];
                    let last = match self.mode == Mode::Insert || b <= a {
                        true => b,
                        false => crate::motion::prev_grapheme(self.current_buffer().rope(), b),
                    };
                    self.move_head((a + column).min(last.max(a)));
                    return true;
                }
                column
            }
            // The caret is not on any row of this cell — nothing to carry
            // over, so step down the column from its near end.
            None => self.caret().saturating_sub(from),
        };
        let Some(want) = self.next_row(line, !up) else {
            // **The grid's last record keeps the caret**. Giving up here would
            // let the prose path take the key, which walks out of the bottom of
            // the table and drops the caret in column 1 of the row it has just
            // left — `j j` inside a cell would drift a column left. In the dedicated grid there is no
            // prose to walk into; drawn into a document there is, and that
            // way out stays open.
            return grid;
        };
        // **A row with fewer cells keeps the caret in its last one**. Giving
        // up when the row below has no column of that number would let the
        // generic vertical motion drop the caret on that row's closing `|` —
        // a place 全窗 says it never stands, drawn inside the cell, so nothing
        // would warn before the next keystroke.
        let width = self.row_cells(want).len();
        let landing = cell.min(width.saturating_sub(1));
        let span = self.cell_span(want, landing);
        let Some((a, b)) = span.map(|(a, b)| self.value_span(a, b)) else {
            return false;
        };
        // **And onto the row of that cell the reader is arriving at** — its
        // first coming down, its last going up. Landing always on the first
        // row would make `k` out of a cell and `j` back into it a different
        // place from where it started.
        let rows = self.cell_rows(a, b, landing, !textual);
        let (a, b) = match up {
            true => *rows.last().unwrap_or(&(a, b)),
            false => *rows.first().unwrap_or(&(a, b)),
        };
        // **Onto a character of that cell, not past its last one**. `b` is
        // the content's end, so a column walked down into a shorter cell would
        // park the caret on the space beside the wall rather than on the last
        // character.
        // Insert keeps the far end — that is where appending happens, and it
        // is the same split `on_this_line_under_vim` makes for a line.
        let last = match self.mode {
            crate::editor::Mode::Insert => b,
            _ => crate::motion::prev_grapheme(self.current_buffer().rope(), b).max(a),
        };
        self.move_head((a + into).min(last));
        true
    }

    /// Apply a horizontal motion, moving the head (extending if in select mode).
    pub(super) fn move_horizontal(&mut self, motion: fn(&ropey::Rope, usize) -> usize) {
        self.step_sideways(motion, None)
    }

    /// 同上，而且這一鍵在 `whichwrap` 裏有自己那個字母。
    ///
    /// `flag` ＝ vim 給這一鍵的那個字母（`h`、`l`、`<`、`>`）。`None` ＝ 這一步
    /// 永遠不跨行（命令行上的左右就是，那裏只有一行）。
    pub(super) fn step_sideways(
        &mut self,
        motion: fn(&ropey::Rope, usize) -> usize,
        flag: Option<char>,
    ) {
        let here = self.sel.head();
        let pos = motion(self.current_buffer().rope(), here);
        let forward = pos >= here;
        // What the key asked for, before any of the clamps below — the only
        // thing that tells 「the wall stopped me」 from 「I had one step left」.
        let asked = pos;
        // **The line break the writer typed inside a cell is not a wall**:
        // `l` goes past the LF in Normal mode. A record over several lines is several
        // *file* lines, so every clamp that keeps `h`/`l` on one line keeps
        // them on one of the cell's own written lines too — while the grid
        // draws those lines one under the other inside the one cell, which is
        // where the reader is looking. Taken before the three steps below, so
        // none of them ever sees the break; the walls are still the bound.
        if let Some(pos) = self.across_the_cells_own_break(here, pos, forward) {
            return self.move_head(pos);
        }
        // **Three steps, and the order is the whole of it**. Step clear of
        // what the table keeps off; *then* let the line clamp say whether
        // running off the end crosses to the next row or stops; *then* find a
        // place on whichever row that left us. With the first two only, the
        // clamp would put the caret back **on** the row's last wall — a place
        // 全窗 has no column for, which makes `window_at` scroll the cell
        // inside itself and draw `dog` as `<g`.
        let pos = self.past_what_a_table_keeps_off(pos, forward, Stepping::Caret);
        let pos = self.on_this_line_under_vim(pos, flag);
        // …and last of all the cell's own walls, when the keys are inside one.
        // It goes after `a_place_for_the_caret` and not before:
        // that one looks for somewhere the page really draws, and the place
        // it would find outside this cell is in the next one.
        let pos = self.a_place_for_the_caret(pos, forward);
        let at = self.in_the_cell(pos);
        self.move_head(at);
        // **到邊了說一句**（設計 §04）：「中層裏 `l` 撞到格子的右牆，狀態欄寫一行
        // 『這一格到頭了，`Tab` 去下一格』，別默默停住——讀的人就是這樣學會這個
        // 邊界的。」Only when the wall is what stopped
        // it: a step that merely *ends* on the last character has moved, and
        // saying so there would be a line printed on every other press.
        let walled_in = self
            .cell_walls()
            .is_some_and(|(from, to)| !(from..=to).contains(&asked));
        if at == here && walled_in {
            // **而兩頭是跨得出去的**：一步到了這一格的邊
            // 上就踏進隔壁那一格，與插入態的 ←／→ 逐字相同。走不了纔說那一句，
            // 那時是整張表的頭或尾。
            if self.step_into_the_next_cell(forward) {
                return;
            }
            self.status = match forward {
                true => say!("table.cell-ends-here"),
                false => say!("table.cell-starts-here"),
            };
        }
    }

    /// **vim 鍵位下 `h`/`l` 不出這一行**（`:h l`，照參考實現）。
    ///
    /// Warning: **要緊的是行末那一格坐不上去。** vim 的普通模式光標停不到換行符
    /// 上，而 helix 的規矩停得上去——照 helix 的話，在一行的最後一個字上按 `x`，
    /// 吃掉的是換行，兩行焊成一行。
    ///
    /// 跨行一併擋住，那也是 vim 自己的規矩（`whichwrap` 出廠不含 `<`、`>`）——
    /// **而讀者撥得開它**：`flag` 那個字母寫進 `[editor] which_wrap`
    /// 的話，這一步就跨得出去，落在 vim 落的那一格（往右是下一行的頭一個字，往
    /// 左是上一行的最後一個字，兩個都不是換行符本身）。
    /// helix 鍵位照舊：那一邊「走一頁」是有意的，記在上面 `h`/`l` 那一條。
    fn on_this_line_under_vim(&self, pos: usize, flag: Option<char>) -> usize {
        if !self.keymap_rules().caret_off_newline {
            return pos;
        }
        // Warning: **是「跨」不是「不攔」。** 直接放行會讓光標停在換行符上，而
        // `keep_off_the_newline` 下一刻就把它拉回來——那條規矩是對的（停在換行上
        // 一個 `x` 就把兩段接起來）。所以走的是底下那條落點規矩：一步落到下一段
        // 的第一個字，換行符本身從來不是終點。
        let across = match flag {
            // **没有自己那個字母的那一步，就是「順着文字讀下去」的那一鍵**，所以
            // 竪排下它跨：竪排的 `j`/`k` 走的是這一支（`keys.rs` 的竪排分支，經
            // `move_horizontal`），而竪排裏「一行」是一整段——攔在行內就是「`j`
            // 走到段尾停死，下一縱根本到不了」，同橫排那一側。
            None => self.layout() == yumete_cjk::Layout::Vertical,
            // **有字母的（`h`/`l`/`<`/`>`/`b`）歸 `whichwrap` 管，橫排竪排同一條
            // 規矩**。「竪排一律跨」是上面那一支的事；行文那一套下 vim 的 `h`/`l` 也落到
            // 這裏，一律跨的話 `h` 就從一段的頭一個字跳到上一段的末字——`which_wrap`
            // 空着也跳。
            Some(c) => self.which_wrap.contains(c),
        };
        let rope = self.current_buffer().rope();
        let here = self.sel.head();
        // **插入態坐得上行末那一格**。vim 的普通模式停不到換
        // 行符上，所以普通態的右邊界是**最後一個字**（`line_last`）；插入態不
        // 是——那一格正是打字的地方，一行的虛擬欄是 `len+1`。
        //
        // 兩態共用普通態那個界的話，vim 鍵位下插入態按 `→` 卡在最後一個字上——
        // 一行的末字就走不過去，多行檔裏 `→` 一步也前進不了，要退回普通態按 `a`。
        //
        // nvim --clean 實測（`abc`，插入態從第一欄起，按完插一個 `X` 看落點）：
        // 一下 `aXbc`、兩下 `abXc`、三下 `abcX`、四下還是 `abcX`——到行末停住，
        // 不跨行（出廠 `whichwrap` 不含 `]`）。下面那一段 `across` 管的正是跨不
        // 跨，所以這裏只要把界放對。
        let first = motion::line_start(rope, here);
        // Charwise Visual reaches the break too (nvim: `vlld`
        // at a line's end takes the break), as `keep_off_the_newline` allows.
        let last = match self.mode {
            crate::editor::Mode::Insert => motion::line_end(rope, here),
            _ if self.extend => motion::line_end(rope, here),
            _ => motion::line_last(rope, here),
        };
        if (first..=last).contains(&pos) {
            return pos;
        }
        if !across {
            return pos.clamp(first, last);
        }
        let line = rope.char_to_line(here);
        match pos > last {
            // 下一行的頭一個字。没有下一行就停在原地（vim 也停）。
            true => match line + 1 < rope.len_lines() {
                true => rope.line_to_char(line + 1),
                false => last,
            },
            // 上一行的最後一個字——`first - 1` 是上一行的換行符，`line_last`
            // 從那裏退到它前面那個字。
            false => match first > 0 {
                true => motion::line_last(rope, first - 1),
                false => first,
            },
        }
    }

    /// Step `at` clear of anything a table is keeping off the page, in the
    /// direction of travel, for a caret or for an edge ([`Stepping`], #379).
    ///
    /// **A step the reader cannot see is not a step**, and its converse:
    /// a character that owns a drawn column is a character every motion may
    /// stand on. Where the file's own padding comes off the page, `l` through
    /// a cell's trailing spaces would move the caret and nothing on the
    /// screen: still for four presses, then a jump of a column. What is not
    /// drawn is stepped straight over.
    ///
    /// Only what a table keeps — see [`Editor::cell_hidden_on_line`]. Markup
    /// hidden by 所見即所得 comes back for the caret, so walking into it is
    /// the point rather than a mistake.
    fn kept_off_on_line(&self, line: usize, what: Stepping) -> Vec<(usize, usize)> {
        let rope = self.current_buffer().rope();
        let mut hidden = self.cell_hidden_on_line(line);
        // **And the padding either side of a wall**. A `|` and the spaces
        // around it are three characters of the file drawn as one `┆`, and
        // the rule above decides each of the three on its own: the wall owns
        // that column, so it is a stop; the two spaces own none, so they are
        // not. Hiding all three would make `l` change column in one press while
        // the wall stays on the page unvisitable — the caret's file position
        // and its drawn position coming apart.
        // Warning: **A `|` table only.** There the separator is three characters of
        // the file — `space pipe space` — drawn as one `┆`. A delimited file's
        // separator is a single comma or tab, and its **empty cells sit at the
        // same offset as the separator after them** (`一,,木目`: the blank cell
        // and the second comma are both at 2), so hiding anything there costs
        // the one thing a table editor is most for — putting the caret in a
        // blank cell to fill it in.
        // **The pane is a different kind of thing**: `t o`, `t b`, `t f` are
        // about the text (content and separators, however drawn), and `t t` is
        // only about the content. So in 全窗 the wall is not an object at all —
        // the whole `space | space` stays off every motion, caret and edge
        // alike. At 全 it is text that happens to be drawn as a rule, and the
        // rule above applies: the `|` owns its column, the spaces do not.
        //
        // **A delimited file's separator counts too, in the pane**. The
        // warning above says 「a `|` table only」 because an empty cell in
        // `一,,木目` sits at the same offset as the comma after it; the `keep`
        // split below protects every cell's start outright, so that holds for
        // the other levels only. Leaving the comma a stop in the pane would
        // break its rule twice over: the caret would stand on a `┆`, and
        // `cell_position` would report the cell *before* it, so `select_span`'s
        // clamp would drag a forward `w` **backwards** (`lll` onto the comma,
        // then `w` back onto `t`).
        let pane = self.grid_has_the_pane();
        if pane && self.grid_is_drawn() && !self.grid_separator_is_a_pipe() {
            if let Some(Separator::Delimiter(d)) = self.table().map(|v| v.separator) {
                let text = crate::motion::line_text(rope, line);
                for (at, _) in text.chars().enumerate().filter(|&(_, c)| c == d) {
                    hidden.push((at, at + 1));
                }
            }
        }
        if (pane || what == Stepping::Caret)
            && self.grid_is_drawn()
            && self.grid_separator_is_a_pipe()
        {
            // Not the whole gap between two cell spans — `row_cells` reports
            // content only, so that gap also holds the cell's own padding, and
            // padding is the cell's (`cell_hidden_on_line` above already says
            // which of it is off the page). What the wall takes with it is
            // exactly the one space either side.
            let text = crate::motion::line_text(rope, line);
            let chars: Vec<char> = text.chars().collect();
            for at in crate::mdtable::pipes_from(&text, false) {
                let from = match at > 0 && chars[at - 1] == ' ' {
                    true => at - 1,
                    false => at,
                };
                let upto = match chars.get(at + 1) == Some(&' ') {
                    true => at + 2,
                    false => at + 1,
                };
                match pane {
                    true => hidden.push((from, upto)),
                    false => {
                        if from < at {
                            hidden.push((from, at));
                        }
                        if upto > at + 1 {
                            hidden.push((at + 1, upto));
                        }
                    }
                }
            }
            hidden.sort_unstable();
        }
        // **An empty cell keeps its one place**. `| one |  |` draws a cell
        // between the two walls, and `row_cells` reports it at a single offset
        // — one of the two spaces a wall takes with it. Hide that space and
        // the cell has no slot at all: `l` would run `one` → `three` and
        // column 2 would be unreachable from the keyboard,
        // which on a 拆分表 (four cells in five are empty) is most of the
        // table. Putting the caret in a blank cell to fill it in is the one
        // thing a table editor is most for, so no span may swallow the offset
        // a cell begins at.
        // **In Insert the cell's far end is kept too**. That offset is the
        // space beside the wall, which the pane hides — and it is also the one
        // place appending happens, so hidden, `→` in Insert could never reach
        // the end of a cell: it would step from the last character straight
        // into the next column. `step_grid_row` makes the same exception for
        // `j`/`k`.
        let appending = self.mode == crate::editor::Mode::Insert;
        let keep: Vec<usize> = self
            .row_cells(line)
            .into_iter()
            .flat_map(|(from, to)| match appending && to > from {
                true => vec![from, to],
                false => vec![from],
            })
            .collect();
        if !keep.is_empty() {
            let mut split = Vec::with_capacity(hidden.len());
            for (from, upto) in hidden {
                let mut at = from;
                for &slot in &keep {
                    if (at..upto).contains(&slot) {
                        if slot > at {
                            split.push((at, slot));
                        }
                        at = slot + 1;
                    }
                }
                if at < upto {
                    split.push((at, upto));
                }
            }
            hidden = split;
        }
        hidden
    }

    /// Step `at` clear of those spans, in the direction of travel.
    ///
    /// The answer may leave the line — forward off its end, or back past its
    /// start — and that is the caller's cue that this line has nowhere to
    /// stand that way ([`Self::a_place_for_the_caret`]).
    fn past_what_a_table_keeps_off(&self, at: usize, forward: bool, what: Stepping) -> usize {
        let rope = self.current_buffer().rope();
        let line = rope.char_to_line(at.min(rope.len_chars()));
        let start = rope.line_to_char(line);
        let hidden = self.kept_off_on_line(line, what);
        if hidden.is_empty() {
            return at;
        }
        // Spans do not overlap and there are a handful of them, so walking
        // them is a loop over the row's cells at worst.
        let mut at = at;
        while let Some(&(from, upto)) = hidden
            .iter()
            .find(|&&(from, upto)| (from..upto).contains(&(at.saturating_sub(start))))
        {
            match forward {
                true => at = start + upto,
                // The character *before* the span: its first is still hidden.
                // `start` itself is the answer 「nothing before this on the
                // line」, which the caller reads as 「look the other way」.
                false if from == 0 => return start.saturating_sub(1),
                false => at = start + from - 1,
            }
        }
        at
    }

    /// **Where the caret may actually stand**.
    ///
    /// The row's last wall is the case this exists for. `l` off the end of a
    /// cell steps clear of the wall's span and lands on the line's newline —
    /// a place 全窗 has no column for, so `window_at` would decide the cell
    /// must scroll inside itself and draw `dog` as `<g`, and a second `l`
    /// would go on to the next row: every row would cost one press that
    /// moved nothing and drew wrongly.
    ///
    /// Running out of places on this line is therefore not a reason to stand
    /// still: it is the end of the row, and the next row's first cell is
    /// where the key was going. The table's own rows bound that — walking out
    /// into the prose under a table is what `j` is for, and the pane has no
    /// prose at all.
    fn a_place_for_the_caret(&self, at: usize, forward: bool) -> usize {
        let rope = self.current_buffer().rope();
        let at = at.min(rope.len_chars());
        let line = rope.char_to_line(at);
        if self.kept_off_on_line(line, Stepping::Caret).is_empty() {
            return at;
        }
        // **The line's characters, not its terminator.** A caret left on the
        // newline is a caret the grid cannot place, which is the whole of the
        // fault above.
        let ends = |line: usize| {
            let start = rope.line_to_char(line);
            let mut last = crate::motion::line_last(rope, start);
            if last > start && last < rope.len_chars() && rope.char(last) == '\n' {
                last -= 1;
            }
            (start, last)
        };
        let (start, last) = ends(line);
        let here = at.clamp(start, last);
        let out = self.past_what_a_table_keeps_off(here, forward, Stepping::Caret);
        if (start..=last).contains(&out) {
            return out;
        }
        // Off the end of the row. The next one along, if it is still a row of
        // this table.
        let next = match forward {
            true => line + 1,
            false => line.checked_sub(1).unwrap_or(line),
        };
        let rows = self.table_row_span_at(line);
        let stays = next != line
            && rows.is_some_and(|(first, upto)| (first..=upto).contains(&next))
            && rows == self.table_row_span_at(next);
        if stays {
            let (from, to) = ends(next);
            let edge = match forward {
                true => from,
                false => to,
            };
            let out = self.past_what_a_table_keeps_off(edge, forward, Stepping::Caret);
            if (from..=to).contains(&out) {
                return out;
            }
        }
        // Nowhere onward: the nearest place back the way we came.
        let back = self.past_what_a_table_keeps_off(here, !forward, Stepping::Caret);
        match (start..=last).contains(&back) {
            true => back,
            false => here,
        }
    }
    /// Apply a vertical motion, preserving the goal column and moving the head.
    ///
    /// With soft wrap on, `j` and `k` step one *screen* row rather than one
    /// paragraph, because that is the row the reader is looking at: on a novel,
    /// where a paragraph is one line of several hundred characters, a logical
    /// `j` would jump a whole screen at a time.
    pub(super) fn move_vertical(&mut self, up: bool) {
        self.move_row(up, false);
    }

    /// Step one line **of the file** — a whole paragraph where a paragraph is
    /// one line — keeping the goal column: helix's `gj`/`gk`
    /// (`move_line_down`, 「textual (instead of visual) line」).
    pub(super) fn move_textual_line(&mut self, up: bool) {
        self.move_row(up, true);
    }

    /// **The page's measure** at `width`: what is hidden, folded, drawn and
    /// indented, as the renderer lays the rows out, so a key asking about
    /// rows and columns asks about the ones on the screen.
    pub(super) fn with_page_measure<R>(
        &self,
        width: usize,
        f: impl FnOnce(&ropey::Rope, crate::wrap::Measure) -> R,
    ) -> R {
        // The filler rows of a side-by-side view are rows `j`, `C-d` and `G`
        // walk past (#518); none outside one.
        let pads = |line: usize| self.diff_pads(width, line);
        let lead = self.diff_lead(width);
        self.with_bare_measure(width, |rope, m| f(rope, m.with_pads(&pads, lead)))
    }

    /// [`Self::with_page_measure`] without the filler rows: each line's own
    /// rows, which are what the filler rows are worked out from.
    pub(super) fn with_bare_measure<R>(
        &self,
        width: usize,
        f: impl FnOnce(&ropey::Rope, crate::wrap::Measure) -> R,
    ) -> R {
        let hide = |line: usize| self.hidden_on_line(line);
        let fold = |line: usize| self.line_is_folded(line);
        let drawn = |line: usize| self.drawn_on_line(line);
        let typed = |line: usize| self.typed_on_line(line);
        // A table row is one row (#275) — and `j` has to be walking the same
        // page the renderer drew, or it steps into a row that is not on the
        // screen.
        let flat = |line: usize| self.table_row_at(line);
        // 一行的前綴寬度索引：不折行的長行上，光標的列
        // 不必每動一下就把前面那一整段逐字素走一遍。
        let widths =
            |rope: &ropey::Rope, line: usize, span: usize| self.line_widths(rope, line, span);
        let rope = self.current_buffer().rope();
        let m = crate::wrap::Measure::new(width, &hide)
            .with_indent(self.paragraph_indent())
            .with_folds(&fold)
            .with_drawn(&drawn)
            .with_typed_drawn(&typed)
            .with_unwrapped(&flat)
            .with_widths(&widths)
            .with_version(self.current_buffer().id(), self.current_buffer().revision())
            .with_edit(self.current_buffer().edit())
            .with_open_line(self.open_line())
            .with_caret(self.caret_for_the_wrap());
        f(rope, m)
    }

    /// **Where vim's screen-line motions go** (`:h g0`): `0` the first
    /// character of the row the cursor is on, `^` its first non-blank, `$`
    /// its last, `m` the character half the text's width into it (or its
    /// last when the row is shorter). A row is a line when nothing wraps.
    pub(super) fn screen_row_target(&self, what: char) -> usize {
        let width = self.wrap_width().unwrap_or(crate::wrap::NO_WRAP);
        let half = self.wrap_width().or(self.wrap_width).unwrap_or(80) / 2;
        let head = self.sel.head();
        self.with_page_measure(width, |rope, m| {
            let head = head.min(rope.len_chars());
            let line = rope.char_to_line(head);
            let start = rope.line_to_char(line);
            let len = motion::line_text(rope, line).chars().count();
            let rows = crate::wrap::rows_of_line(rope, line, m);
            let col = head - start;
            let i = rows
                .partition_point(|&(s, _)| s <= col)
                .saturating_sub(1)
                .min(rows.len().saturating_sub(1));
            let (a, b) = rows.get(i).copied().unwrap_or((0, len));
            let (a, b) = (start + a.min(len), start + b.min(len));
            let last = b.saturating_sub(1).max(a);
            let blank = |c: char| matches!(c, ' ' | '\t' | '\u{3000}');
            match what {
                '0' => a,
                '^' => (a..b).find(|&at| !blank(rope.char(at))).unwrap_or(a),
                '$' => last,
                _ => {
                    let mut seen = 0;
                    (a..b)
                        .find(|&at| {
                            let here = seen;
                            seen += yumete_cjk::char_width(rope.char(at));
                            here >= half
                        })
                        .unwrap_or(last)
                }
            }
        })
    }

    /// vim's `g0`, `g^`, `gm` and `g$` as motions: `g$` with a count goes
    /// down that many screen rows less one first.
    pub(super) fn goto_screen_row(&mut self, what: char, count: usize) {
        if what == '$' {
            for _ in 1..count.max(1) {
                self.move_vertical(false);
            }
        }
        let at = self.screen_row_target(what);
        self.move_head(at);
        self.refresh_goal_column();
    }

    fn move_row(&mut self, up: bool, textual: bool) {
        // **In a grid, the column is the cell** (#357). The goal column is
        // worked out from the *document* — the text and the padding a `|`
        // table carries in it — while `t f` and `t t` draw a grid of their own
        // whose widths this side never sees. So `j` walked the document's
        // columns under a page laid out to different ones, and the caret
        // drifted between columns as it went down. Asked as 「the same cell,
        // the same way into it」 the question needs no widths at all, and it is
        // what a grid means by 「down」 anyway.
        if self.step_grid_row(up, textual) {
            return;
        }
        let (pos, goal) = {
            // With wrapping off a row is a paragraph, which is what `NO_WRAP`
            // gives — through this same code, so the two cases cannot answer
            // differently about what is off the page.
            let width = match textual {
                true => crate::wrap::NO_WRAP,
                false => self.wrap_width().unwrap_or(crate::wrap::NO_WRAP),
            };
            self.with_page_measure(width, |rope, m| {
                // Warning: **目標列現在在這一段自己身上**（#405）。没記過就現算一次——新長出來
                // 的選區、剛從別處跳過來的光標都會落到這一支上。
                //
                // Warning: **算完要記回去**：`j` 自己不叫 `refresh_goal_column`（那正是它保得住
                // 目標列的原因），所以這裏不記的話，下一次 `j` 又從**已經被壓到行尾的**那
                // 一列現算，連按兩下就再也回不到原來那一列了。
                let goal = self.sel.goal();
                let goal = goal.unwrap_or_else(|| self.standing_column(rope, self.sel.head(), m));
                let pos = match up {
                    true => crate::wrap::prev_row(rope, self.sel.head(), m, goal),
                    false => crate::wrap::next_row(rope, self.sel.head(), m, goal),
                };
                (pos, goal)
            })
        };
        // vim 鍵位下檔尾那條虛行到不了，所以瞄到那裏的 `j` 是一次失手——連目標
        // 列都不動（見 [`Editor::vim_cannot_reach`]）。
        if self.vim_cannot_reach(self.current_buffer().rope(), pos) {
            return;
        }
        // **Onto a closed fold, the column wanted is kept** on the fold's
        // first line (as nvim does). That line's text is off the page, so the
        // row alone would put the cursor at its end.
        let pos = {
            let rope = self.current_buffer().rope();
            let line = rope.char_to_line(pos.min(rope.len_chars()));
            match self.fold_head(line) {
                true => self.char_at_line_column(line, goal),
                false => pos,
            }
        };
        let remembered = self.sel.goal();
        self.sel.set_head(pos);
        if !self.extend {
            self.sel.set_anchor(pos);
        }
        // `set_head` 不動目標列，可是上面那一支可能是現算出來的——記回去。
        if remembered.is_none() {
            self.sel.set_goal(Some(goal));
        }
    }

    /// Move to the neighbouring 縱 in vertical layout: `left` steps to the next
    /// 縱 (drawn to the left, since 縱 stack leftward), otherwise to the
    /// previous one. `continuing` says the previous key was also a 縱 motion,
    /// in which case the goal slot is kept, so crossing a short paragraph does
    /// not drag the cursor permanently upwards.
    pub(super) fn move_zong_from(&mut self, left: bool, continuing: bool) {
        // The page is built here, from the same two answers the horizontal
        // side is built from — and it lives only as long as this block, which
        // is what lets the cursor be written after it.
        let (goal, pos) = {
            let hidden = |line: usize| self.markup_hidden_on_line(line);
            let folded = |line: usize| self.line_is_folded(line);
            let drawn = |line: usize| self.drawn_runs_on_line(line);
            let turned = |line: usize| self.line_is_table_row(line);
            let grid = self.grid_with(&hidden, &folded, &drawn, &turned);
            let rope = self.current_buffer().rope();
            // Warning: **目標格每一段各記一份**（同 `goal`）。一份記在 `Editor` 上的話，
            // 竪排下 N 段一起按 `h` 會一起瞄準主選區那一格。
            let goal = match continuing {
                true => self
                    .sel
                    .goal_slot()
                    .unwrap_or_else(|| zong::slot_of(rope, self.sel.head(), grid)),
                false => zong::slot_of(rope, self.sel.head(), grid),
            };
            let pos = if left {
                zong::next_zong(rope, self.sel.head(), grid, goal)
            } else {
                zong::prev_zong(rope, self.sel.head(), grid, goal)
            };
            (goal, pos)
        };
        // 同橫排：vim 鍵位下檔尾那條虛行到不了。
        if self.vim_cannot_reach(self.current_buffer().rope(), pos) {
            return;
        }
        self.sel.set_head(pos);
        if !self.extend {
            self.sel.set_anchor(pos);
        }
        self.sel.set_goal_slot(Some(goal));
        self.zong_motion = true;
    }

    /// Move the selection head to `pos`; collapse the selection unless select
    /// (extend) mode is active. Refreshes the goal column.
    pub(super) fn move_head(&mut self, pos: usize) {
        self.sel.set_head(pos);
        if !self.extend {
            self.sel.set_anchor(pos);
        }
        self.refresh_goal_column();
    }

    /// Put **both** ends where a motion says, unless it is extending.
    ///
    /// A motion that means 「take everything from here to there」 leaves the
    /// anchor where the caret was — that is a span whose `anchor` is the old
    /// position. One that knows what it is taking sets both ends itself. `e` is the second kind: the
    /// word it lands on begins somewhere, and beginning the selection at the
    /// old caret instead dragged the previous word's last character — and the
    /// punctuation between them — along with it (#304).
    pub(super) fn select_span(&mut self, from: usize, to: usize) {
        // **全窗裏按詞走的那幾個鍵不出這一格**——見
        // [`Editor::cell_the_caret_is_in`]. This is the one door they all go
        // through: `w W e E b B`, `f F t T`, `H L`, `{ }` and the text
        // objects, so the rule is stated once.
        // **全窗裏按詞走的那幾個鍵不出這一格**——見
        // [`Editor::cell_the_caret_is_in`]. This is the one door they all go
        // through: `w W e E b B`, `f F t T`, `H L`, `{ }` and the text
        // objects, so the rule is stated once.
        //
        // **After the dead-zone step, and short of the cell's end.** Before
        // it, the step would undo the clamp — the cell's end is the space
        // beside the wall, which 全窗 hides, so a `to` clamped to it would be
        // pushed straight on into the next cell. And the end itself is one
        // short of the span, so the head always stands on a character of this
        // cell: the next press reads its bounds off that head, and a head
        // parked on the boundary would read the *next* cell's bounds and
        // escape on the second press.
        // Only when the caret really is in the cell its row reports. A caret
        // sitting on a separator reports the cell *before* it, and clamping to
        // that one turns a forward motion into a backward one.
        let here = self.sel.head();
        let held = self
            .cell_the_caret_is_in()
            .filter(|&(first, last)| (first..=last).contains(&here));
        let to = self.past_what_a_table_keeps_off(to, to > self.sel.head(), Stepping::Edge);
        let (from, to) = match held {
            Some((first, last)) => {
                let last = last.saturating_sub(1).max(first);
                (from.clamp(first, last), to.clamp(first, last))
            }
            None => (from, to),
        };
        if !self.extend {
            self.sel.set_anchor(from);
        }
        self.sel.set_head(to);
        self.refresh_goal_column();
    }

    /// **Run a motion and say where it reaches** (B1).
    ///
    /// The one place a [`motion::Motion`] becomes a [`motion::Span`]. It reads
    /// the editor because a motion needs what only the editor holds — which
    /// dictionary is loaded, and where the caret is — and it writes nothing:
    /// what to *do* with the span is the grammar's, and today there is one
    /// grammar ([`Self::take_span`]).
    pub(super) fn run_motion(&self, what: motion::Motion) -> motion::Span {
        self.read_motion(what, motion::Reading::Selection)
    }

    /// The same, saying **which reading** is wanted (B3).
    ///
    /// 「vim 的 `w` 獨立的時候是跳轉，在命令中是選詞；helix 把兩個 `w` 合一了」
    /// — so the two grammars ask the same motion two different questions, and
    /// this is where the question is put. [`motion::Reading::Caret`] answers
    /// with the **primitive**: where the caret lands, collapsed, no rule of
    /// helix's wrapped around it.
    pub(super) fn read_motion(&self, what: motion::Motion, how: motion::Reading) -> motion::Span {
        self.read_motion_nth(what, how, 1)
    }

    /// The same, asked for the **nth** one.
    ///
    /// Warning: **一個數目不是「做 n 遍」。** `f`/`t` 帶數目是「第 n 個」，做 n 遍
    /// 會每一趟都從上一個落點重新下錨，選中的那一段就從第一個起而不是從光標起；
    /// 而數目超出的時候「做 n 遍」走到最後一個，vim 是整個動作失敗。別的動作做 n
    /// 遍確實就是對的（`3w`），所以只有這一支認得 `nth`。
    pub(super) fn read_motion_nth(
        &self,
        what: motion::Motion,
        how: motion::Reading,
        nth: usize,
    ) -> motion::Span {
        let span = self.read_motion_unwalled(what, how, nth);
        self.walled(what, span)
    }

    /// **The wall round a cell** — the whole of what [`Layer::Inside`] means.
    ///
    /// At the middle layer the cell *is* the document: `l` stops at its last
    /// character, `gg` is its first, `$` its end, `f` looks no further than
    /// it, and `d w` cannot reach the delimiter. One clamp, on the way out of
    /// the one funnel every motion comes through, rather than a rule per key
    /// — the three keymap presets spell these differently and neither this
    /// nor `table/layer.rs` may know which preset is loaded. What is walled is
    /// a **motion**, and a motion is a value here (B1).
    ///
    /// Warning: **`j`/`k` are not walled**, and the screen motions are not
    /// either. A step down a column already answers 「which cell」 — it walks
    /// this cell's own rows and only then the next record's
    /// ([`Self::step_grid_row`]) — so it is not the question the layers exist
    /// to settle, and walling it would make `j` dead inside a one-line
    /// cell, which is nearly every cell. Paging is not here at all: it is not
    /// a [`motion::Motion`].
    fn walled(&self, what: motion::Motion, span: motion::Span) -> motion::Span {
        if matches!(
            what,
            motion::Motion::Line { .. } | motion::Motion::Screen { .. }
        ) {
            return span;
        }
        let Some((from, to)) = self.cell_walls() else {
            return span;
        };
        match span {
            // **Both ends.** A span is what an operator takes, so clamping
            // only the head would let `d` keep an anchor outside the cell and
            // eat the delimiter from the other side.
            motion::Span::Over { anchor, head } => motion::Span::Over {
                anchor: anchor.clamp(from, to),
                head: head.clamp(from, to),
            },
            // 「nothing there」 stays 「nothing there」: a verb has to be able
            // to tell it from a span of one.
            motion::Span::Missed => span,
        }
    }

    /// **The two places the caret may stand in this cell**, when the keys are
    /// walled inside one — `None` when they are not, which is everywhere
    /// except [`Layer::Inside`].
    ///
    /// Warning: **the far wall is the last grapheme, not the span's end.** A cell's
    /// span runs up to the delimiter, and standing there is standing on the
    /// wall — 全窗 has no column for it, and `x` there would eat the
    /// separator. The exception is Insert, where the caret is a bar between
    /// graphemes and the place after the last character is exactly where the
    /// next one goes; that is the editor's rule everywhere else too.
    ///
    /// Warning: **the walls are the value's, not the source's**. Asking
    /// [`Editor::cell_span`], whose span carries the quotes a delimited field
    /// is wrapped in, the near wall of a quoted cell would be the opening `"`
    /// — `Enter` would park the caret on it and one `i X` would write `X`
    /// *outside* the value; `write_the_cell` would then quote what it read
    /// back, and the cell's own quotes would turn into escaped ones, the field
    /// silently a different field. Everything about content asks
    /// [`Editor::cell_here`].
    fn cell_walls(&self) -> Option<(usize, usize)> {
        if !self.table_layer().walled() || !self.layers_here() {
            return None;
        }
        let (from, to) = self.cell_here()?;
        let last = match self.mode == Mode::Insert || to <= from {
            true => to,
            false => motion::prev_grapheme(self.current_buffer().rope(), to),
        };
        Some((from, last.max(from)))
    }

    /// One position, walled into the cell — the same clamp [`Self::walled`]
    /// puts on a span, for the keys that never make one.
    ///
    /// `h` and `l` are those keys: they step over what a grid keeps off the
    /// page and over the seams between cells (#408), so they do their own
    /// arithmetic rather than asking for a [`motion::Motion`].
    /// **The far wall of the cell the keys are inside** — `None` when they are
    /// not inside one.
    pub(super) fn cell_far_wall(&self) -> Option<usize> {
        self.cell_walls().map(|(_, to)| to)
    }

    pub(super) fn in_the_cell(&self, pos: usize) -> usize {
        match self.cell_walls() {
            Some((from, to)) => pos.clamp(from, to),
            None => pos,
        }
    }

    /// **Across a line break of the cell's own** — `None` when the step does
    /// not meet one, which is every step outside a grid cell.
    ///
    /// Normal steps over it: the caret rests on characters, and a break is
    /// drawn as `␊` only to show that the cell goes on below. Insert stands on
    /// it, because the place before a break is where appending to that written
    /// line happens — the same split [`Self::cell_walls`] makes at the far
    /// wall. Either way the walls bound it: a step that would leave the cell
    /// is not this rule's business and goes back to the clamps.
    fn across_the_cells_own_break(&self, here: usize, pos: usize, forward: bool) -> Option<usize> {
        // **Insert asks the cell, not the layer.** Typing never moves the
        // layer, so `i` from the top one leaves [`Self::cell_walls`] empty
        // while the arrows are still scoped to the one cell
        // ([`Self::insert_bounds`]) — and a break in it is the same break.
        let (from, to) = match self.mode == Mode::Insert {
            true => match self.grid_has_the_pane() {
                true => self.insert_bounds()?,
                false => return None,
            },
            false => self.cell_walls()?,
        };
        if !(from..=to).contains(&pos) {
            return None;
        }
        let rope = self.current_buffer().rope();
        // The two shapes a step inside this cell can have: onto the break, and
        // off it onto the line below. Both are a step the clamps would answer
        // by the *file* line, and neither leaves the cell.
        let onto_the_break = rope.get_char(pos) == Some('\n');
        if !onto_the_break
            && rope.char_to_line(pos) == rope.char_to_line(here.min(rope.len_chars()))
        {
            return None;
        }
        if !onto_the_break || self.mode == Mode::Insert {
            return Some(pos);
        }
        // **helix stands on a line break, vim never does** — the editor's own
        // split, and inside a cell the break is drawn as `␊`, so under those
        // keys it is a column of the page like any other. Measured against hx
        // 25.07 (`scripts/oracle/hx_keys.py`): on `ab\ncd`, `ll` parks on the
        // break and it takes a third `l` to reach `c`. vim's caret has nowhere
        // to be there ([`Self::keep_off_the_newline`]), so there one press
        // takes the whole step.
        if !self.keymap_rules().caret_off_newline {
            return Some(pos);
        }
        let at = match forward {
            true => motion::next_grapheme(rope, pos),
            false => motion::prev_grapheme(rope, pos),
        };
        (from..=to).contains(&at).then_some(at)
    }

    /// **Put the caret where this layer says it may stand** — called when the
    /// keys arrive inside a cell, by either of the two doors.
    ///
    /// `Enter` crossing down is one: the top layer has no caret, so whatever
    /// position the selection was carrying is a *source* position, and in a
    /// quoted cell that is the opening `"`. Leaving Insert is the other: `a`
    /// ends with the caret one past the last character, which is the
    /// delimiter, which the status line would read out as the cell's own
    /// character.
    ///
    /// Asked of the **cell** and not of the layer, because both layers want
    /// the same thing: the top one parks a position it does not draw, and the
    /// next key to open Insert reads it. Only the dedicated grid is clamped —
    /// `t b` is a document whose columns happen to line up, and there the
    /// caret crosses a delimiter like any other character.
    pub(super) fn put_the_caret_in_the_cell(&mut self) {
        if !self.grid_has_the_pane() {
            return;
        }
        let Some((from, to)) = self.cell_here() else {
            return;
        };
        let last = match to <= from {
            true => to,
            false => motion::prev_grapheme(self.current_buffer().rope(), to),
        };
        let pos = self.caret().clamp(from, last.max(from));
        if pos != self.caret() {
            self.move_head(pos);
        }
    }

    fn read_motion_unwalled(
        &self,
        what: motion::Motion,
        how: motion::Reading,
        nth: usize,
    ) -> motion::Span {
        let rope = self.current_buffer().rope();
        let seg = self.segmenter.as_ref();
        // **落點就是落點**：動了没有、動不了算不算失敗，是**動詞**的問題，不是
        // 動作的。見 `keys.rs::run_vim_step` 裏那一條 `:h exclusive`。
        let at = |p: usize| motion::Span::Over { anchor: p, head: p };
        let caret = how == motion::Reading::Caret;
        match what {
            // Warning: **The one place the two readings really part company.**
            // helix's `w` is the primitive plus 「never just the cell you are
            // on」; vim's is the primitive itself.
            motion::Motion::WordForward(grain) if caret => {
                at(motion::next_word_start(rope, self.sel.head(), grain, seg))
            }
            // Warning: **退不動就是整個動作失敗**（拿 nvim 量過）：第 1 欄
            // 按 `dge`，nvim 什麼都不做。`ge` 是**包含**的，所以光靠文法那條
            // 「排他的落在原處就是零寬」攔不住它——要動作自己說没動到。
            // An empty line is a word to vim here too: `ge` from below one
            // stops on it.
            motion::Motion::WordEndBack(grain) => {
                let here = self.sel.head();
                match motion::prev_word_end(rope, here, grain, seg) {
                    back if back < here => self.stop_on_an_empty_line(at(back), false),
                    _ => motion::Span::Missed,
                }
            }
            motion::Motion::WordEndHere(grain) => {
                at(motion::word_end_here(rope, self.sel.head(), grain, seg))
            }
            motion::Motion::WordEnd(grain) if caret => {
                at(motion::next_word_end(rope, self.sel.head(), grain, seg).1)
            }
            motion::Motion::WordBack(grain) if caret => {
                at(motion::prev_word_start(rope, self.sel.head(), grain, seg))
            }
            // **vim's paragraph is a run of lines, ours is one line**. Same
            // split as the sentence just below, and for the same reason: with
            // soft wrap on, a logical line *is* the paragraph, while vim has no
            // soft wrap and breaks on empty lines (`d}` measured against nvim).
            motion::Motion::Paragraph { forward } if caret => {
                match (forward, self.keymap_rules().vim_text_motions) {
                    (true, true) => at(motion::vim_next_paragraph(rope, self.sel.head())),
                    (false, true) => at(motion::vim_prev_paragraph(rope, self.sel.head())),
                    (true, false) => at(motion::next_paragraph(rope, self.sel.head())),
                    (false, false) => at(motion::prev_paragraph(rope, self.sel.head())),
                }
            }
            // **vim 的句子跨行，這個編輯器的不跨**（§5.97）。兩端各對
            // 各的：`(`/`)` 只有 vim 鍵位按得到，`H`/`L` 只有 helix 鍵位按得到
            // （`keys.rs` 那三支的次序寫明了），所以問一句預設就把兩套分開了，
            // 不必動 #404 那個句子對象。
            motion::Motion::Sentence { forward } if caret => {
                let vim = self.keymap_rules().vim_text_motions;
                match (forward, vim) {
                    (true, true) => at(motion::vim_next_sentence(rope, self.sel.head())),
                    (false, true) => at(motion::vim_prev_sentence(rope, self.sel.head())),
                    (true, false) => at(motion::next_sentence(rope, self.sel.head())),
                    (false, false) => at(motion::prev_sentence(rope, self.sel.head())),
                }
            }
            motion::Motion::WordForward(grain) => {
                let span = motion::word_forward(rope, self.sel.head(), grain, seg);
                match self.keymap_rules().vim_text_motions {
                    true => span,
                    false => motion::past_the_breaks(rope, self.sel.head(), span, grain, seg),
                }
            }
            motion::Motion::WordEnd(grain) => {
                let span = motion::word_end(rope, self.sel.head(), grain, seg);
                match self.keymap_rules().vim_text_motions {
                    true => span,
                    false => motion::past_the_breaks(rope, self.sel.head(), span, grain, seg),
                }
            }
            motion::Motion::WordBack(grain) => motion::word_back(rope, self.sel.head(), grain, seg),
            motion::Motion::Find {
                forward,
                target,
                till,
            } => {
                let across = !self.keymap_rules().find_in_line;
                motion::find_char(rope, self.sel.head(), forward, target, till, nth, across)
            }
            // **The gotos collapse**, so they say so in the span: both ends at
            // the target. A goto is not a selection — 「take me there」, not
            // 「take everything between」 — and that is the same reading vim
            // gives *every* standalone motion (B3).
            // **屏幕的頂/中/底**——整行整行地取，所以答的是那一行的開頭，
            // 同 [`motion::Motion::Line`]。
            motion::Motion::Screen { which } => match self.screen_line(which, nth) {
                Some(line) => at(rope.line_to_char(line.min(rope.len_lines().saturating_sub(1)))),
                None => motion::Span::Missed,
            },
            motion::Motion::FileStart => at(motion::buffer_start(rope, self.sel.head())),
            motion::Motion::FileEnd => at(motion::buffer_end(rope, self.sel.head())),
            motion::Motion::LineStart => at(motion::line_start(rope, self.sel.head())),
            motion::Motion::LineEnd => at(motion::line_last(rope, self.sel.head())),
            motion::Motion::LineFirstNonBlank => at(self.first_non_blank_of(self.sel.head())),
            // **Paragraphs and sentences keep the same forward rule as words**
            // (B1): it was written three times before this, once per unit.
            motion::Motion::Paragraph { forward } => {
                let vim = self.keymap_rules().vim_text_motions;
                match (forward, vim) {
                    (true, true) => {
                        motion::unit_forward(rope, self.sel.head(), motion::vim_next_paragraph)
                    }
                    (false, true) => {
                        motion::unit_back(rope, self.sel.head(), motion::vim_prev_paragraph)
                    }
                    (true, false) => {
                        motion::unit_forward(rope, self.sel.head(), motion::next_paragraph)
                    }
                    (false, false) => {
                        motion::unit_back(rope, self.sel.head(), motion::prev_paragraph)
                    }
                }
            }
            motion::Motion::Sentence { forward: true } => {
                motion::unit_forward(rope, self.sel.head(), motion::next_sentence)
            }
            motion::Motion::Sentence { forward: false } => {
                motion::unit_back(rope, self.sel.head(), motion::prev_sentence)
            }
            // **One character, and never off this line** — vim's `h`/`l`
            // under an operator. The clamp is the point: `l` on a line's last
            // character answers with that character, not with the newline.
            motion::Motion::Char { forward } => {
                let here = self.sel.head();
                match forward {
                    // Warning: **Forward may stand still and still count.** `l` on a
                    // line's last character cannot move, but `dl` there is
                    // `x` and must take that character — the verb's range is
                    // 「from here, one grapheme past the head」, so a head that
                    // did not move is exactly one character.
                    //
                    // Warning: **帶着動詞的 `l` 可以落到行末的後面一格**，所以這
                    // 裏夾的是 `line_end`（換行那一格）而不是 `line_last`（最後
                    // 一個字）。拿 nvim 量過：`delta` 的 `t` 上按 `d2l` 刪掉 `ta`，夾在
                    // `line_last` 上只刪得掉 `t`。
                    true => at(motion::next_grapheme(rope, here).min(motion::line_end(rope, here))),
                    // …Warning: **and backward may not.** A backward span runs from
                    // the target up to the caret's own character, so a target
                    // that did not move would be 「take the character behind
                    // me」 when there is nothing behind: `dh` in column 0 must
                    // do nothing, the way vim's fails.
                    false => match motion::prev_grapheme(rope, here) {
                        back if back >= here || back < motion::line_start(rope, here) => {
                            motion::Span::Missed
                        }
                        back => at(back),
                    },
                }
            }
            // Warning: **A line motion that cannot move fails; it does not
            // clamp** (measured against nvim). vim's `k` on the first line
            // beeps, and a failed motion takes the whole operator with it — so
            // `dk` there deletes nothing, while clamping would delete the line
            // the caret is on.
            // A closed fold is one line: `j` from it goes on from its last
            // line, `k` from its first (as nvim's `zfj` on a fold).
            motion::Motion::Line { down } => {
                let line = rope.char_to_line(self.sel.head());
                let line = match (down, self.shut_around(line)) {
                    (true, Some((_, last))) => last,
                    (false, Some((first, _))) => first,
                    (_, None) => line,
                };
                // The empty line after a final break is not a line to step
                // onto: `dj` on the last written line fails, as in vim.
                let last = motion::last_line(rope);
                match down {
                    true if line < last => at(rope.line_to_char(line + 1)),
                    false if line > 0 => at(rope.line_to_char(line - 1)),
                    _ => motion::Span::Missed,
                }
            }
            motion::Motion::Object {
                what: motion::Object::Word { big },
                around,
                count,
            } => self.word_object_span(around, big, count),
            motion::Motion::Object {
                what: motion::Object::Markup,
                around,
                ..
            } => self.markup_object_span(around),
            motion::Motion::Object {
                what: motion::Object::Sentence,
                around,
                ..
            } => self.sentence_object_span(around),
            motion::Motion::Object {
                what: motion::Object::Clause,
                around,
                ..
            } => self.clause_object_span(around),
            motion::Motion::Object {
                what: motion::Object::Pair { open, close },
                around,
                count,
            } => self.pair_span(open, close, around, count),
            // With a count, the count-th pair out of **any** kind (helix's
            // `2mim`): `f[a(b)c]` on `b` is `[…]`, not a second `(`.
            motion::Motion::Object {
                what: motion::Object::NearestPair,
                around,
                count,
            } => match (count, self.nearest_pair_chars()) {
                (1, Some((open, close))) => self.pair_span(open, close, around, 1),
                (_, Some(_)) => match self.pair_to_change('m', count) {
                    Some((start, end)) => {
                        let (anchor, head) = match around {
                            true => (start, end),
                            false => (start + 1, end.saturating_sub(1)),
                        };
                        motion::Span::Over {
                            anchor,
                            head: head.max(anchor),
                        }
                    }
                    None => motion::Span::Missed,
                },
                (_, None) => motion::Span::Missed,
            },
            motion::Motion::Object {
                what: motion::Object::Paragraph,
                around,
                count,
            } => match self.keymap_rules().vim_text_objects {
                true => self.vim_paragraph_span(around, count),
                false => self.paragraph_span(around),
            },
        }
    }

    /// **Go where a span ends, taking nothing** — the caret reading (B1).
    ///
    /// helix has had both readings all along without naming them: `w` takes
    /// what it crosses ([`Self::take_span`]) and `gg` just goes. What B3 adds
    /// is not a second machine — it is **choosing this one** for every
    /// standalone motion, which is what vim does.
    pub(super) fn jump_to(&mut self, span: motion::Span) {
        if let Some(head) = span.head() {
            self.move_head(head);
        }
    }

    /// **Take what a motion asked for** — the selection-first reading of a
    /// [`motion::Span`], and the only one helix needs (B1).
    ///
    /// This is the half of the grammar layer that belongs to the editor: a
    /// span says *where*, and this says what a selection-first editor does
    /// with it — set both ends, clamp to what the page really draws, and leave
    /// the anchor alone while extending. vim's reading (take one end, move the
    /// caret, paint nothing) is the other consumer, and it is B3's.
    ///
    /// Warning: [`motion::Span::Missed`] does nothing at all — **not** a collapse.
    /// A verb must be able to tell 「nothing there」 from 「a span of one」.
    pub(super) fn take_span(&mut self, span: motion::Span) {
        match span {
            motion::Span::Over { anchor, head } => self.select_span(anchor, head),
            motion::Span::Missed => {}
        }
    }

    /// Step forward one word, selecting it (`w` / `W`).
    ///
    /// The selection runs from here to *just before* the next word begins — the
    /// character that starts the next word belongs to the next `w`. But a word
    /// of one character (which, with the default segmenter, is every 漢字) ends
    /// where it starts, and stopping just before the next one would leave the
    /// cursor exactly where it was: `w` would not move at all. So when taking
    /// this word cannot advance, `w` takes the next one instead — which is also
    /// what vi's `w` does.
    pub(super) fn select_word_forward(&mut self, big: bool) {
        // **The rule itself lives in `motion`** (B1): a motion is a value, so the one written here can be read by a second grammar
        // without being replayed as keys. What is left here is the question
        // only an editor can answer — which dictionary, and at what grain.
        let grain = match big {
            true => motion::Grain::Big,
            false => self.word_grain(),
        };
        let span = self.run_motion(motion::Motion::WordForward(grain));
        self.take_span(span);
    }

    /// Set the cursor, always collapsing the selection, and refresh the goal
    /// column. Used when entering Insert mode and after a search jump.
    pub(super) fn set_cursor(&mut self, pos: usize) {
        self.sel.set_head(pos);
        self.sel.set_anchor(pos);
        self.refresh_goal_column();
    }

    /// Clamp the cursor and anchor into the valid range of the active buffer.
    pub(super) fn clamp_cursor(&mut self) {
        let len = self.current_buffer().char_count();
        // Warning: **每一段，不只是主選區**。
        //
        // `undo` 那一支叫的是 `set_head`/`set_anchor`，那兩支問的永遠是主選區；只挪
        // 主選區的話，剩下幾段還指着已經不存在的位置，下一幀 `draw_horizontal` 拿它們
        // 去切 rope，`next_grapheme` 當場 panic（`Char index out of bounds`），整個
        // 編輯器退出。
        self.sel.clamp(len);
    }
}

/// What vim's `current_word` answers ([`Editor::vim_word_object`]): where
/// the object starts, where the walk ended, and whether that end is part of
/// it. An end outside it is the first character of a line, and an operator
/// reads it by `:h exclusive`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct VimWordObject {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) inclusive: bool,
}

/// A cursor that moves as vim's does through a buffer: every line has one
/// more position, its end (vim's `NUL`, the line break here), and the empty
/// line after a closing break is not a line.
struct VimWalker<'a> {
    rope: &'a ropey::Rope,
    grain: crate::motion::Grain,
    seg: &'a dyn yumete_cjk::Segmenter,
    last: usize,
    words: std::collections::HashMap<usize, Vec<(usize, usize)>>,
    p: usize,
}

impl<'a> VimWalker<'a> {
    fn new(
        rope: &'a ropey::Rope,
        grain: crate::motion::Grain,
        seg: &'a dyn yumete_cjk::Segmenter,
        at: usize,
    ) -> Self {
        let last = motion::last_line(rope);
        let p = at.min(motion::line_end(rope, rope.line_to_char(last)));
        VimWalker {
            rope,
            grain,
            seg,
            last,
            words: Default::default(),
            p,
        }
    }

    fn line(&self) -> usize {
        self.rope.char_to_line(self.p)
    }

    fn col0(&self) -> bool {
        self.p == self.rope.line_to_char(self.line())
    }

    /// On the line's end, where vim's `NUL` is.
    fn at_end(&self) -> bool {
        self.p == motion::line_end(self.rope, self.p)
    }

    /// vim's `cls()`: 0 for white space and a line's end, else which word
    /// the character belongs to.
    fn cls(&mut self) -> usize {
        if self.at_end() || self.rope.char(self.p).is_whitespace() {
            return 0;
        }
        let line = self.line();
        let (rope, grain, seg) = (self.rope, self.grain, self.seg);
        let words = self
            .words
            .entry(line)
            .or_insert_with(|| crate::motion::line_words(rope, line, grain, seg));
        match words.iter().find(|&&(a, b)| (a..b).contains(&self.p)) {
            Some(&(a, _)) => a + 1,
            None => self.rope.len_chars() + 1 + self.p,
        }
    }

    /// vim's `inc()`: 1 onto the next line, 2 onto a line's end, -1 at the
    /// file's end.
    fn inc(&mut self) -> i32 {
        if self.at_end() {
            let line = self.line();
            if line >= self.last {
                return -1;
            }
            self.p = self.rope.line_to_char(line + 1);
            return 1;
        }
        self.p += 1;
        match self.at_end() {
            true => 2,
            false => 0,
        }
    }

    /// vim's `dec()`: from a line's start onto the end of the line above.
    fn dec(&mut self) -> i32 {
        if self.col0() {
            let line = self.line();
            if line == 0 {
                return -1;
            }
            self.p = motion::line_end(self.rope, self.rope.line_to_char(line - 1));
            return 1;
        }
        self.p -= 1;
        0
    }

    /// vim's `incl()`: [`Self::inc`], passing a line's end that is not an
    /// empty line.
    fn incl(&mut self) -> i32 {
        let r = self.inc();
        match r >= 1 && !self.col0() {
            true => self.inc(),
            false => r,
        }
    }

    /// vim's `decl()`.
    fn decl(&mut self) -> i32 {
        let r = self.dec();
        match r == 1 && !self.col0() {
            true => self.dec(),
            false => r,
        }
    }

    fn oneleft(&mut self) -> bool {
        match self.col0() {
            true => false,
            false => {
                self.p -= 1;
                true
            }
        }
    }

    /// Back to the start of the word or white space the cursor is in,
    /// never past the line's start.
    fn back_in_line(&mut self) {
        let class = self.cls();
        while !self.col0() {
            self.dec();
            if self.cls() != class {
                self.inc();
                break;
            }
        }
    }

    /// Forward while the class stays `class`; true at the file's end.
    fn skip(&mut self, class: usize) -> bool {
        while self.cls() == class {
            if self.inc() == -1 {
                return true;
            }
        }
        false
    }

    /// vim's `end_word(1, bigword, TRUE, TRUE)`: the end of this word, or of
    /// the next one past white space; an empty line on the way is where it
    /// stops.
    fn end_word(&mut self) -> bool {
        let class = self.cls();
        if self.inc() == -1 {
            return false;
        }
        if self.cls() == class && class != 0 {
            if self.skip(class) {
                return false;
            }
        } else if class == 0 {
            while self.cls() == 0 {
                if self.col0() && self.at_end() {
                    return true;
                }
                if self.inc() == -1 {
                    return false;
                }
            }
            let class = self.cls();
            if self.skip(class) {
                return false;
            }
        }
        self.dec();
        true
    }

    /// vim's `fwd_word(1, bigword, TRUE)`: to the next word's start, but
    /// stopping on a line's end and on an empty line.
    fn fwd_word(&mut self) -> bool {
        let class = self.cls();
        let last_line = self.line() == self.last;
        let i = self.inc();
        if i == -1 || (i >= 1 && last_line) {
            return false;
        }
        if i >= 1 {
            return true;
        }
        if class != 0 {
            while self.cls() == class {
                let i = self.inc();
                if i == -1 || i >= 1 {
                    return true;
                }
            }
        }
        while self.cls() == 0 {
            if self.col0() && self.at_end() {
                break;
            }
            let i = self.inc();
            if i == -1 || i >= 1 {
                return true;
            }
        }
        true
    }
}

// Warning: **測試模組擺在檔尾。** `messages.rs` 那張「每個標籤都有條目」的網把源碼切在
// 第一個頂格的 `#[cfg(test)]\nmod ` 處，擺在檔案中間它後面所有的 `say!` 都從網裏消失。
/// **The rows of a page the cursor may stand on**: under vim any of them,
/// under helix those its scrolloff leaves.
#[derive(Clone, Copy)]
struct Reach {
    lo: usize,
    hi: usize,
}

impl Reach {
    fn whole(height: usize) -> Reach {
        Reach {
            lo: 0,
            hi: height.saturating_sub(1),
        }
    }
}

/// **Whether a page from `top` holds a row of text in its `reach`**, for
/// the cursor to stand on. Only a side-by-side diff's filler run taller
/// than the reach makes one that does not.
fn holds_text(
    rope: &ropey::Rope,
    top: crate::wrap::Anchor,
    m: crate::wrap::Measure,
    reach: Reach,
) -> bool {
    use crate::wrap::{advance, distance, text_row_from};
    text_row_from(rope, advance(rope, top, m, reach.lo), m)
        .is_some_and(|text| distance(rope, top, text, m, reach.hi).is_some())
}

/// **Where a page moved down to `top` stands**: there, unless no text is in
/// its reach; then the next line of text is the last row of the reach, as
/// vim shows no more filler above a line than one less than the window
/// (`check_topfill`, measured in nvim). Filler to the end of the file
/// leaves the page on the line it follows.
fn settled_down(
    rope: &ropey::Rope,
    top: crate::wrap::Anchor,
    m: crate::wrap::Measure,
    reach: Reach,
) -> crate::wrap::Anchor {
    use crate::wrap::{advance, retreat, text_row_from};
    if holds_text(rope, top, m, reach) {
        return top;
    }
    match text_row_from(rope, advance(rope, top, m, reach.lo), m) {
        Some(text) => retreat(rope, text, m, reach.hi),
        None => settled_up(rope, top, m, reach),
    }
}

/// **Where a page moved up to `top` stands**: there, unless no text is in
/// its reach; then the line the filler follows is the first row of it.
fn settled_up(
    rope: &ropey::Rope,
    top: crate::wrap::Anchor,
    m: crate::wrap::Measure,
    reach: Reach,
) -> crate::wrap::Anchor {
    use crate::wrap::{advance, retreat, text_row_from, text_row_to};
    if holds_text(rope, top, m, reach) {
        return top;
    }
    match text_row_to(rope, advance(rope, top, m, reach.hi), m) {
        Some(text) => retreat(rope, text, m, reach.lo),
        None => match text_row_from(rope, top, m) {
            Some(text) => retreat(rope, text, m, reach.hi),
            None => top,
        },
    }
}

/// **`n` rows up from a page's `top`, the tops with no text in reach passed
/// as one row**: vim's view never stands on them, so from the page with
/// the most filler above a line one row up is the line the filler follows
/// (nvim's `C-y`, `C-b` and `C-u`, measured). Also whether any were passed.
fn retreat_shown(
    rope: &ropey::Rope,
    top: crate::wrap::Anchor,
    m: crate::wrap::Measure,
    reach: Reach,
    n: usize,
) -> (crate::wrap::Anchor, bool) {
    use crate::wrap::{advance, distance, retreat, text_row_from, text_row_to};
    let (mut from, mut n, mut passed) = (top, n, false);
    loop {
        let to = retreat(rope, from, m, n);
        if n == 0 || to == from || holds_text(rope, to, m, reach) {
            return (to, passed);
        }
        let Some(above) = text_row_to(rope, advance(rope, to, m, reach.hi), m) else {
            return (settled_down(rope, to, m, reach), passed);
        };
        // The rows walked to the first top below the run, and one more past it.
        let spent = match text_row_from(rope, advance(rope, to, m, reach.lo), m) {
            Some(below) => {
                let first = retreat(rope, below, m, reach.hi);
                distance(rope, first, from, m, n).map_or(n, |d| d + 1)
            }
            None => n,
        };
        n = n.saturating_sub(spent);
        from = retreat(rope, above, m, reach.lo);
        passed = true;
    }
}

/// **`n` rows down from a page's `top`, the tops with no text in reach
/// passed as one row**, as [`retreat_shown`] goes up (nvim's `C-d`,
/// measured). Also whether any were passed.
fn advance_shown(
    rope: &ropey::Rope,
    top: crate::wrap::Anchor,
    m: crate::wrap::Measure,
    reach: Reach,
    n: usize,
) -> (crate::wrap::Anchor, bool) {
    use crate::wrap::{advance, distance, retreat, text_row_from, text_row_to};
    let (mut from, mut n, mut passed) = (top, n, false);
    loop {
        let to = advance(rope, from, m, n);
        if n == 0 || to == from || holds_text(rope, to, m, reach) {
            return (to, passed);
        }
        let above = text_row_to(rope, advance(rope, to, m, reach.hi), m);
        let below = text_row_from(rope, advance(rope, to, m, reach.lo), m);
        let (Some(above), Some(below)) = (above, below) else {
            return (settled_up(rope, to, m, reach), passed);
        };
        // The rows walked to the last top above the run, and one more past it.
        let last = retreat(rope, above, m, reach.lo);
        let spent = distance(rope, from, last, m, n).map_or(n, |d| d + 1);
        n = n.saturating_sub(spent);
        from = retreat(rope, below, m, reach.hi);
        passed = true;
    }
}

/// **`n` rows of text on from `at`**, filler not counted: vim's cursor
/// moves by lines.
fn text_rows_on(
    rope: &ropey::Rope,
    at: crate::wrap::Anchor,
    m: crate::wrap::Measure,
    n: usize,
    down: bool,
) -> crate::wrap::Anchor {
    use crate::wrap::{advance, retreat, text_row_from, text_row_to};
    let mut at = at;
    for _ in 0..n {
        let next = match down {
            true => text_row_from(rope, advance(rope, at, m, 1), m),
            false => text_row_to(rope, retreat(rope, at, m, 1), m),
        };
        match next {
            Some(next) if next != at => at = next,
            _ => break,
        }
    }
    at
}

/// **The text row nearest row `at` of `page`**, looked for in the direction
/// the page moved first: the cursor never stands on filler. `at` itself
/// when the page holds none.
fn text_row_near(page: &[crate::wrap::Row], at: usize, down: bool) -> usize {
    if page.is_empty() {
        return at;
    }
    let at = at.min(page.len() - 1);
    let after = || (at..page.len()).find(|&i| !page[i].filler);
    let before = || (0..=at).rev().find(|&i| !page[i].filler);
    match down {
        true => after().or_else(before),
        false => before().or_else(after),
    }
    .unwrap_or(at)
}

/// The file's last row as vim counts rows: the empty line after a closing
/// newline is none, and a closed fold's hidden lines are none.
fn last_row(rope: &ropey::Rope, m: crate::wrap::Measure) -> crate::wrap::Anchor {
    let mut line = motion::last_line(rope);
    while line > 0 && m.folded(line) {
        line -= 1;
    }
    crate::wrap::Anchor {
        line,
        index_in_line: crate::wrap::row_count_in_line(rope, line, m).saturating_sub(1),
    }
}

/// **vim's `current_par`** over `count` paragraphs from line `cursor`: the
/// paragraph or the blank lines the cursor is in and as many more as the
/// count asks, `ap` taking the blank lines after each (or, with none after
/// the last, those before the first), as the first and last line. `None`
/// when the count runs off the file, which vim's motion fails on.
fn vim_paragraph_lines(
    rope: &ropey::Rope,
    cursor: isize,
    around: bool,
    count: usize,
) -> Option<(isize, isize)> {
    let last = motion::last_line(rope) as isize;
    let white = |line: isize| rope.line(line as usize).to_string().trim().is_empty();
    let count = count.max(1);
    let mut start = cursor;
    let white_in_front = white(start);
    while start > 0 && white(start - 1) == white_in_front {
        start -= 1;
    }
    let mut end = start;
    while end <= last && white(end) {
        end += 1;
    }
    end -= 1;
    let mut left = count - usize::from(!around && white_in_front);
    while left > 0 {
        left -= 1;
        if end == last {
            return None;
        }
        let do_white = !around && white(end + 1);
        if around || !do_white {
            end += 1;
            while end < last && !white(end + 1) {
                end += 1;
            }
        }
        if left == 0 && white_in_front && around {
            break;
        }
        if around || do_white {
            while end < last && white(end + 1) {
                end += 1;
            }
        }
    }
    if !white_in_front && !white(end) && around {
        while start > 0 && white(start - 1) {
            start -= 1;
        }
    }
    Some((start, end))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 把 `text` 放進一份新的緩衝，光標坐在第 `at` 格上。
    fn at_char(text: &str, at: usize) -> Editor {
        let mut ed = Editor::new();
        ed.current_buffer_mut().replace(0..0, text).unwrap();
        ed.sel.collapse_to(at);
        ed
    }

    /// **三族括號各問一次**，兩頭都認：站在開的那一半上往後找，站在閉的那一半上往前找。
    #[test]
    fn the_partner_of_the_bracket_under_the_cursor() {
        assert_eq!(
            at_char("a(bc)d", 1).matching_bracket(),
            Some(4),
            "( 的另一半"
        );
        assert_eq!(
            at_char("a(bc)d", 4).matching_bracket(),
            Some(1),
            ") 的另一半"
        );
        assert_eq!(
            at_char("a[bc]d", 1).matching_bracket(),
            Some(4),
            "[ 的另一半"
        );
        assert_eq!(
            at_char("a[bc]d", 4).matching_bracket(),
            Some(1),
            "] 的另一半"
        );
        assert_eq!(
            at_char("a{bc}d", 1).matching_bracket(),
            Some(4),
            "花括號的另一半"
        );
        assert_eq!(
            at_char("a{bc}d", 4).matching_bracket(),
            Some(1),
            "花括號，從閉的那一半"
        );
        // 中文稿子裏的括號也一樣——`PAIRS` 十九對全收。
        assert_eq!(
            at_char("他說（不）了", 2).matching_bracket(),
            Some(4),
            "全角括號的另一半"
        );
    }

    /// **巢狀的數層數**：外面那一對配外面那一對。
    #[test]
    fn nesting_is_counted_not_guessed() {
        // 套着的：(a(b)c)
        let text = "(a(b)c)";
        assert_eq!(at_char(text, 0).matching_bracket(), Some(6), "外層");
        assert_eq!(
            at_char(text, 6).matching_bracket(),
            Some(0),
            "外層，從閉的那一半數回去"
        );
        assert_eq!(at_char(text, 2).matching_bracket(), Some(4), "內層");
        assert_eq!(
            at_char(text, 4).matching_bracket(),
            Some(2),
            "內層，從閉的那一半數回去"
        );
        // 並排的：((a)(b))——第 1 格那個 `(` 配的是第 3 格，不是最外面那一個。
        let text = "((a)(b))";
        assert_eq!(at_char(text, 0).matching_bracket(), Some(7), "最外層");
        assert_eq!(at_char(text, 1).matching_bracket(), Some(3), "並排的第一對");
        assert_eq!(at_char(text, 4).matching_bracket(), Some(6), "並排的第二對");
        assert_eq!(
            at_char(text, 7).matching_bracket(),
            Some(0),
            "從最外面那一半數回去"
        );
    }

    /// **光標不在括號上就什麼都不說。** 這一條是整件事的閘：答了就有一格被塗成金的。
    #[test]
    fn an_ordinary_character_has_no_partner() {
        assert_eq!(at_char("a(bc)d", 0).matching_bracket(), None, "字母 a");
        assert_eq!(
            at_char("a(bc)d", 2).matching_bracket(),
            None,
            "括號裏面的 b"
        );
        assert_eq!(at_char("a(bc)d", 5).matching_bracket(), None, "字母 d");
        assert_eq!(at_char("", 0).matching_bracket(), None, "空緩衝");
        // 配不上的括號也没有另一半——掃到底，答 `None`。
        assert_eq!(
            at_char("a(bc", 1).matching_bracket(),
            None,
            "没有閉的那一半"
        );
        // 引號的兩半長得一樣，說不出另一半在哪一邊（見那一支的 Warning）。
        assert_eq!(
            at_char("a\"bc\"d", 1).matching_bracket(),
            None,
            "半角雙引號"
        );
    }

    /// **量一量：最壞的那一檔有多貴。**
    ///
    /// 一幀問一次，所以要緊的是「配不上的括號」那一檔——它要從光標一路掃到檔尾。
    /// 量出來的那個數記在 `matching_bracket` 的註釋裏；留着這一支是為了重跑得了。
    #[test]
    #[ignore = "量數用的，不是斷言"]
    fn how_long_does_the_worst_case_take() {
        let text = format!("({}", "字".repeat(400_000));
        let ed = at_char(&text, 0);
        let began = std::time::Instant::now();
        let found = ed.matching_bracket();
        let took = began.elapsed();
        assert_eq!(found, None, "配不上，所以整條掃到底了");
        println!("四十萬字掃到底：{took:?}");
    }
}
